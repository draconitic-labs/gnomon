"""Validate gnomon's drawing and modelling commands from the outside.

Every case runs a command script through `gnomon run`, reads the drawing it saves with
ezdxf (and meshes it exports with trimesh), and checks the result against an independent
reference: exact geometry (tangency, incidence, distances, analytic areas and volumes),
shapely (mitred offsets, areas, polygon moments), ezdxf's own dimension measurement, and
manifold3d / trimesh (booleans, slices, sections, mass properties).

    python -I validate_commands.py /path/to/gnomon [out-dir]

Writes out/cmd/*.scr, *.dxf, *.stl and out/cmd_report.md; exits 1 on any failure.
"""

import math
import subprocess
import sys
from pathlib import Path

import ezdxf
import manifold3d as m3
import numpy as np
import trimesh
from shapely.geometry import LineString, MultiLineString, Point, Polygon
from shapely.geometry.polygon import orient
from shapely.ops import unary_union

sys.path.insert(0, str(Path(__file__).resolve().parent))  # python -I leaves the script's folder out
from solid_validate import sat_walk  # noqa: E402  (also patches ezdxf's multi-shell ACIS reader)
from exact import hatch_path_points, lwpolyline_points  # noqa: E402

GNOMON = Path(sys.argv[1]).resolve()
OUT = Path(sys.argv[2] if len(sys.argv) > 2 else Path(__file__).parent / "out").resolve() / "cmd"
OUT.mkdir(parents=True, exist_ok=True)

rows = []  # (case, quantity, gnomon, reference, deviation, limit)


def check(case, quantity, got, ref, limit, relative=False):
    got_f, ref_f = float(got), float(ref)
    dev = abs(got_f - ref_f) / (abs(ref_f) if relative and ref_f != 0 else 1.0)
    rows.append((case, quantity, got_f, ref_f, dev, limit))
    return dev <= limit


def run(name, script, out_ext="dxf"):
    """Run a gnomon command script; return (ezdxf document, printed log)."""
    scr = OUT / f"{name}.scr"
    scr.write_text(script)
    dxf = OUT / f"{name}.{out_ext}"
    r = subprocess.run([str(GNOMON), "run", str(scr), "-o", str(dxf)], capture_output=True, text=True, timeout=600)
    if r.returncode != 0:
        raise RuntimeError(f"{name}: gnomon failed: {r.stderr.strip()}")
    return ezdxf.readfile(dxf), r.stdout


def of_type(doc, t):
    return [e for e in doc.modelspace() if e.dxftype() == t]


def xy(v):
    return np.array([v[0], v[1]], dtype=float)


def line_dist(p, a, b):
    """Distance from p to the infinite line through a and b."""
    d = b - a
    return abs(d[0] * (p[1] - a[1]) - d[1] * (p[0] - a[0])) / np.linalg.norm(d)


def arc_ends(arc):
    c = xy(arc.dxf.center)
    r = arc.dxf.radius
    s, e = math.radians(arc.dxf.start_angle), math.radians(arc.dxf.end_angle)
    return c, r, c + r * np.array([math.cos(s), math.sin(s)]), c + r * np.array([math.cos(e), math.sin(e)])


def nearest_end(p, lines):
    """Distance from p to the nearest endpoint of the given LINE entities."""
    return min(min(np.linalg.norm(p - xy(l.dxf.start)), np.linalg.norm(p - xy(l.dxf.end))) for l in lines)


def massprop_values(log):
    """MASSPROP report lines -> {label: [numbers]}."""
    out = {}
    for line in log.splitlines():
        if ":" not in line:
            continue
        label, rest = line.split(":", 1)
        nums = []
        for tok in rest.replace("--", " ").split():
            try:
                nums.append(float(tok))
            except ValueError:
                pass
        out[label.strip()] = nums
    return out


def polygon_moments(poly):
    """Area, first moments and second moments (about the origin) of a shapely polygon with holes,
    by Green's theorem on its rings: Ix = ∫y², Iy = ∫x², Ixy = ∫xy."""
    poly = orient(poly, 1.0)
    A = Sx = Sy = Ix = Iy = Ixy = 0.0
    for ring in [poly.exterior, *poly.interiors]:
        p = np.asarray(ring.coords)[:-1]
        x0, y0 = p[:, 0], p[:, 1]
        x1, y1 = np.roll(x0, -1), np.roll(y0, -1)
        c = x0 * y1 - x1 * y0
        A += c.sum() / 2
        Sx += ((x0 + x1) * c).sum() / 6
        Sy += ((y0 + y1) * c).sum() / 6
        Ix += ((y0 * y0 + y0 * y1 + y1 * y1) * c).sum() / 12
        Iy += ((x0 * x0 + x0 * x1 + x1 * x1) * c).sum() / 12
        Ixy += ((x0 * y1 + 2 * x0 * y0 + 2 * x1 * y1 + x1 * y0) * c).sum() / 24
    return A, Sx / A, Sy / A, Ix, Iy, Ixy


def circle_poly(cx, cy, r, n=200000):
    t = np.linspace(0, 2 * math.pi, n, endpoint=False)
    return Polygon(np.c_[cx + r * np.cos(t), cy + r * np.sin(t)])


def entity_points(e, tol=1e-7):
    """Points along a curve entity, ezdxf's own flattening."""
    t = e.dxftype()
    if t == "LWPOLYLINE":
        return np.array(lwpolyline_points(e, tol))
    if t in ("CIRCLE", "ARC", "ELLIPSE", "SPLINE"):
        return np.array([(p.x, p.y) for p in e.flattening(tol)])
    if t == "LINE":
        return np.array([xy(e.dxf.start), xy(e.dxf.end)])
    raise ValueError(t)


def stl(name):
    """An ASCII STL gnomon wrote (STLOUT ... No): full double precision; duplicates merged."""
    return trimesh.load(OUT / name, file_type="stl")


def manifold(mesh):
    return m3.Manifold(m3.Mesh64(vert_properties=np.ascontiguousarray(mesh.vertices, dtype=np.float64), tri_verts=np.ascontiguousarray(mesh.faces.astype(np.uint64))))


DEBUG = False
GEO = 1e-9  # exact geometric relations, drawing units (drawings span ~100 units)

# ---------------------------------------------------------------- 2D construction and editing

# FILLET of two lines meeting at 37°: the arc is tangent to both lines and ends where they end.
a37 = math.radians(37)
far = (80 * math.cos(a37), 80 * math.sin(a37))
pick2 = (50 * math.cos(a37), 50 * math.sin(a37))
doc, _ = run("fillet_lines", f"LINE 0,0 100,0\n\nLINE 0,0 {far[0]!r},{far[1]!r}\n\nFILLET R 15 60,0 {pick2[0]!r},{pick2[1]!r}\n")
(arc,) = of_type(doc, "ARC")
lines = of_type(doc, "LINE")
c, r, s, e = arc_ends(arc)
check("FILLET lines 37°", "radius", r, 15, GEO)
check("FILLET lines 37°", "centre to line 1 − r", line_dist(c, np.zeros(2), np.array([1.0, 0])), 15, GEO)
check("FILLET lines 37°", "centre to line 2 − r", line_dist(c, np.zeros(2), np.array(far)), 15, GEO)
check("FILLET lines 37°", "arc start to a line end", nearest_end(s, lines), 0, GEO)
check("FILLET lines 37°", "arc end to a line end", nearest_end(e, lines), 0, GEO)
check("FILLET lines 37°", "tangent length r/tan(θ/2)", min(np.linalg.norm(xy(l.dxf.start)) for l in lines), 15 / math.tan(a37 / 2), GEO)

# FILLET of a line and a circle: the arc touches the line and the circle (external tangency).
doc, _ = run("fillet_line_circle", "LINE 0,0 100,0\n\nCIRCLE 50,30 12\nFILLET R 10 30,0 50,18\n")
(arc,) = of_type(doc, "ARC")
(circ,) = of_type(doc, "CIRCLE")
c, r, s, e = arc_ends(arc)
cc = xy(circ.dxf.center)
check("FILLET line–circle", "centre to line − r", line_dist(c, np.zeros(2), np.array([1.0, 0])), 10, GEO)
check("FILLET line–circle", "centre distance − (R + r)", np.linalg.norm(c - cc), 12 + 10, GEO)
ends = sorted([s, e], key=lambda p: abs(p[1]))
check("FILLET line–circle", "arc end on the line", abs(ends[0][1]), 0, GEO)
check("FILLET line–circle", "arc end on the circle", np.linalg.norm(ends[1] - cc), 12, GEO)

# CHAMFER with distances 10 and 6.
doc, _ = run("chamfer", "LINE 0,0 100,0\n\nLINE 0,0 0,80\n\nCHAMFER D 10 6 50,0 0,40\n")
lines = of_type(doc, "LINE")
pts = [xy(l.dxf.start) for l in lines] + [xy(l.dxf.end) for l in lines]
check("CHAMFER 10, 6", "first line trimmed to (10, 0)", min(np.linalg.norm(p - [10, 0]) for p in pts), 0, GEO)
check("CHAMFER 10, 6", "second line trimmed to (0, 6)", min(np.linalg.norm(p - [0, 6]) for p in pts), 0, GEO)
check("CHAMFER 10, 6", "corner removed: nearest end is (0, 6)", min(np.linalg.norm(p) for p in pts), 6, GEO)
joins = [l for l in lines if {tuple(np.round(xy(l.dxf.start), 9)), tuple(np.round(xy(l.dxf.end), 9))} == {(10.0, 0.0), (0.0, 6.0)}]
check("CHAMFER 10, 6", "chamfer line from (10, 0) to (0, 6)", len(joins), 1, 0)

# TRIM three lines at a circle: every new endpoint lies on the circle.
on_circle = (50 + 20 * math.cos(math.radians(120)), 50 + 20 * math.sin(math.radians(120)))
doc, _ = run("trim", f"CIRCLE 50,50 20\nLINE 0,50 100,50\n\nLINE 50,0 50,100\n\nLINE 0,0 100,100\n\nTRIM {on_circle[0]!r},{on_circle[1]!r}\n\n40,50\n50,40\n40,40\n\n")
lines = of_type(doc, "LINE")
originals = [np.array(p, float) for p in [(0, 50), (100, 50), (50, 0), (50, 100), (0, 0), (100, 100)]]
worst = 0.0
for l in lines:
    for p in (xy(l.dxf.start), xy(l.dxf.end)):
        if min(np.linalg.norm(p - q) for q in originals) > 1e-9:
            worst = max(worst, abs(np.linalg.norm(p - [50, 50]) - 20))
check("TRIM at a circle", "line pieces", len(lines), 6, 0)
check("TRIM at a circle", "new endpoints: | |p − c| − r |", worst, 0, GEO)
check("TRIM at a circle", "length removed", 600 / 100 * 0 + sum(np.linalg.norm(xy(l.dxf.end) - xy(l.dxf.start)) for l in lines), 100 + 100 + 100 * math.sqrt(2) - 3 * 40, GEO)

# EXTEND a line to an arc: the new end lies on the arc, on the line's own direction.
doc, _ = run("extend", "ARC C 0,0 50,0 0,50\nLINE 10,10 20,15\n\nEXTEND 35.35533905932738,35.35533905932738\n\n20,15\n\n")
(l,) = of_type(doc, "LINE")
p = xy(l.dxf.end) if np.linalg.norm(xy(l.dxf.end) - [10, 10]) > 1e-9 else xy(l.dxf.start)
check("EXTEND to an arc", "|end| − r", np.linalg.norm(p), 50, GEO)
check("EXTEND to an arc", "end off the original line", line_dist(p, np.array([10.0, 10]), np.array([20.0, 15])), 0, GEO)

# OFFSET of a closed polyline with a semicircular end, both sides, against shapely's mitred buffer.
doc, _ = run("offset", "PLINE 0,0 60,0 A 60,30 L 0,30 C\nOFFSET 4 30,0 30,-10\n\nOFFSET 3 30,0 30,10\n\n")
polys = of_type(doc, "LWPOLYLINE")
src = Polygon(entity_points(polys[0]))
outer, inner = Polygon(entity_points(polys[1])), Polygon(entity_points(polys[2]))
# Outside, corners are mitred (OFFSETGAPTYPE 0): shapely's mitred buffer of the exact outline.
ref = src.buffer(4, join_style=2, mitre_limit=10, quad_segs=4096)
check("OFFSET outside 4", "Hausdorff to mitred buffer", outer.exterior.hausdorff_distance(ref.exterior), 0, 1e-5)
# (Flattening the arcs at 1e-7 loses about (2/3)·1e-7·arc length of area: ~1.3e-9 relative.)
check("OFFSET outside 4", "area vs 64·38 + π·19²/2", outer.area, 64 * 38 + math.pi * 19**2 / 2, 1e-8, relative=True)
# Inside, every corner is convex: each point of the offset lies exactly 3 from the outline.
dists = [src.exterior.distance(Point(p)) for p in inner.exterior.coords]
check("OFFSET inside 3", "max | distance to outline − 3 |", max(abs(d - 3) for d in dists), 0, 1e-6)
check("OFFSET inside 3", "area vs 57·24 + π·12²/2", inner.area, 57 * 24 + math.pi * 12**2 / 2, 1e-8, relative=True)

# CIRCLE TTR: tangent to two lines, and to a line and a circle.
doc, _ = run("ttr", "LINE 0,0 100,0\n\nLINE 0,0 60,80\n\nCIRCLE TTR 50,0 30,40 9\nCIRCLE 150,40 14\nLINE 100,0 200,0\n\nCIRCLE TTR 140,0 140,28 15\n")
by_r = {round(c.dxf.radius, 9): xy(c.dxf.center) for c in of_type(doc, "CIRCLE")}
p9, p15 = by_r[9.0], by_r[15.0]
check("CIRCLE TTR lines", "centre to line 1 − r", line_dist(p9, np.zeros(2), np.array([1.0, 0])), 9, GEO)
check("CIRCLE TTR lines", "centre to line 2 − r", line_dist(p9, np.zeros(2), np.array([60.0, 80])), 9, GEO)
check("CIRCLE TTR line–circle", "centre to line − r", line_dist(p15, np.array([100.0, 0]), np.array([200.0, 0])), 15, GEO)
check("CIRCLE TTR line–circle", "centre distance − (R + r)", np.linalg.norm(p15 - [150, 40]), 29, GEO)

# HATCH by internal point, a rectangle with a circular island: area against the exact value.
doc, _ = run("hatch", "RECTANG 0,0 40,30\nCIRCLE 28,12 6\nHATCH P SOLID 5,5\n\n")
(h,) = of_type(doc, "HATCH")
loops = [Polygon([(p.x, p.y) for p in hatch_path_points(pth)]) for pth in h.paths]
region = loops[0]
for lp in loops[1:]:
    region = region.symmetric_difference(lp)
check("HATCH internal point", "area", region.area, 1200 - math.pi * 36, 1e-7, relative=True)

# Dimensions: ezdxf's own measurement from the definition points gnomon wrote.
doc, _ = run(
    "dims",
    "LINE 0,0 30,40\n\nLINE 100,0 160,0\n\nLINE 100,0 130,30\n\nCIRCLE 200,0 12.5\n"
    "DIMLINEAR 0,0 30,40 15,-8\nDIMALIGNED 0,0 30,40 -10,20\nDIMANGULAR 140,0 120,20 150,15\nDIMRADIUS 212.5,0 220,10\nDIMDIAMETER 187.5,0 180,-10\n",
)
dims = of_type(doc, "DIMENSION")
want = [("DIMLINEAR", 30.0), ("DIMALIGNED", 50.0), ("DIMANGULAR", 45.0), ("DIMRADIUS", 12.5), ("DIMDIAMETER", 25.0)]
for (label, ref), d in zip(want, dims):
    check(label, "ezdxf get_measurement()", d.get_measurement(), ref, GEO)

# ARRAY: polar (7 copies, rotated) and rectangular (3 rows × 4 columns).
doc, _ = run("array", "CIRCLE 50,0 3\nARRAY L  P 0,0 7  Y\nPOINT 200,0\n-ARRAY L  R 3 4 12 20\n")
centres = sorted((xy(c.dxf.center) for c in of_type(doc, "CIRCLE")), key=lambda p: math.atan2(p[1], p[0]) % (2 * math.pi))
ref = [50 * np.array([math.cos(2 * math.pi * k / 7), math.sin(2 * math.pi * k / 7)]) for k in range(7)]
check("ARRAY polar 7", "copies", len(centres), 7, 0)
check("ARRAY polar 7", "max centre error", max(np.linalg.norm(a - b) for a, b in zip(centres, ref)), 0, GEO)
got = sorted((round(p.dxf.location.x, 9), round(p.dxf.location.y, 9)) for p in of_type(doc, "POINT"))
ref = sorted((200 + 20 * j, 12 * i) for i in range(3) for j in range(4))
check("ARRAY rectangular 3×4", "copies", len(got), 12, 0)
check("ARRAY rectangular 3×4", "max position error", max(math.dist(a, b) for a, b in zip(got, ref)), 0, GEO)

# ROTATE, SCALE (base point) and MIRROR, against the matrices.
doc, _ = run("transforms", "LINE 10,0 20,5\n\nROTATE L  3,4 30\nSCALE L  5,5 2.5\nMIRROR L  0,0 1,2 Y\n")
(l,) = of_type(doc, "LINE")
t = math.radians(30)
R = np.array([[math.cos(t), -math.sin(t)], [math.sin(t), math.cos(t)]])
u = np.array([1.0, 2.0]) / math.sqrt(5)
M = 2 * np.outer(u, u) - np.eye(2)
ref = [M @ ((R @ (np.array(p) - [3, 4]) + [3, 4] - [5, 5]) * 2.5 + [5, 5]) for p in [(10, 0), (20, 5)]]
check("ROTATE + SCALE + MIRROR", "start error", np.linalg.norm(xy(l.dxf.start) - ref[0]), 0, GEO)
check("ROTATE + SCALE + MIRROR", "end error", np.linalg.norm(xy(l.dxf.end) - ref[1]), 0, GEO)

# MASSPROP of a region with a hole against Green's-theorem moments of the shapely polygon.
doc, log = run("massprop_region", "LUPREC 8\nRECTANG 0,0 40,30\nCIRCLE 28,12 6\nREGION ALL\n\nSUBTRACT 0,15  34,12  \nMASSPROP 0,15 \n")
mp = massprop_values(log)
A, cx, cy, Ix, Iy, Ixy = polygon_moments(Polygon([(0, 0), (40, 0), (40, 30), (0, 30)]).difference(circle_poly(28, 12, 6)))
for label, got, ref in [
    ("area", mp["Area"][0], A),
    ("centroid x", mp["Centroid"][0], cx),
    ("centroid y", mp["Centroid"][1], cy),
    ("Ix = ∫y² dA", mp["Moments of inertia"][0], Ix),
    ("Iy = ∫x² dA", mp["Moments of inertia"][1], Iy),
    ("Ixy = ∫xy dA", mp["Product of inertia"][0], Ixy),
]:
    check("MASSPROP region", label, got, ref, 1e-7, relative=True)

# ---------------------------------------------------------------- 3D modelling


def mass_reference(mesh):
    """Volume, area, centroid, moments and products about the origin, principal moments, by trimesh."""
    V, c = mesh.volume, mesh.center_mass
    Ic = mesh.moment_inertia  # about the centroid, unit density
    I0 = Ic + V * (np.dot(c, c) * np.eye(3) - np.outer(c, c))
    return V, mesh.area, c, np.diag(I0), np.array([-I0[0, 1], -I0[1, 2], -I0[2, 0]]), np.sort(np.linalg.eigvalsh(Ic))


def check_massprop(case, log, mesh):
    mp = massprop_values(log)
    V, area, c, I, P, pm = mass_reference(mesh)
    check(case, "MASSPROP volume", mp["Volume"][0], V, 1e-7, relative=True)
    check(case, "MASSPROP surface area", mp["Surface area"][0], area, 1e-7, relative=True)
    for k, axis in enumerate("XYZ"):
        check(case, f"MASSPROP centroid {axis}", mp["Centroid"][k], c[k], 1e-6)
        check(case, f"MASSPROP I{axis.lower()}{axis.lower()} (origin)", mp["Moments of inertia"][k], I[k], 1e-7, relative=True)
    for k, name in enumerate(["XY", "YZ", "ZX"]):
        check(case, f"MASSPROP product {name}", mp["Products of inertia"][k], P[k], 1e-7, relative=True)
    check(case, "MASSPROP principal moments", max(abs(np.sort(mp["Principal moments about centroid"]) - pm) / pm.max()), 0, 1e-7)


def check_closed(case, mesh):
    check(case, "watertight (trimesh)", float(mesh.is_watertight), 1, 0)
    check(case, "consistent winding (trimesh)", float(mesh.is_winding_consistent), 1, 0)


# Block minus a cylinder: the boolean against manifold3d on gnomon's own inputs, mass properties
# against trimesh, and the 3DSOLID in the DXF read back through ezdxf's ACIS parser.
doc, log = run(
    "solid_subtract",
    "LUPREC 8\nBOX 0,0,0 40,30,20\nSTLOUT L  N sub_a.stl\nCYLINDER 28,12,-1 6 22\nSTLOUT L  N sub_b.stl\n"
    "SUBTRACT 0,15  34,12  \nSTLOUT ALL  N sub_r.stl\nMASSPROP 0,15 \nEXPORT sub_r.sat\nEXPORT sub_r.obj\n",
)
res = stl("sub_r.stl")
check_closed("SUBTRACT block − cylinder", res)
ref = manifold(stl("sub_a.stl")) - manifold(stl("sub_b.stl"))
check("SUBTRACT block − cylinder", "volume vs manifold3d", res.volume, ref.volume(), 1e-9, relative=True)
check("SUBTRACT block − cylinder", "surface area vs manifold3d", res.area, ref.surface_area(), 1e-9, relative=True)
check("SUBTRACT block − cylinder", "genus vs manifold3d", 1 - res.euler_number / 2, ref.genus(), 0)
check_massprop("SUBTRACT block − cylinder", log, res)
(solid,) = of_type(doc, "3DSOLID")
check("3DSOLID in DXF", "volume, ezdxf ACIS parse", sat_walk(ezdxf.acis.api.load_dxf(solid))["volume"], res.volume, 1e-9, relative=True)
check("SAT export", "volume, ezdxf ACIS parse", sat_walk(ezdxf.acis.api.load((OUT / "sub_r.sat").read_text()))["volume"], res.volume, 1e-9, relative=True)
obj = trimesh.load(OUT / "sub_r.obj", file_type="obj", force="mesh")
check("OBJ export", "volume, trimesh", obj.volume, res.volume, 1e-9, relative=True)
run("solid_import", "IMPORT sub_r.sat\nSTLOUT ALL  N imp_sat.stl\nERASE ALL\n\nIMPORT sub_r.obj\nSTLOUT ALL  N imp_obj.stl\n")
check("SAT import", "volume after round trip", stl("imp_sat.stl").volume, res.volume, 1e-9, relative=True)
check("OBJ import", "volume after round trip", stl("imp_obj.stl").volume, res.volume, 1e-9, relative=True)

# UNION of a block and a sphere poking out of it; INTERSECT of two crossed cylinders.
run("solid_union", "BOX 0,0,0 40,30,20\nSTLOUT L  N uni_a.stl\nSPHERE 20,15,20 12\nSTLOUT L  N uni_b.stl\nUNION ALL\n\nSTLOUT ALL  N uni_r.stl\n")
res = stl("uni_r.stl")
check_closed("UNION block + sphere", res)
ref = manifold(stl("uni_a.stl")) + manifold(stl("uni_b.stl"))
check("UNION block + sphere", "volume vs manifold3d", res.volume, ref.volume(), 1e-9, relative=True)
check("UNION block + sphere", "surface area vs manifold3d", res.area, ref.surface_area(), 1e-9, relative=True)
run(
    "solid_intersect",
    "CYLINDER 0,0,-20 10 40\nSTLOUT L  N int_a.stl\nCYLINDER 0,0,-20 10 40\nROTATE3D L  X 0,0,0 90\nSTLOUT L  N int_b.stl\nINTERSECT ALL\n\nSTLOUT ALL  N int_r.stl\n",
)
res = stl("int_r.stl")
check_closed("INTERSECT crossed cylinders", res)
ref = manifold(stl("int_a.stl")) ^ manifold(stl("int_b.stl"))
check("INTERSECT crossed cylinders", "volume vs manifold3d", res.volume, ref.volume(), 1e-9, relative=True)
check("INTERSECT crossed cylinders", "volume vs 16r³/3 (faceted)", res.volume, 16 * 1000 / 3, 2e-2, relative=True)

# SLICE by a plane through three points, both halves, against manifold3d's split.
run("solid_slice", "BOX 0,0,0 40,30,20\nSTLOUT L  N sl_a.stl\nSLICE L  0,0,5 40,0,15 0,30,10 B\nSTLOUT ALL  N sl_r.stl\n")
parts = manifold(stl("sl_r.stl")).decompose()  # the two pieces gnomon made, as separate shells
n = np.cross(np.array([40, 0, 10.0]), np.array([0, 30, 5.0]))
n /= np.linalg.norm(n)
up, down = manifold(stl("sl_a.stl")).split_by_plane(n.tolist(), float(n @ [0, 0, 5]))
check("SLICE 3 points", "parts", len(parts), 2, 0)
check("SLICE 3 points", "volumes vs manifold3d", max(abs(np.sort([p.volume() for p in parts]) - np.sort([up.volume(), down.volume()]))) / 24000, 0, 1e-12)

# SECTION at z = 10 against manifold3d's planar slice of the same solid.
doc, _ = run("solid_section", "BOX 0,0,0 40,30,20\nCYLINDER 28,12,-1 6 22\nSUBTRACT 0,15  34,12  \nSTLOUT ALL  N sec_r.stl\nSECTION ALL  XY 0,0,10\n")
loops = [Polygon([(v.dxf.location.x, v.dxf.location.y) for v in pl.vertices]) for pl in of_type(doc, "POLYLINE")]
got = loops[0]
for lp in loops[1:]:
    got = got.symmetric_difference(lp)
# manifold3d's own planar slice of the same solid (rings combined even-odd).
rings = [Polygon(r) for r in manifold(stl("sec_r.stl")).slice(10.0).to_polygons()]
ref = rings[0]
for rg in rings[1:]:
    ref = ref.symmetric_difference(rg)
check("SECTION z = 10", "area vs manifold3d slice", got.area, ref.area, 1e-9, relative=True)
check("SECTION z = 10", "symmetric difference vs manifold3d slice", got.symmetric_difference(ref).area, 0, 1e-9)

# EXTRUDE, REVOLVE and SWEEP against analytic volumes (fine faceting, FACETDEV 1e-5).
_, _ = run("extrude", "FACETDEV 0.00001\nPLINE 0,0 60,0 A 60,30 L 0,30 C\nEXTRUDE L  15\nSTLOUT ALL  N ext.stl\n")
res = stl("ext.stl")
check_closed("EXTRUDE slot 15", res)
check("EXTRUDE slot 15", "volume vs (60·30 + π·15²/2)·15", res.volume, (1800 + math.pi * 225 / 2) * 15, 1e-4, relative=True)
_, _ = run("revolve", "FACETDEV 0.00001\nRECTANG 10,0 20,30\nREVOLVE L  Y 360\nSTLOUT ALL  N rev.stl\n")
res = stl("rev.stl")
check_closed("REVOLVE ring 360°", res)
check("REVOLVE ring 360°", "volume vs π(20² − 10²)·30", res.volume, math.pi * 300 * 30, 1e-4, relative=True)
_, _ = run("sweep", "FACETDEV 0.00001\nCIRCLE 200,200 2\nPLINE 0,0 50,0 50,40 80,40\n\nSWEEP 202,200  25,0\nSTLOUT ALL  N swp.stl\n")
res = stl("swp.stl")
check_closed("SWEEP circle along polyline", res)
check("SWEEP circle along polyline", "volume vs πr²·L (mitred joints)", res.volume, math.pi * 4 * 120, 1e-4, relative=True)

# FLATSHOT: the outline of the projected solid lies on visible lines; hidden lines lie inside it.
doc, _ = run("flatshot", "BOX 0,0,0 40,30,20\nCYLINDER 28,12,-1 6 22\nSUBTRACT 0,15  34,12  \nSTLOUT ALL  N fs.stl\nFLATSHOT Front 100,0\n")
mesh = stl("fs.stl")
tri = mesh.vertices[mesh.faces][:, :, [0, 2]]  # front view: screen x = x, screen y = z
shadow = unary_union([Polygon(t).buffer(0) for t in tri if Polygon(t).area > 1e-12])
off = np.array([100.0, 0.0]) - np.array([shadow.bounds[0], shadow.bounds[1]])
vis, hid = [], []
for l in of_type(doc, "LINE") + of_type(doc, "LWPOLYLINE"):
    pts = [xy(l.dxf.start), xy(l.dxf.end)] if l.dxftype() == "LINE" else [np.array(p) for p in lwpolyline_points(l)]
    seg = LineString([p - off for p in pts])
    (hid if l.dxf.layer == "Hidden" else vis).append(seg)
vis_ml = MultiLineString(vis)
boundary = shadow.boundary
samples = [boundary.interpolate(t, normalized=True) for t in np.linspace(0, 1, 2001)]
check("FLATSHOT front", "outline off visible lines (max)", max(vis_ml.distance(p) for p in samples), 0, 1e-9)
check("FLATSHOT front", "hidden lines", float(len(hid) >= 2), 1, 0)
check("FLATSHOT front", "hidden lines outside the outline", max(shadow.distance(Point(h.interpolate(0.5, normalized=True))) for h in hid), 0, 1e-9)
hole_x = mesh.vertices[np.abs(np.hypot(mesh.vertices[:, 0] - 28, mesh.vertices[:, 1] - 12) - 6) < 1e-6][:, 0]
hx = np.array([c[0] for h in hid for c in h.coords])
check("FLATSHOT front", "hidden x-range vs hole silhouette", max(abs(hx.min() - hole_x.min()), abs(hx.max() - hole_x.max())), 0, 1e-9)

# Hidden-line views against ray casting. The reference samples every feature edge (faces
# meeting at more than 30°) and every silhouette edge of gnomon's exported mesh, casts a
# ray from each sample towards the viewer (Möller–Trumbore, numpy) and projects it with
# the conventional view frame: screen right = Z × towards-viewer, screen up = towards-viewer
# × right. A visible sample must lie on a visible line of the drawing; a hidden sample on a
# hidden line, or under a visible line where the reference also sees visible geometry.


def ray_hidden(points, w, tris, eps):
    v0, e1, e2 = tris[:, 0], tris[:, 1] - tris[:, 0], tris[:, 2] - tris[:, 0]
    pvec = np.cross(w, e2)
    det = (e1 * pvec).sum(1)
    ok = np.abs(det) > 1e-14
    inv = np.where(ok, 1.0 / np.where(ok, det, 1.0), 0.0)
    out = np.zeros(len(points), bool)
    for i, p in enumerate(points):
        tv = p - v0
        u = (tv * pvec).sum(1) * inv
        q = np.cross(tv, e1)
        v = (q @ w) * inv
        t = (e2 * q).sum(1) * inv
        out[i] = bool(np.any(ok & (u >= -1e-12) & (v >= -1e-12) & (u + v <= 1 + 1e-12) & (t > eps)))
    return out


def check_view(case, mesh, doc, layer_vis, at, towards):
    w = np.asarray(towards, float) / np.linalg.norm(towards)
    r = np.cross([0.0, 0.0, 1.0], w)
    r = r / np.linalg.norm(r) if np.linalg.norm(r) > 1e-12 else np.array([1.0, 0.0, 0.0])
    u = np.cross(w, r)
    scale = float(np.linalg.norm(mesh.extents))
    fn = mesh.face_normals
    adj, edges = mesh.face_adjacency, mesh.face_adjacency_edges
    facing = fn @ w
    feature = mesh.face_adjacency_angles > math.radians(30)
    silhouette = (facing[adj[:, 0]] > 1e-9) != (facing[adj[:, 1]] > 1e-9)
    tris = mesh.triangles
    proj = lambda P: np.c_[P @ r, P @ u]
    # The drawing: visible and hidden polylines, placed with the view's lower-left at `at`.
    vis, hid = [], []
    for e in of_type(doc, "LINE") + of_type(doc, "LWPOLYLINE"):
        pts = [xy(e.dxf.start), xy(e.dxf.end)] if e.dxftype() == "LINE" else [np.array(p) for p in lwpolyline_points(e)]
        (hid if e.dxf.layer == "Hidden" else vis if e.dxf.layer == layer_vis else []).append(LineString(pts))
    allv = proj(mesh.vertices)
    off = np.asarray(at, float) - allv.min(0)
    vis_ml, hid_ml = MultiLineString(vis), MultiLineString(hid) if hid else None
    samples, flags, ref_vis = [], [], []
    for k in np.nonzero(feature | silhouette)[0]:
        a, b = mesh.vertices[edges[k, 0]], mesh.vertices[edges[k, 1]]
        if np.linalg.norm(proj(np.array([b - a]))) < 1e-9 * scale:
            continue  # seen end-on
        n = max(4, int(np.linalg.norm(b - a) / (0.005 * scale)))
        t = (np.arange(n) + 0.5) / n
        P = a + np.outer(t, b - a)
        h = ray_hidden(P + w * 1e-7 * scale, w, tris, 1e-7 * scale)
        Q = proj(P) + off
        samples.append(Q)
        flags.append(h)
        if not h.any():
            ref_vis.append(LineString(proj(np.array([a, b])) + off))  # the whole edge is visible
        elif (~h).sum() >= 2:
            ref_vis.append(LineString(Q[~h]))
    Q, H = np.vstack(samples), np.concatenate(flags)
    ref_vis_ml = MultiLineString(ref_vis)
    tol = 1e-6 * scale
    bad_vis = sum(1 for q, h in zip(Q, H) if not h and vis_ml.distance(Point(q)) > tol)
    bad_hid = 0
    for q, h in zip(Q, H):
        if not h:
            continue
        pt = Point(q)
        if hid_ml is not None and hid_ml.distance(pt) <= tol:
            continue
        if vis_ml.distance(pt) <= tol and ref_vis_ml.distance(pt) <= tol:
            continue  # hidden edge under a visible one
        bad_hid += 1
        if DEBUG:
            print(case, "hidden sample", q - off, "to visible", vis_ml.distance(pt), "to ref visible", ref_vis_ml.distance(pt), "to hidden", hid_ml.distance(pt) if hid_ml else None)
    check(case, f"visible samples not on visible lines (of {int((~H).sum())})", bad_vis, 0, 0)
    check(case, f"hidden samples not on hidden lines (of {int(H.sum())})", bad_hid, 0, 0)


model = (
    "RECTANG F 5 0,0 80,40\nEXTRUDE L  10\nCYLINDER 40,20,0 14 30\nUNION ALL\n\n"
    "CYLINDER 12,20,-1 4 12\nCYLINDER 68,20,-1 4 12\nCYLINDER 40,20,-1 8 32\nSUBTRACT 40,0  16,20 72,20 48,20  \n"
    "STLOUT ALL  N pb.stl\n-LAYER M Views\n\n"
)
for view, towards in [("Front", (0, -1, 0)), ("Right", (1, 0, 0)), ("SEiso", (1, -1, 1))]:
    doc, _ = run(f"hlr_{view}", model + f"FLATSHOT {view} 200,0\n")
    check_view(f"FLATSHOT {view} vs ray casting", stl("pb.stl"), doc, "Views", (200, 0), towards)

# ---------------------------------------------------------------- report

fails = [r for r in rows if not r[4] <= r[5]]
lines = [
    "# gnomon command validation",
    "",
    f"{len(rows)} checks, {len(rows) - len(fails)} passed, {len(fails)} failed.",
    "",
    "| case | quantity | gnomon | reference | deviation | limit | result |",
    "|---|---|---|---|---|---|---|",
]
for case, q, got, ref, dev, lim in rows:
    lines.append(f"| {case} | {q} | {got:.12g} | {ref:.12g} | {dev:.1e} | {lim:.0e} | {'PASS' if dev <= lim else 'FAIL'} |")
report = OUT.parent / "cmd_report.md"
report.write_text("\n".join(lines) + "\n")
for case, q, got, ref, dev, lim in fails:
    print(f"FAIL {case}: {q}: gnomon {got!r} reference {ref!r} (deviation {dev:.2e}, limit {lim:.0e})")
print(f"{len(rows)} checks, {len(fails)} failed; report: {report}")
sys.exit(1 if fails else 0)
