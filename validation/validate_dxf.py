"""Cross-check gnomon's DXF reader and writer against ezdxf, an independent implementation.

Direction 1, gnomon -> ezdxf: gnomon writes its sample drawing as R12, R2000 and R2007.
ezdxf must load each file and its auditor must find no errors; then every model-space
entity is flattened by ezdxf (disassemble + flattening) and by gnomon (`gnomon dump`) and
the two point sets are compared (symmetric Hausdorff distance), per entity handle.

Direction 2, ezdxf -> gnomon: ezdxf builds drawings covering its entity types, including
mirrored object coordinate systems, hatch edge paths, rational and fit-point splines,
polyface and polygon meshes, nested blocks with attributes, arrays, and dimensions rendered
by ezdxf, saved as R12, R2000, R2004, R2007, R2010, R2013, R2018 and as binary DXF.
gnomon reads each file and the same per-entity comparison is made.

Hatch pattern lines are compared separately: ezdxf's hatching renderer against gnomon's.

Usage: python validate_dxf.py <path-to-gnomon-binary> [out-dir]
"""

import math
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

import ezdxf
import numpy as np
from ezdxf.entities.boundary_paths import BoundaryPathType, EdgeType
from ezdxf.enums import TextEntityAlignment
from ezdxf.math import ConstructionArc, Vec2, Vec3, bulge_to_arc
from ezdxf.acis import api as acis
from ezdxf.acis.mesh import flat_polygon_faces_from_body
from ezdxf.render import MeshBuilder, MeshVertexMerger, hatching

sys.path.insert(0, str(Path(__file__).resolve().parent))  # python -I leaves the script's folder out
from solid_validate import sat_walk  # noqa: E402  (also patches ezdxf's multi-shell ACIS reader)
from exact import hatch_path_points  # noqa: E402

GNOMON = Path(sys.argv[1]).resolve()
OUT = Path(sys.argv[2] if len(sys.argv) > 2 else Path(__file__).parent / "out").resolve()
OUT.mkdir(parents=True, exist_ok=True)
TOL = 1e-4  # chord tolerance used on both sides
LIMIT = 2e-3  # acceptable deviation in drawing units (drawings span ~10..400 units)
# Known convention differences, with their own limits:
# LEADER: ezdxf draws the closed-filled arrowhead with half-width size*sin(9.46 deg); gnomon
# uses AutoCAD's block shape, half-width size/6 (= size*tan(9.46 deg)), a 1.4% width difference.
TYPE_LIMIT = {"LEADER": 0.01}
SKIP_TYPES = {"TEXT", "MTEXT", "ATTRIB", "ATTDEF", "XLINE", "RAY", "VIEWPORT"}

report_lines = []


def log(s=""):
    print(s)
    report_lines.append(s)


def gnomon(*args):
    r = subprocess.run([str(GNOMON), *map(str, args)], capture_output=True, text=True)
    if r.returncode != 0:
        raise RuntimeError(f"gnomon {' '.join(map(str, args))}: {r.stderr.strip()}")
    return r.stdout


def gnomon_geometry(path):
    """Per-handle polylines from `gnomon dump`, split into geometry and hatch lines."""
    geom = defaultdict(list)
    hatch = defaultdict(list)
    for line in gnomon("dump", path, "--tol", TOL).splitlines():
        parts = line.split()
        cat, typ, handle, closed = parts[0], parts[1], parts[2].upper(), parts[3] == "1"
        xy = np.array(list(map(float, parts[4:]))).reshape(-1, 2)
        if closed and len(xy) > 1:
            xy = np.vstack([xy, xy[:1]])
        if cat == "text":
            continue
        (hatch if cat == "hatchline" else geom)[handle].append(xy)
    return geom, hatch


def xy(points):
    return np.array([(p[0], p[1]) for p in points])


def bulge_arc_points(a, b, bulge, ocs=None):
    if abs(bulge) < 1e-12:
        pts = [a, b]
    else:
        c, sa, ea, r = bulge_to_arc(a, b, bulge)
        pts = list(ConstructionArc(c, r, math.degrees(sa), math.degrees(ea)).flattening(TOL))
        if bulge < 0:
            pts.reverse()
    return [ocs.to_wcs(Vec3(p)) if ocs else p for p in pts]


def ezdxf_geometry(entity):
    """Polylines of an entity as ezdxf constructs it, using ezdxf's analytic flattening
    (blocks, arrays, dimensions and leaders expanded through ezdxf's virtual entities)."""
    out = []
    t = entity.dxftype()
    if t in SKIP_TYPES:
        return out
    if t == "INSERT":
        inserts = list(entity.multi_insert()) if entity.mcount > 1 else [entity]
        for ins in inserts:
            for v in ins.virtual_entities():
                out += ezdxf_geometry(v)
        return out
    if t in ("DIMENSION", "LEADER", "LWPOLYLINE") or (t == "POLYLINE" and entity.is_2d_polyline):
        for v in entity.virtual_entities():
            out += ezdxf_geometry(v)
        return out
    if t == "POLYLINE" and (entity.is_poly_face_mesh or entity.is_polygon_mesh):
        m = MeshBuilder.from_polyface(entity)
        for f in m.faces:
            out.append(xy([m.vertices[i] for i in list(f) + [f[0]]]))
        return out
    if t == "POLYLINE":
        pts = [v.dxf.location for v in entity.vertices]
        if entity.is_closed:
            pts.append(pts[0])
        out.append(xy(pts))
    elif t == "LINE":
        out.append(xy([entity.dxf.start, entity.dxf.end]))
    elif t == "POINT":
        out.append(xy([entity.dxf.location]))
    elif t in ("CIRCLE", "ARC"):
        out.append(xy(entity.flattening(TOL)))
    elif t in ("ELLIPSE", "SPLINE"):
        out.append(xy(entity.flattening(TOL)))
    elif t in ("SOLID", "TRACE", "3DFACE"):
        v = list(entity.wcs_vertices())
        out.append(xy(v + [v[0]]))
    elif t == "3DSOLID":
        # ezdxf's own ACIS reader: every face loop as a polygon.
        for body in acis.load_dxf(entity):
            for faces in flat_polygon_faces_from_body(body):
                for f in faces:
                    out.append(xy(list(f) + [f[0]]))
    elif t == "HATCH":
        ocs = entity.ocs()
        z = entity.dxf.elevation.z
        for path in entity.paths:
            pts = []
            if path.type == BoundaryPathType.POLYLINE:
                vs = list(path.vertices)
                n = len(vs)
                for i in range(n if path.is_closed or True else n - 1):
                    a, b = vs[i], vs[(i + 1) % n]
                    pts += bulge_arc_points(Vec3(a[0], a[1], z), Vec3(b[0], b[1], z), a[2], ocs)
            else:
                for edge in path.edges:
                    if edge.type == EdgeType.LINE:
                        seg = [Vec3(edge.start.x, edge.start.y, z), Vec3(edge.end.x, edge.end.y, z)]
                    elif edge.type == EdgeType.ARC:
                        seg = list(ConstructionArc(edge.center, edge.radius, edge.start_angle, edge.end_angle).flattening(TOL))
                    elif edge.type == EdgeType.ELLIPSE:
                        seg = list(edge.construction_tool().flattening(TOL))
                    else:
                        seg = list(edge.construction_tool().flattening(TOL))
                    pts += [ocs.to_wcs(Vec3(p.x, p.y, z)) for p in seg]
            if pts:
                out.append(xy(pts + [pts[0]]))
    else:
        raise RuntimeError(f"no reference construction for {t}")
    return out


def reference_hatch_lines(e):
    """ezdxf's hatch pattern engine on a copy of the hatch whose curved boundary edges are
    replaced by polylines flattened from the exact curves (deviation 1e-7). ezdxf intersects
    pattern lines with cubic Bezier approximations of arcs, whose radial error (2.7e-4 of the
    radius) would otherwise move the reference line ends off the true boundary."""
    h = e.copy()
    h.paths.clear()
    for path in e.paths:
        pts = hatch_path_points(path)
        h.paths.add_polyline_path([(p.x, p.y) for p in pts], is_closed=True, flags=path.path_type_flags)
    return [np.array([[a.x, a.y], [b.x, b.y]]) for a, b in hatching.hatch_entity(h, jiggle_origin=False)]


def seg_dist(points, polylines):
    """Distance from each point to the nearest segment of any polyline."""
    segs = []
    for pl in polylines:
        if len(pl) == 1:
            segs.append(np.hstack([pl, pl]))
        else:
            segs.append(np.hstack([pl[:-1], pl[1:]]))
    if not segs or len(points) == 0:
        return np.array([math.inf])
    s = np.vstack(segs)
    a, b = s[:, :2], s[:, 2:]
    ab = b - a
    ll = (ab * ab).sum(1)
    best = np.full(len(points), np.inf)
    for i in range(0, len(points), 2000):
        p = points[i : i + 2000, None, :]
        t = np.clip(((p - a) * ab).sum(2) / np.where(ll > 0, ll, 1), 0, 1)
        d = np.sqrt((((a + t[..., None] * ab) - p) ** 2).sum(2)).min(1)
        best[i : i + 2000] = d
    return best


def densify(polylines, step):
    pts = []
    for pl in polylines:
        pts.append(pl)
        for a, b in zip(pl[:-1], pl[1:]):
            n = int(np.linalg.norm(b - a) / step)
            if n > 0:
                t = np.linspace(0, 1, n + 2)[1:-1, None]
                pts.append(a + t * (b - a))
    return np.vstack(pts) if pts else np.zeros((0, 2))


def segment_set_distance(sa, sb):
    """Symmetric distance between two sets of line segments, matching segments by endpoints."""
    if not sa and not sb:
        return 0.0
    if not sa or not sb:
        return math.inf

    def canon(segs):
        a = np.array([np.concatenate([s[0], s[-1]]) for s in segs])
        swap = (a[:, 0] > a[:, 2]) | ((a[:, 0] == a[:, 2]) & (a[:, 1] > a[:, 3]))
        a[swap] = a[swap][:, [2, 3, 0, 1]]
        return a

    A, B = canon(sa), canon(sb)

    def directed(X, Y):
        worst = 0.0
        for i in range(0, len(X), 400):
            x = X[i : i + 400, None, :]
            d1 = np.sqrt(((x[..., :2] - Y[None, :, :2]) ** 2).sum(2))
            d2 = np.sqrt(((x[..., 2:] - Y[None, :, 2:]) ** 2).sum(2))
            worst = max(worst, np.maximum(d1, d2).min(1).max())
        return worst

    return max(directed(A, B), directed(B, A))


def hausdorff(pa, pb):
    if not pa and not pb:
        return 0.0
    if not pa or not pb:
        return math.inf
    span = max(np.ptp(np.vstack(pa + pb), axis=0).max(), 1e-9)
    step = span / 400
    return max(seg_dist(densify(pa, step), pb).max(), seg_dist(densify(pb, step), pa).max())


def compare(path, label):
    """Compare every model-space entity of a DXF file; returns (entities, worst, failures)."""
    doc = ezdxf.readfile(path)
    g_geom, g_hatch = gnomon_geometry(path)
    worst = 0.0
    fails = []
    n = 0
    per_type = defaultdict(lambda: [0, 0.0])
    for e in doc.modelspace():
        t = e.dxftype()
        if t in SKIP_TYPES:
            continue
        h = e.dxf.handle.upper()
        ez = ezdxf_geometry(e)
        gn = g_geom.get(h, [])
        d = hausdorff(ez, gn)
        if t == "HATCH" and e.pattern is not None and not e.dxf.solid_fill:
            lines = reference_hatch_lines(e)
            d = max(d, segment_set_distance(lines, g_hatch.get(h, [])))
        n += 1
        per_type[t][0] += 1
        per_type[t][1] = max(per_type[t][1], d)
        worst = max(worst, d)
        if not d <= TYPE_LIMIT.get(t, LIMIT):
            fails.append(f"{t} {h}: deviation {d:.3g}")
    summary = ", ".join(f"{t} {c}" for t, (c, _) in sorted(per_type.items()))
    # The largest deviation, the type it comes from and that type's limit; and the largest among the others.
    wt = max(per_type, key=lambda t: per_type[t][1]) if per_type else "-"
    others = max((d for t, (_, d) in per_type.items() if t != wt), default=0.0)
    log(f"| {label} | {n} | {worst:.2e} ({wt}, limit {TYPE_LIMIT.get(wt, LIMIT):g}) | {others:.2e} | {'PASS' if not fails else 'FAIL'} |")
    for f in fails:
        log(f"|   {f} | | | |")
    return n, worst, fails, summary


def audit(path):
    doc = ezdxf.readfile(path)
    a = doc.audit()
    return len(a.errors), len(a.fixes), [f"{x.code}: {x.message}" for x in a.errors + a.fixes]


def scene(doc):
    """Model space as strokes (polylines) and one filled shapely geometry. R12 has no HATCH:
    gnomon writes pattern hatches there as their lines and solid fills as SOLID trapezoids, so
    pattern hatches count as their reference lines and fills are compared as areas. Blocks,
    dimensions and leaders are expanded, so their filled arrowheads count as fills too."""
    from shapely.geometry import Polygon
    from shapely.ops import unary_union

    strokes, fills = [], []

    def add(e):
        t = e.dxftype()
        if t in SKIP_TYPES:
            return
        if t == "INSERT":
            for ins in list(e.multi_insert()) if e.mcount > 1 else [e]:
                for v in ins.virtual_entities():
                    add(v)
        elif t in ("DIMENSION", "LEADER"):
            for v in e.virtual_entities():
                add(v)
        elif t == "HATCH":
            if e.dxf.solid_fill:
                region = None
                for loop in ezdxf_geometry(e):
                    if len(loop) >= 3:
                        poly = Polygon(loop).buffer(0)
                        region = poly if region is None else region.symmetric_difference(poly)
                if region is not None:
                    fills.append(region)
            elif e.pattern is not None:
                strokes.extend(reference_hatch_lines(e))
        elif t in ("SOLID", "TRACE"):
            # ezdxf already returns SOLID/TRACE corners in ring order (it swaps the 3rd and 4th).
            fills.append(Polygon([(p.x, p.y) for p in e.wcs_vertices()]).buffer(0))
        else:
            strokes.extend(ezdxf_geometry(e))

    for e in doc.modelspace():
        add(e)
    return strokes, (unary_union(fills) if fills else None)


def r12_curve_limit(doc):
    """R12 has no ELLIPSE or SPLINE: gnomon writes them as polylines within 1e-4 of each
    curve's bounding-box diagonal. A circle or arc in a tilted plane is an ellipse in plan
    and goes the same way. The bound is that, plus the reference flattening TOL."""
    from ezdxf import bbox

    def becomes_polyline(e):
        t = e.dxftype()
        return t in ("ELLIPSE", "SPLINE") or (t in ("CIRCLE", "ARC") and abs(Vec3(e.dxf.extrusion).normalize().z) < 1 - 1e-12)

    worst = 0.0
    for e in doc.modelspace():
        if becomes_polyline(e):
            b = bbox.extents([e])
            worst = max(worst, 1e-4 * math.hypot(b.size.x, b.size.y))
    return max(LIMIT, worst + TOL)


def fill_deviation(a, b):
    """Area of the symmetric difference over the perimeter: the mean width of the mismatch."""
    if a is None and b is None:
        return 0.0
    if a is None or b is None:
        return math.inf
    return a.symmetric_difference(b).area / max(a.length, 1e-9)


# ---------------------------------------------------------------- direction 1
log("# gnomon DXF validation\n")
log("## gnomon writes, ezdxf reads\n")
log("| file | ezdxf audit errors | audit fixes |")
log("|---|---|---|")
written = []
for v in ["R12", "R2000", "R2007"]:
    p = OUT / f"gnomon_sample_{v}.dxf"
    gnomon("sample", p, "--version", v)
    errs, fixes, msgs = audit(p)
    log(f"| {p.name} | {errs} | {fixes} |")
    for m in msgs:
        log(f"|   {m} | | |")
    written.append(p)
log("\nGeometry, ezdxf flattening against gnomon's, per entity (symmetric Hausdorff distance):\n")
log("| file | entities | largest deviation (type, its limit) | largest among other types | result |")
log("|---|---|---|---|---|")
total_fail = 0
for p in written:
    _, _, f, _ = compare(p, p.name)
    total_fail += len(f)

# The sample's 3D solid: its volume as ezdxf computes it from what gnomon wrote (ACIS SAT
# in R2000/R2007, a polyface mesh in R12) against gnomon's own volume.
# The sample solid is a 40 x 30 x 20 block minus a 48-sided prism of circumradius 8 through it.
g_vol = 40 * 30 * 20 - 0.5 * 48 * 8**2 * math.sin(2 * math.pi / 48) * 20
log("\n3D solid volume as ezdxf computes it from the file, against the exact volume of the sample (block minus 48-sided prism):\n")
log("| file | ezdxf volume | exact volume | relative difference | result |")
log("|---|---|---|---|---|")
for p in written:
    doc = ezdxf.readfile(p)
    vols = []
    for e in doc.modelspace():
        if e.dxftype() == "3DSOLID":
            # ezdxf parses the SAT; its mesh_from_body drops hole loops, so walk every loop.
            vols.append(sat_walk(acis.load_dxf(e))["volume"])
        elif e.dxftype() == "POLYLINE" and e.is_poly_face_mesh and len(list(e.vertices)) > 20:
            # from_polyface copies vertices per face; the merger shares them, so closure is testable.
            vols.append(MeshVertexMerger.from_polyface(e).diagnose().volume())
    e_vol = sum(vols)
    rel = abs(e_vol - g_vol) / g_vol
    ok = rel < 1e-9
    total_fail += 0 if ok else 1
    log(f"| {p.name} | {e_vol:.10g} | {g_vol:.10g} | {rel:.1e} | {'PASS' if ok else 'FAIL'} |")


# ---------------------------------------------------------------- direction 2
def build(version):
    doc = ezdxf.new(version, setup=True)
    msp = doc.modelspace()
    modern = version != "R12"
    neg = {"extrusion": (0, 0, -1)}
    msp.add_line((0, 0), (100, 20))
    msp.add_circle((10, 10), 5)
    msp.add_circle((30, 10), 5, dxfattribs=neg)
    msp.add_arc((50, 10), 8, 20, 250)
    msp.add_arc((70, 10), 8, 20, 250, dxfattribs=neg)
    msp.add_arc((90, 10), 8, 300, 60, dxfattribs={"extrusion": (0.3, 0.2, 0.9)})
    msp.add_point((5, 40))
    msp.add_solid([(0, 50), (10, 50), (0, 60), (10, 62)])
    msp.add_trace([(20, 50), (30, 50), (20, 60), (30, 62)])
    msp.add_solid([(40, 50), (50, 50), (40, 60), (50, 62)], dxfattribs=neg)
    msp.add_3dface([(0, 70, 0), (10, 70, 5), (10, 80, 10), (0, 80, 2)])
    p2 = msp.add_polyline2d([], dxfattribs={"closed": True})
    p2.append_formatted_vertices([(60, 50, 0.4), (80, 50, 0), (80, 65, -0.7), (60, 65, 0)], format="xyb")
    p2n = msp.add_polyline2d([], dxfattribs=neg)
    p2n.append_formatted_vertices([(90, 50, 0.4), (110, 50, 0), (110, 65, -0.7)], format="xyb")
    msp.add_polyline3d([(0, 90, 0), (10, 95, 5), (20, 90, 10), (30, 100, 0)])
    pf = msp.add_polyface()
    pf.append_faces([[(40, 90, 0), (50, 90, 0), (50, 100, 0), (40, 100, 0)], [(40, 90, 0), (50, 90, 0), (45, 95, 10)], [(50, 90, 0), (50, 100, 0), (45, 95, 10)]])
    pm = msp.add_polymesh(size=(3, 4))
    for i in range(3):
        for j in range(4):
            pm.set_mesh_vertex((i, j), (60 + j * 5, 90 + i * 5, (i * j) % 3))
    t = msp.add_text("Gnomon", height=3, dxfattribs={"rotation": 30})
    t.set_placement((120, 10), align=TextEntityAlignment.MIDDLE_CENTER)
    blk = doc.blocks.new("WIDGET")
    blk.add_circle((0, 0), 2)
    blk.add_line((-3, 0), (3, 0))
    blk.add_arc((0, 0), 3, 0, 90)
    blk.add_attdef("TAG", (0, -4), dxfattribs={"height": 1})
    nest = doc.blocks.new("PAIR")
    nest.add_blockref("WIDGET", (0, 0))
    nest.add_blockref("WIDGET", (10, 0), dxfattribs={"rotation": 45, "xscale": 0.5, "yscale": 0.5})
    r = msp.add_blockref("WIDGET", (130, 40), dxfattribs={"xscale": 2, "yscale": 1.5, "rotation": 30})
    r.add_auto_attribs({"TAG": "A1"})
    msp.add_blockref("WIDGET", (150, 40), dxfattribs={"xscale": -1, "rotation": 10})
    msp.add_blockref("WIDGET", (170, 40), dxfattribs=neg)
    msp.add_blockref("PAIR", (130, 70), dxfattribs={"rotation": 15})
    m = msp.add_blockref("WIDGET", (130, 90), dxfattribs={"column_count": 3, "row_count": 2, "column_spacing": 8, "row_spacing": 9})
    del m
    msp.add_linear_dim(base=(0, -15), p1=(0, 0), p2=(100, 20), dimstyle="EZDXF").render()
    msp.add_linear_dim(base=(-15, 0), p1=(0, 0), p2=(100, 20), angle=90, dimstyle="EZDXF").render()
    msp.add_aligned_dim(p1=(0, 0), p2=(100, 20), distance=10, dimstyle="EZDXF").render()
    msp.add_radius_dim(center=(10, 10), radius=5, angle=45, dimstyle="EZDXF").render()
    msp.add_diameter_dim(center=(30, 10), radius=5, angle=135, dimstyle="EZDXF").render()
    if modern:
        msp.add_angular_dim_3p(base=(50, 30), center=(50, 10), p1=(60, 10), p2=(50, 20), dimstyle="EZDXF").render()
        msp.add_lwpolyline([(0, 120, 0), (20, 120, 0.5), (20, 140, 0), (0, 140, -0.3)], format="xyb", close=True)
        msp.add_lwpolyline([(30, 120, 0), (50, 120, 0.5), (50, 140, 0)], format="xyb", dxfattribs=neg)
        msp.add_ellipse((80, 130), major_axis=(15, 5), ratio=0.4, start_param=0.3, end_param=4.0)
        msp.add_ellipse((110, 130), major_axis=(15, 5), ratio=0.4, start_param=0.3, end_param=4.0, dxfattribs=neg)
        msp.add_ellipse((140, 130), major_axis=(0, 10), ratio=0.6)
        msp.add_spline([(0, 160), (10, 175), (20, 155), (30, 170), (40, 160)])
        msp.add_open_spline([(50, 160), (60, 180), (70, 150), (80, 175)], degree=3)
        msp.add_rational_spline([(90, 160), (100, 180), (110, 150), (120, 175)], weights=[1, 3, 0.5, 1], degree=3)
        msp.add_cad_spline_control_frame([(130, 160), (140, 175), (150, 160), (140, 150), (132, 158)])
        msp.add_mtext("Line one\\PLine two", dxfattribs={"insert": (160, 10), "char_height": 2.5})
        h = msp.add_hatch(color=1)
        h.set_pattern_fill("ANSI31", scale=0.5, angle=15)
        path = h.paths.add_edge_path()
        path.add_line((0, 200), (30, 200))
        path.add_arc((30, 210), 10, -90, 90, ccw=True)
        path.add_line((30, 220), (0, 220))
        path.add_line((0, 220), (0, 200))
        h2 = msp.add_hatch(color=2)
        h2.set_pattern_fill("NET", scale=1.0, angle=0)
        p = h2.paths.add_edge_path()
        p.add_line((50, 200), (80, 200))
        p.add_ellipse((80, 210), major_axis=(0, -10), ratio=0.5, start_angle=0, end_angle=180, ccw=True)
        p.add_line((80, 220), (50, 220))
        p.add_line((50, 220), (50, 200))
        h3 = msp.add_hatch(color=3)
        h3.set_solid_fill()
        h3.paths.add_polyline_path([(100, 200, 0.5), (130, 200, 0), (130, 225, 0), (100, 225, 0)], is_closed=True)
        h3.paths.add_polyline_path([(110, 210), (120, 210), (115, 218)], is_closed=True)
        h4 = msp.add_hatch(color=4)
        h4.set_pattern_fill("ANSI37", scale=0.7, angle=0)
        p4 = h4.paths.add_edge_path()
        p4.add_arc((160, 210), 10, 0, 180, ccw=False)
        p4.add_line((150, 210), (170, 210))
        h5 = msp.add_hatch(color=5)
        h5.set_pattern_fill("ANSI31", scale=1.0)
        p5 = h5.paths.add_edge_path()
        p5.add_spline(control_points=[(190, 200), (200, 230), (215, 190), (225, 215)], knot_values=[0, 0, 0, 0, 1, 1, 1, 1], degree=3)
        p5.add_line((225, 215), (190, 200))
        msp.add_leader([(170, 60), (180, 70), (190, 70)], dimstyle="EZDXF")
    return doc


log("\n## ezdxf writes, gnomon reads\n")
log("| file | entities | largest deviation (type, its limit) | largest among other types | result |")
log("|---|---|---|---|---|")
for v in ["R12", "R2000", "R2004", "R2007", "R2010", "R2013", "R2018"]:
    doc = build(v)
    p = OUT / f"ezdxf_{v}.dxf"
    doc.saveas(p)
    _, _, f, _ = compare(p, p.name)
    total_fail += len(f)
    if v in ("R2000", "R2018"):
        pb = OUT / f"ezdxf_{v}_binary.dxf"
        doc.saveas(pb, fmt="bin")
        _, _, f, _ = compare(pb, pb.name)
        total_fail += len(f)

# Re-writing what gnomon read: ezdxf files -> gnomon -> DXF -> ezdxf audit.
log("\n## ezdxf file -> gnomon -> DXF, audited by ezdxf\n")
log("| file | audit errors | audit fixes | geometry vs original | limit | result |")
log("|---|---|---|---|---|---|")
for v in ["R12", "R2000", "R2018"]:
    src = OUT / f"ezdxf_{v}.dxf"
    for ver in ["R12", "R2000", "R2007"]:
        dst = OUT / f"regen_{v}_as_{ver}.dxf"
        gnomon("convert", src, dst, "--version", ver)
        errs, fixes, msgs = audit(dst)
        # The rewritten file's total geometry must match the original's: strokes (hatch pattern
        # lines included) by Hausdorff distance, filled areas by their symmetric difference.
        sa, fa = scene(ezdxf.readfile(src))
        sb, fb = scene(ezdxf.readfile(dst))
        d = max(hausdorff(sa, sb), fill_deviation(fa, fb))
        limit = r12_curve_limit(ezdxf.readfile(src)) if ver == "R12" else LIMIT
        ok = errs == 0 and d <= limit
        total_fail += 0 if ok else 1
        log(f"| {dst.name} | {errs} | {fixes} | {d:.2e} | {limit:.2e} | {'PASS' if ok else 'FAIL'} |")
        for m in msgs:
            log(f"|   {m} | | | |")

log(
    f"\n**{'ALL PASS' if total_fail == 0 else f'{total_fail} FAILURES'}** (deviation limit {LIMIT} drawing units, "
    f"LEADER {TYPE_LIMIT['LEADER']} for the arrowhead shape; R12 rewrites: 1e-4 of the size of each ellipse, spline and "
    f"tilted circle or arc, which R12 stores as polylines; reference flattening tolerance {TOL})."
)
(OUT / "dxf_report.md").write_text("\n".join(report_lines) + "\n")
sys.exit(1 if total_fail else 0)
