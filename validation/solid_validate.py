#!/usr/bin/env python3
"""Cross-validate gnomon's polyhedral solids against independent libraries.

Workflow (from the repository root):

    target/.../examples/solid_validate validation/out/solid     # gnomon exports
    python validation/solid_validate.py prepare                  # foreign inputs
    target/.../examples/solid_validate validation/out/solid     # gnomon re-runs, imports them
    python validation/solid_validate.py check                    # compare, write the report

`prepare` writes meshes made by trimesh, manifold3d and ezdxf into
validation/out/solid/in/ (binary and ASCII STL, OBJ, SAT, including ezdxf's
re-export of gnomon's own SAT files) with the volumes and shell counts the
files define. `check` compares:

- gnomon's exported meshes with trimesh (watertight, winding, volume, area,
  centroid, inertia tensor) and with the closed-form polyhedral volumes;
- gnomon's random booleans with manifold3d run on the same inputs;
- gnomon's sections and slices with manifold3d's slice and split_by_plane;
- gnomon's hidden-line views with an independent ray test of every feature
  and silhouette edge, sampled along its length;
- gnomon's SAT files with ezdxf's ACIS parser (topology counts, volume of
  faces with holes, mesh_from_body, DXF 3DSOLID embedding);
- gnomon's imports of the foreign files with the volumes they define.

The report goes to validation/out/solid_report.md.
"""
from __future__ import annotations

import json
import math
import pathlib
import sys

import ezdxf
import manifold3d as m3
import numpy as np
import trimesh
from ezdxf.acis import api as acis
from ezdxf.render import MeshBuilder

# ezdxf 1.4.5 reads a shell's next-shell pointer with restore_entity("next_shell", ...),
# which demands a record type ending in "next_shell", so it rejects every lump
# with more than one shell (a solid with a void). Patch that one call to expect "shell".
from ezdxf.acis import entities as _acis_entities


def _shell_restore_common(self, loader, entity_factory):
    _acis_entities.SupportsPattern.restore_common(self, loader, entity_factory)
    self.next_shell = _acis_entities.restore_entity("shell", loader, entity_factory)
    self.subshell = _acis_entities.restore_entity("subshell", loader, entity_factory)
    self.face = _acis_entities.restore_entity("face", loader, entity_factory)
    self.wire = _acis_entities.restore_entity("wire", loader, entity_factory)
    self.lump = _acis_entities.restore_entity("lump", loader, entity_factory)


_acis_entities.Shell.restore_common = _shell_restore_common

ROOT = pathlib.Path(__file__).resolve().parent
OUT = ROOT / "out" / "solid"
REPORT = ROOT / "out" / "solid_report.md"


# ---------------------------------------------------------------- helpers

def load_tri_obj(path):
    """Vertices (float64) and triangles of a gnomon .tri.obj file."""
    v, f = [], []
    for line in path.read_text().splitlines():
        t = line.split()
        if not t:
            continue
        if t[0] == "v":
            v.append([float(x) for x in t[1:4]])
        elif t[0] == "f":
            f.append([int(x.split("/")[0]) - 1 for x in t[1:4]])
    return np.array(v, dtype=np.float64).reshape(-1, 3), np.array(f, dtype=np.int64).reshape(-1, 3)


def tmesh(path):
    v, f = load_tri_obj(path)
    return trimesh.Trimesh(v, f, process=False)


def manifold(path):
    v, f = load_tri_obj(path)
    if len(f) == 0:
        return m3.Manifold()
    return m3.Manifold(m3.Mesh64(vert_properties=np.ascontiguousarray(v), tri_verts=np.ascontiguousarray(f.astype(np.uint64))))


def soup_volume(tris):
    """Signed volume of a triangle soup (k, 3, 3)."""
    t = np.asarray(tris, dtype=np.float64)
    return float(np.einsum("ij,ij->i", t[:, 0], np.cross(t[:, 1], t[:, 2])).sum() / 6.0)


def rel(a, b, scale=None):
    s = max(abs(a), abs(b), 1e-300) if scale is None else scale
    return abs(a - b) / s


def sat_walk(bodies):
    """Topology counts and volume of ACIS bodies, walking every lump, shell,
    face and loop (ezdxf's mesh_from_body reads only first shells and loops)."""
    faces = loops = coedges = 0
    edges, verts = set(), set()
    vol = 0.0
    shells = 0
    for body in bodies:
        m = None if body.transform.is_none else body.transform.matrix
        lump = body.lump
        while not lump.is_none:
            shell = lump.shell
            while not shell.is_none:
                shells += 1
                face = shell.face
                while not face.is_none:
                    faces += 1
                    area = np.zeros(3)
                    pts_all = []
                    loop = face.loop
                    while not loop.is_none:
                        loops += 1
                        pts = []
                        c0 = c = loop.coedge
                        while True:
                            coedges += 1
                            e = c.edge
                            edges.add(id(e))
                            vx = e.end_vertex if c.sense else e.start_vertex
                            verts.add(id(vx))
                            p = vx.point.location
                            if m is not None:
                                p = m.transform(p)
                            pts.append([p.x, p.y, p.z])
                            c = c.next_coedge
                            if c is c0:
                                break
                        pts = np.array(pts)
                        area += 0.5 * np.cross(pts, np.roll(pts, -1, axis=0)).sum(axis=0)
                        pts_all.append(pts)
                        loop = loop.next_loop
                    p0 = np.vstack(pts_all).mean(axis=0)
                    vol += float(p0 @ area) / 3.0
                    face = face.next_face
                shell = shell.next_shell
            lump = lump.next_lump
    return {"faces": faces, "loops": loops, "coedges": coedges, "edges": len(edges), "vertices": len(verts), "shells": shells, "volume": vol}


# ---------------------------------------------------------------- prepare

def prepare():
    inp = OUT / "in"
    inp.mkdir(parents=True, exist_ok=True)
    expected = {}

    def put(name, mesh, shells=1):
        """Write a trimesh mesh in three formats; the expected volume is that of the coordinates as written."""
        for ext in ("bin.stl", "ascii.stl", "obj"):
            path = inp / f"{name}.{ext}"
            if ext == "bin.stl":
                path.write_bytes(trimesh.exchange.stl.export_stl(mesh))
            elif ext == "ascii.stl":
                path.write_text(trimesh.exchange.stl.export_stl_ascii(mesh))
            else:
                path.write_text(trimesh.exchange.obj.export_obj(mesh, include_normals=False, include_texture=False, digits=17))
            back = trimesh.load(path, file_type=ext.split(".")[-1], process=False, force="mesh")
            expected[path.name] = {"volume": soup_volume(back.triangles), "shells": shells, "genus": None}

    def from_manifold(m):
        mesh = m.to_mesh64()
        return trimesh.Trimesh(np.array(mesh.vert_properties)[:, :3], np.array(mesh.tri_verts), process=False)

    put("trimesh_icosphere", trimesh.creation.icosphere(subdivisions=3, radius=1.3))
    put("trimesh_capsule", trimesh.creation.capsule(height=2.0, radius=0.6, count=[24, 12]))
    put("trimesh_annulus", trimesh.creation.annulus(r_min=0.5, r_max=1.2, height=0.7, sections=40))
    put("trimesh_box", trimesh.creation.box(extents=[1.0, 2.0, 3.0]))
    cube = m3.Manifold.cube([2.0, 2.0, 2.0], True)
    put("manifold_cube_minus_sphere", from_manifold(cube - m3.Manifold.sphere(1.25, 48)))
    cyl = m3.Manifold.cylinder(4.0, 0.6, 0.6, 32, True)
    cross = cyl + cyl.rotate([90.0, 0.0, 0.0]) + cyl.rotate([0.0, 90.0, 0.0])
    put("manifold_three_cylinders", from_manifold(cross))
    # A box with a cubic void: two shells, the inner one facing inward.
    outer = trimesh.creation.box(extents=[3.0, 3.0, 3.0])
    inner = trimesh.creation.box(extents=[1.0, 1.0, 1.0])
    inner.invert()
    put("trimesh_box_with_void", trimesh.util.concatenate([outer, inner]), shells=2)
    # Inconsistently wound triangles: every third one flipped.
    flipped = trimesh.creation.icosphere(subdivisions=2, radius=1.0)
    faces = flipped.faces.copy()
    faces[::3] = faces[::3, ::-1]
    bad = trimesh.Trimesh(flipped.vertices, faces, process=False)
    path = inp / "flipped_icosphere.ascii.stl"
    path.write_text(trimesh.exchange.stl.export_stl_ascii(bad))
    expected[path.name] = {"volume": soup_volume(flipped.triangles), "shells": 1, "genus": 0}

    # ezdxf ACIS bodies from meshes (rounded to 6 digits, with a body transform).
    def put_sat(name, mesh):
        mb = MeshBuilder()
        mb.vertices = [tuple(map(float, p)) for p in mesh.vertices]
        mb.faces = [tuple(map(int, f)) for f in mesh.faces]
        body = acis.body_from_mesh(mb)
        text = "\n".join(acis.export_sat([body]))
        path = inp / f"{name}.sat"
        path.write_text(text)
        w = sat_walk(acis.load(text))
        expected[path.name] = {"volume": w["volume"], "shells": w["shells"], "genus": None}

    put_sat("ezdxf_icosphere", trimesh.creation.icosphere(subdivisions=2, radius=1.7))
    put_sat("ezdxf_cube_minus_sphere", from_manifold(cube - m3.Manifold.sphere(1.25, 32)))
    # ezdxf's re-export of gnomon's own SAT files.
    for sat in sorted((OUT / "cases").glob("*.sat")):
        bodies = acis.load(sat.read_text())
        text = "\n".join(acis.export_sat(bodies))
        path = inp / f"reexport_{sat.stem}.sat"
        path.write_text(text)
        w = sat_walk(acis.load(text))
        expected[path.name] = {"volume": w["volume"], "shells": w["shells"], "genus": None}
    (OUT / "in_expected.json").write_text(json.dumps(expected, indent=1))
    print(f"prepared {len(expected)} input files in {inp}")


# ---------------------------------------------------------------- checks

def check_cases(rep):
    cases = json.loads((OUT / "cases.json").read_text())
    rows, worst = [], {}

    def note(key, value):
        worst[key] = max(worst.get(key, 0.0), value)

    all_ok = True
    for c in cases:
        name = c["name"]
        base = OUT / "cases" / name
        tm = tmesh(base.with_suffix(".tri.obj"))
        scale = float(np.linalg.norm(tm.bounds[1] - tm.bounds[0]))
        ok = c["validation"]["valid"] and tm.is_watertight and tm.is_winding_consistent and tm.is_volume
        ev = rel(tm.volume, c["volume"])
        ea = rel(tm.area, c["area"])
        ec = float(np.linalg.norm(tm.center_mass - np.array(c["centroid"]))) / scale
        ic = np.array(c["inertia_c"])
        ei = float(np.abs(tm.moment_inertia - ic).max() / max(np.abs(ic).max(), 1e-300))
        for k, v in (("trimesh volume", ev), ("trimesh area", ea), ("trimesh centroid", ec), ("trimesh inertia", ei)):
            note(k, v)
        ok &= max(ev, ea, ec, ei) < 1e-11
        # Binary STL (float32) through trimesh's own loader and vertex merge.
        b = trimesh.load(base.with_suffix(".bin.stl"), file_type="stl")
        eb = rel(b.volume, c["volume"])
        note("binary STL volume (f32)", eb)
        ok &= b.is_watertight and b.is_winding_consistent and eb < 1e-5
        # Polygon OBJ through trimesh's loader (it triangulates the polygons itself).
        o = trimesh.load(base.with_suffix(".obj"), file_type="obj", process=False, force="mesh")
        eo = rel(soup_volume(o.triangles), c["volume"])
        note("polygon OBJ volume", eo)
        ok &= eo < 1e-11
        ex = c["exact_volume"]
        ee = rel(c["volume"], ex) if ex is not None else None
        if ee is not None:
            note("closed-form polyhedral volume", ee)
            ok &= ee < 1e-12
        sm = c["smooth_volume"]
        gap = rel(c["volume"], sm) if sm is not None else None
        rts = c["roundtrip"]
        rt_ok = all(r is not None and r["valid"] for r in rts.values())
        ert = max(rel(r["volume"], c["volume"]) for k, r in rts.items() if r is not None and k != "stl_binary")
        note("gnomon round trip volume (ASCII STL, OBJ, SAT)", ert)
        ok &= rt_ok and ert < 1e-12
        all_ok &= bool(ok)
        v = c["validation"]
        rows.append(f"| {name} | {'yes' if ok else '**NO**'} | {v['faces']} | {v['edges']} | {v['vertices']} | {v['shells']} | {v['genus']} | {c['volume']:.12g} | {ev:.1e} | {ei:.1e} | {eb:.1e} | {'' if ee is None else f'{ee:.1e}'} | {'' if gap is None else f'{gap:.2e}'} |")
    rep.append("## Exported solids against trimesh and closed forms\n")
    rep.append("Every case is checked for gnomon validity, trimesh watertightness, winding consistency and positive volume; "
               "volume, area, centroid and the inertia tensor about the centroid are compared with trimesh's integrals of the same triangles. "
               "`exact` is the closed-form volume of the polyhedron (not the smooth shape); `smooth gap` is the polyhedron's difference from the smooth shape, a discretisation error, not a defect.\n")
    rep.append("| case | pass | F | E | V | shells | genus | volume | vol err | inertia err | bin STL err | exact err | smooth gap |")
    rep.append("|---|---|---|---|---|---|---|---|---|---|---|---|---|")
    rep.extend(rows)
    rep.append("\nMaximum relative errors: " + ", ".join(f"{k} {v:.1e}" for k, v in worst.items()) + "\n")
    return all_ok, max(v for k, v in worst.items() if "f32" not in k)


def check_pairs(rep):
    pairs = json.loads((OUT / "pairs.json").read_text())
    worst_m = worst_ie = worst_t = 0.0
    fails, nonempty, total = [], 0, 0
    for p in pairs:
        k = p["k"]
        a = manifold(OUT / "pairs" / f"{k}_a.tri.obj")
        b = manifold(OUT / "pairs" / f"{k}_b.tri.obj")
        ref = {"union": (a + b).volume(), "intersect": (a ^ b).volume(), "subtract": (a - b).volume()}
        scale = p["va"] + p["vb"]
        g = {}
        for op in ("union", "intersect", "subtract"):
            total += 1
            r = p[op]
            if "error" in r or not r["valid"]:
                fails.append(f"pair {k} {op}: {r}")
                continue
            g[op] = r["volume"]
            e = abs(r["volume"] - ref[op]) / scale
            worst_m = max(worst_m, e)
            if e > 1e-9:
                fails.append(f"pair {k} {op}: gnomon {r['volume']:.15g} manifold {ref[op]:.15g}")
            if not r["empty"]:
                nonempty += 1
                t = tmesh(OUT / "pairs" / f"{k}_{op}.tri.obj")
                et = rel(t.volume, r["volume"], scale)
                worst_t = max(worst_t, et)
                if not (t.is_watertight and t.is_winding_consistent) or et > 1e-11:
                    fails.append(f"pair {k} {op}: trimesh watertight={t.is_watertight} winding={t.is_winding_consistent}")
        if len(g) == 3:
            ie = max(abs(g["union"] + g["intersect"] - p["va"] - p["vb"]), abs(g["subtract"] - p["va"] + g["intersect"])) / scale
            worst_ie = max(worst_ie, ie)
    rep.append("## Random booleans against manifold3d\n")
    rep.append(f"{len(pairs)} seeded pairs (snapped boxes, cylinders and cones on a quarter grid, so many faces are coplanar or touching; "
               f"spheres; rotated boxes), three operations each: {total} results, {nonempty} non-empty. manifold3d 4.0.0 computes the same operations "
               "on the same double-precision triangles.\n")
    rep.append(f"- max |gnomon − manifold3d| / (vol A + vol B): **{worst_m:.1e}**")
    rep.append(f"- max inclusion–exclusion residual (gnomon): **{worst_ie:.1e}**")
    rep.append(f"- max |trimesh volume − gnomon volume| of result meshes, relative: **{worst_t:.1e}**; every non-empty result watertight and consistently wound in trimesh: **{'yes' if not any('trimesh' in f for f in fails) else 'no'}**")
    rep.append(f"- failures: **{len(fails)}**" + ("" if not fails else "\n" + "\n".join(f"  - {f}" for f in fails[:20])))
    rep.append("")
    return not fails, worst_m


def plane_matrix(origin, n):
    n = np.asarray(n, float) / np.linalg.norm(n)
    a = np.array([1.0, 0.0, 0.0]) if abs(n[0]) < 0.9 else np.array([0.0, 1.0, 0.0])
    u = np.cross(n, a)
    u /= np.linalg.norm(u)
    v = np.cross(n, u)
    r = np.vstack([u, v, n])
    t = -r @ np.asarray(origin, float)
    return [[r[i, 0], r[i, 1], r[i, 2], t[i]] for i in range(3)]


def check_sections(rep):
    secs = json.loads((OUT / "sections.json").read_text())
    worst_a = worst_s = 0.0
    fails, coincident = [], 0
    cache = {}
    for s in secs:
        name = s["name"]
        if name not in cache:
            cache[name] = manifold(OUT / "cases" / f"{name}.tri.obj")
        m = cache[name]
        bb = m.bounding_box()
        diag = math.dist(bb[:3], bb[3:])
        moved = m.transform(plane_matrix(s["origin"], s["normal"]))
        a0 = moved.slice(0.0).area()
        e = abs(s["area"] - a0) / diag**2
        if e > 1e-10:
            # A face lying in the plane: gnomon counts it when the material is below; compare with the slice just below.
            a1 = moved.slice(-1e-9 * diag).area()
            if abs(s["area"] - a1) / diag**2 < 1e-7 and abs(a0 - a1) / diag**2 > 1e-7:
                coincident += 1
                e = abs(s["area"] - a1) / diag**2
        worst_a = max(worst_a, e)
        if e > 1e-7:
            fails.append(f"{name} section at {s['origin']} n={s['normal']}: gnomon {s['area']:.12g} manifold {a0:.12g}")
        n = np.array(s["normal"])
        up, down = m.split_by_plane(list(n), float(n @ np.array(s["origin"])))
        vol = m.volume()
        es = max(abs(s["above"] - up.volume()), abs(s["below"] - down.volume())) / max(vol, 1e-300)
        worst_s = max(worst_s, es)
        if es > 1e-9 or not (s["above_valid"] and s["below_valid"]):
            fails.append(f"{name} slice: gnomon {s['above']:.12g}/{s['below']:.12g} manifold {up.volume():.12g}/{down.volume():.12g}")
    rep.append("## Sections and slices against manifold3d\n")
    rep.append(f"{len(secs)} plane cuts (4 planes through each case, axis-aligned and oblique). Section areas are compared with manifold3d's "
               "`slice` after moving the plane to z = 0; slices with `split_by_plane`.\n")
    rep.append(f"- max |section area difference| / bbox diagonal²: **{worst_a:.1e}** ({coincident} cuts lie on a face; they are compared with manifold3d's slice just below the plane, gnomon's convention)")
    rep.append(f"- max |slice volume difference| / solid volume: **{worst_s:.1e}**; every slice half valid: **{'yes' if all(s['above_valid'] and s['below_valid'] for s in secs) else 'no'}**")
    rep.append(f"- failures: **{len(fails)}**" + ("" if not fails else "\n" + "\n".join(f"  - {f}" for f in fails[:20])))
    rep.append("")
    return not fails, worst_a


def seg_dist(q, segs):
    """Distance from 2D points q (k,2) to the nearest of segments (m,4)."""
    if len(segs) == 0:
        return np.full(len(q), np.inf)
    a = segs[:, :2][None, :, :]
    b = segs[:, 2:][None, :, :]
    d = b - a
    l2 = np.maximum((d * d).sum(-1), 1e-300)
    t = np.clip(((q[:, None, :] - a) * d).sum(-1) / l2, 0.0, 1.0)
    p = a + t[..., None] * d
    return np.sqrt(((q[:, None, :] - p) ** 2).sum(-1)).min(axis=1)


def check_views(rep):
    views = json.loads((OUT / "views.json").read_text())
    rows = []
    tot = agree = overdrawn = 0
    all_ok = True
    for vw in views:
        tm = tmesh(OUT / "cases" / f"{vw['name']}.tri.obj")
        r, u, w = (np.array(vw[k]) for k in ("r", "u", "w"))
        scale = float(np.linalg.norm(tm.bounds[1] - tm.bounds[0]))
        tri = tm.triangles
        fn = tm.face_normals
        front = fn @ w > 1e-9
        # Drawn edges: adjacent triangles meeting at more than 30 degrees, or one facing the viewer and one not.
        adj = tm.face_adjacency
        ang = tm.face_adjacency_angles
        drawn = (ang > math.radians(30.0)) | (front[adj[:, 0]] != front[adj[:, 1]])
        edges = tm.face_adjacency_edges[drawn]
        ts = np.linspace(0.05, 0.95, 10)
        p = (tm.vertices[edges[:, 0]][:, None, :] * (1 - ts)[None, :, None] + tm.vertices[edges[:, 1]][:, None, :] * ts[None, :, None]).reshape(-1, 3)
        # Independent visibility: is any triangle (front- or back-facing) crossed by the ray from p towards the viewer?
        q2 = np.stack([p @ r, p @ u], axis=1)
        depth = p @ w
        t2 = np.stack([tri @ r, tri @ u], axis=2)  # (m, 3, 2)
        tz = tri @ w  # (m, 3)
        hidden = np.zeros(len(p), dtype=bool)
        lo, hi = t2.min(axis=1), t2.max(axis=1)
        for start in range(0, len(p), 512):
            q = q2[start:start + 512]
            cand = (q[:, None, 0] >= lo[None, :, 0] - 1e-12) & (q[:, None, 0] <= hi[None, :, 0] + 1e-12) & (q[:, None, 1] >= lo[None, :, 1] - 1e-12) & (q[:, None, 1] <= hi[None, :, 1] + 1e-12)
            ii, jj = np.nonzero(cand)
            a, b, c = t2[jj, 0], t2[jj, 1], t2[jj, 2]
            x = q[ii]
            den = (b[:, 0] - a[:, 0]) * (c[:, 1] - a[:, 1]) - (b[:, 1] - a[:, 1]) * (c[:, 0] - a[:, 0])
            ok = np.abs(den) > 1e-300
            den = np.where(ok, den, 1.0)
            l1 = ((x[:, 0] - a[:, 0]) * (c[:, 1] - a[:, 1]) - (x[:, 1] - a[:, 1]) * (c[:, 0] - a[:, 0])) / den
            l2 = ((b[:, 0] - a[:, 0]) * (x[:, 1] - a[:, 1]) - (b[:, 1] - a[:, 1]) * (x[:, 0] - a[:, 0])) / den
            l0 = 1 - l1 - l2
            inside = ok & (l0 >= -1e-9) & (l1 >= -1e-9) & (l2 >= -1e-9)
            z = l0 * tz[jj, 0] + l1 * tz[jj, 1] + l2 * tz[jj, 2]
            occ = inside & (z > depth[start + ii] + 1e-9 * scale)
            hidden[start + np.unique(ii[occ])] = True
        vis = np.array(vw["visible"], dtype=float).reshape(-1, 4)
        hid = np.array(vw["hidden"], dtype=float).reshape(-1, 4)
        dv = seg_dist(q2, vis)
        dh = seg_dist(q2, hid)
        tol = 1e-7 * scale
        on_v, on_h = dv < tol, dh < tol
        ok_v = ~hidden & on_v
        ok_h = hidden & (on_h | on_v)
        over = hidden & ~on_h & on_v
        good = ok_v | ok_h
        n_bad = int((~good).sum())
        # Every drawn gnomon segment should lie on a projected edge.
        mids = np.vstack([(vis[:, :2] + vis[:, 2:]) / 2, (hid[:, :2] + hid[:, 2:]) / 2]) if len(vis) + len(hid) else np.zeros((0, 2))
        proj = np.hstack([tm.vertices[edges[:, 0]] @ np.stack([r, u], 1), tm.vertices[edges[:, 1]] @ np.stack([r, u], 1)])
        stray = int((seg_dist(mids, proj) > tol).sum()) if len(mids) else 0
        tot += len(p)
        agree += int(good.sum())
        overdrawn += int(over.sum())
        all_ok &= n_bad == 0 and stray == 0
        rows.append(f"| {vw['name']} | {vw['view']} | {len(vis)} | {len(hid)} | {len(p)} | {n_bad} | {stray} |")
    rep.append("## Hidden-line views against an independent ray test\n")
    rep.append("For each view, the feature edges (dihedral angle over 30°) and silhouette edges are found again from trimesh's face adjacency of the same triangles, "
               "10 points are sampled along each, and each point is classed hidden when any triangle, front- or back-facing, covers its image and lies nearer the viewer. "
               "A visible point must lie on a gnomon visible segment; a hidden point on a gnomon hidden segment, or under a visible one (gnomon drops hidden lines drawn over by visible ones). "
               "`stray` counts gnomon segments whose midpoint lies on no projected edge.\n")
    rep.append("| case | view | visible segs | hidden segs | samples | disagreements | stray |")
    rep.append("|---|---|---|---|---|---|---|")
    rep.extend(rows)
    rep.append(f"\nSamples agreeing: **{agree} / {tot}** ({overdrawn} hidden samples lie under visible lines).\n")
    return all_ok, tot - agree


def check_sat(rep):
    cases = json.loads((OUT / "cases.json").read_text())
    rows = []
    worst_v = worst_m = 0.0
    all_ok = True
    doc = ezdxf.new("R2010")
    msp = doc.modelspace()
    for c in cases:
        text = (OUT / "cases" / f"{c['name']}.sat").read_text()
        bodies = acis.load(text)
        w = sat_walk(bodies)
        v = c["validation"]
        counts_ok = (w["faces"], w["loops"], w["edges"], w["vertices"], w["shells"]) == (v["faces"], v["loops"], v["edges"], v["vertices"], v["shells"]) and w["coedges"] == 2 * v["edges"]
        ev = rel(w["volume"], c["volume"])
        worst_v = max(worst_v, ev)
        simple = w["loops"] == w["faces"] and w["shells"] == 1
        em = None
        if simple:
            mesh = acis.mesh_from_body(bodies[0])[0]
            vs = np.array([list(p) for p in mesh.vertices])
            fans = [[vs[f[0]], vs[f[i]], vs[f[i + 1]]] for f in mesh.faces for i in range(1, len(f) - 1)]
            em = rel(soup_volume(fans), c["volume"])
            worst_m = max(worst_m, em)
        ok = counts_ok and ev < 1e-12 and (em is None or em < 1e-9)
        all_ok &= ok
        msp.add_3dsolid().sat = text.splitlines()
        rows.append(f"| {c['name']} | {'yes' if ok else '**NO**'} | {w['faces']} | {w['loops']} | {w['edges']} | {w['vertices']} | {w['shells']} | {ev:.1e} | {'(holes or voids)' if em is None else f'{em:.1e}'} |")
    dxf_path = OUT / "solids.dxf"
    doc.saveas(dxf_path)
    back = ezdxf.readfile(dxf_path)
    reloaded = [sat_walk(acis.load_dxf(e))["volume"] for e in back.modelspace().query("3DSOLID")]
    edxf = max(rel(a, c["volume"]) for a, c in zip(reloaded, cases))
    rep.append("## ACIS SAT against ezdxf\n")
    rep.append("Each SAT file is parsed by ezdxf's ACIS loader; the walk visits every lump, shell, face, loop and coedge, so faces with holes and void shells count. "
               "Counts must equal gnomon's validation report (and coedges = 2 × edges); the volume is integrated from the parsed loops. "
               "`mesh_from_body` (which reads only first loops and shells) is compared where it applies. "
               "ezdxf 1.4.5 cannot load a lump with two shells (Shell.restore_common asks for a record named `next_shell`, entities.py line 332); "
               "the validator patches that call to expect `shell`, which is what the file holds. "
               f"gnomon's SAT text was then stored unchanged in DXF R2010 `3DSOLID` entities with ezdxf ({dxf_path.name}), the file re-read, the ACIS data parsed again and the volumes recomputed: max error {edxf:.1e}.\n")
    rep.append("| case | pass | faces | loops | edges | vertices | shells | volume err | mesh_from_body err |")
    rep.append("|---|---|---|---|---|---|---|---|---|")
    rep.extend(rows)
    rep.append("")
    return all_ok and edxf < 1e-12, worst_v


def check_imports(rep):
    expected = json.loads((OUT / "in_expected.json").read_text())
    got = {g["file"]: g for g in json.loads((OUT / "imports.json").read_text())}
    rows = []
    all_ok = True
    worst = worst_sat = 0.0
    for name, e in sorted(expected.items()):
        g = got.get(name)
        if g is None or "error" in g:
            all_ok = False
            rows.append(f"| {name} | **NO** | {'missing' if g is None else g['error']} | | | |")
            continue
        v = g["validation"]
        ev = rel(g["volume"], e["volume"])
        if name.endswith(".sat"):
            worst_sat = max(worst_sat, ev)
        else:
            worst = max(worst, ev)
        # ezdxf writes 6 significant digits, so its faces are planar only to ~1e-6 and the
        # volume they define depends on how a non-planar face is filled in.
        lim = 1e-5 if name.endswith(".sat") else 1e-12
        ok = v["valid"] and v["shells"] == e["shells"] and ev < lim
        all_ok &= ok
        rows.append(f"| {name} | {'yes' if ok else '**NO**'} | {v['faces']} | {v['shells']} | {v['genus']} | {ev:.1e} |")
    rep.append("## Foreign files imported by gnomon\n")
    rep.append("Meshes made by trimesh and manifold3d (binary STL, ASCII STL, OBJ), ACIS bodies made by ezdxf (6-digit coordinates and a body transform), "
               "ezdxf's re-export of gnomon's SAT files, an STL with every third triangle flipped, and a box with a cubic void. "
               "The expected volume is that of the coordinates as written in each file (float32 for binary STL). "
               "ezdxf writes 6 significant digits, so its faces are planar only to about 1e-6 and the volume of a SAT file it wrote is defined only to that level: "
               "SAT imports pass at 1e-5, all others at 1e-12.\n")
    rep.append("| file | pass | faces | shells | genus | volume err |")
    rep.append("|---|---|---|---|---|---|")
    rep.extend(rows)
    rep.append(f"\nMax volume error: STL and OBJ **{worst:.1e}**, SAT written by ezdxf **{worst_sat:.1e}**.\n")
    return all_ok, worst


def check():
    rep = ["# gnomon solid module: cross-validation report\n",
           f"Libraries: trimesh {trimesh.__version__}, manifold3d 4.0.0, ezdxf {ezdxf.__version__}, numpy {np.__version__}.\n"]
    results = {}
    for key, fn in (("cases", check_cases), ("booleans", check_pairs), ("sections", check_sections), ("views", check_views), ("sat", check_sat), ("imports", check_imports)):
        ok, metric = fn(rep)
        results[key] = (ok, metric)
    summary = ["## Summary\n", "| check | pass | key number |", "|---|---|---|"]
    for k, (ok, metric) in results.items():
        if isinstance(metric, dict):
            metric = max(metric.values())
        summary.append(f"| {k} | {'yes' if ok else '**NO**'} | {metric:.1e} |" if isinstance(metric, float) else f"| {k} | {'yes' if ok else '**NO**'} | {metric} |")
    rep[2:2] = summary + [""]
    REPORT.write_text("\n".join(rep) + "\n")
    for k, (ok, metric) in results.items():
        print(f"{k:10s} {'PASS' if ok else 'FAIL'} {metric if not isinstance(metric, dict) else max(metric.values())}")
    print(f"report: {REPORT}")
    return all(ok for ok, _ in results.values())


if __name__ == "__main__":
    if len(sys.argv) != 2 or sys.argv[1] not in ("prepare", "check"):
        sys.exit(__doc__)
    if sys.argv[1] == "prepare":
        prepare()
    else:
        sys.exit(0 if check() else 1)
