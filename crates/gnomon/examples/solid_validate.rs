//! Data for the independent cross-validation in `validation/solid_validate.py`.
//!
//! `solid_validate <dir>` writes, under `<dir>`:
//! - `cases/<name>.{stl,bin.stl,obj,sat,tri.obj}` for primitives, sweeps and
//!   booleans, with their gnomon validation and mass properties in `cases.json`;
//! - `pairs/<k>_{a,b,union,intersect,subtract}.tri.obj` for seeded random
//!   boolean pairs, with gnomon's volumes in `pairs.json`;
//! - `sections.json` (section areas, slice volumes) and `views.json`
//!   (hidden-line segments with their view frames);
//! - `imports.json`: every file found in `<dir>/in/` read back by gnomon.
//!
//! `.tri.obj` files are triangle meshes with full-precision coordinates, the
//! input format for the Python side.

use gnomon::geom::polyline::Polyline2;
use gnomon::geom::region::Region;
use gnomon::io::{acis, obj, stl};
use gnomon::math::{Rng, Vec3, Xform3, v2, v3};
use gnomon::solid::{self, Solid, View, extrude, loft, revolve, sweep};
use std::f64::consts::{PI, TAU};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| "validation/out/solid".into());
    let dir = Path::new(&dir);
    for sub in ["cases", "pairs", "in"] {
        fs::create_dir_all(dir.join(sub)).expect("create output directories");
    }
    let cases = cases();
    write_cases(dir, &cases);
    write_pairs(dir, 200);
    write_sections(dir, &cases);
    write_views(dir, &cases);
    write_imports(dir);
    eprintln!("wrote {}", dir.display());
}

fn tri_obj(s: &Solid) -> String {
    let mut o = String::new();
    for p in &s.verts {
        let _ = writeln!(o, "v {:e} {:e} {:e}", p.x, p.y, p.z);
    }
    for t in s.triangles() {
        let _ = writeln!(o, "f {} {} {}", t[0] + 1, t[1] + 1, t[2] + 1);
    }
    o
}

fn vec(v: Vec3) -> String {
    format!("[{:e}, {:e}, {:e}]", v.x, v.y, v.z)
}

fn mat(m: &[[f64; 3]; 3]) -> String {
    format!("[{}, {}, {}]", vec(v3(m[0][0], m[0][1], m[0][2])), vec(v3(m[1][0], m[1][1], m[1][2])), vec(v3(m[2][0], m[2][1], m[2][2])))
}

fn opt(x: Option<f64>) -> String {
    x.map_or("null".into(), |x| format!("{x:e}"))
}

/// Area of a regular n-gon of circumradius r.
fn ngon(n: usize, r: f64) -> f64 {
    0.5 * n as f64 * r * r * (TAU / n as f64).sin()
}

/// Named solids with their exact polyhedral volume (when it has a closed form) and the analytic volume of the smooth shape.
fn cases() -> Vec<(String, Solid, Option<f64>, Option<f64>)> {
    let mut v: Vec<(String, Solid, Option<f64>, Option<f64>)> = Vec::new();
    let mut add = |name: &str, s: Solid, exact: Option<f64>, smooth: Option<f64>| v.push((name.into(), s, exact, smooth));
    add("box", Solid::box_(v3(0.0, 0.0, 0.0), v3(1.0, 2.0, 3.0)).unwrap(), Some(6.0), Some(6.0));
    add("wedge", Solid::wedge(v3(0.0, 0.0, 0.0), v3(2.0, 1.0, 1.5)).unwrap(), Some(1.5), Some(1.5));
    add("cylinder24", Solid::cylinder(v3(0.5, 0.5, 0.0), 1.0, 2.0, 24).unwrap(), Some(ngon(24, 1.0) * 2.0), Some(PI * 2.0));
    add("cylinder256", Solid::cylinder(Vec3::ZERO, 1.0, 2.0, 256).unwrap(), Some(ngon(256, 1.0) * 2.0), Some(PI * 2.0));
    add("cone32", Solid::cone(Vec3::ZERO, 1.0, 0.0, 2.0, 32).unwrap(), Some(ngon(32, 1.0) * 2.0 / 3.0), Some(PI * 2.0 / 3.0));
    let (a0, a1) = (ngon(32, 1.0), ngon(32, 0.5));
    add("frustum32", Solid::cone(Vec3::ZERO, 1.0, 0.5, 2.0, 32).unwrap(), Some(2.0 / 3.0 * (a0 + a1 + (a0 * a1).sqrt())), Some(PI * 2.0 / 3.0 * (1.0 + 0.25 + 0.5)));
    add("pyramid6", Solid::pyramid(Vec3::ZERO, 1.0, 0.0, 1.5, 6).unwrap(), Some(ngon(6, 1.0) * 0.5), None);
    add("sphere32x16", Solid::sphere(Vec3::ZERO, 1.0, 32, 16).unwrap(), None, Some(4.0 / 3.0 * PI));
    add("torus32x16", Solid::torus(Vec3::ZERO, 2.0, 0.5, 32, 16).unwrap(), None, Some(2.0 * PI * PI * 2.0 * 0.25));
    let holed = Region::from_loops(vec![Polyline2::rect(v2(0.0, 0.0), v2(4.0, 3.0)), Polyline2::rect(v2(1.0, 1.0), v2(2.0, 2.0))]);
    add("extrude_hole", extrude(&holed, 2.0, 0.0, 1e-3).unwrap(), Some(22.0), Some(22.0));
    let ring = Region::circle(v2(0.0, 0.0), 2.0).subtract(&Region::circle(v2(0.5, 0.0), 0.75), 1e-9);
    add("extrude_ring", extrude(&ring, 1.0, 0.0, 1e-3).unwrap(), None, Some(PI * (4.0 - 0.5625)));
    add("extrude_taper", extrude(&Region::rect(v2(0.0, 0.0), v2(2.0, 2.0)), 1.0, 10f64.to_radians(), 1e-3).unwrap(), None, None);
    let rect = Region::rect(v2(1.0, 0.0), v2(2.0, 1.0));
    add("revolve_rect", revolve(&rect, v2(0.0, 0.0), v2(0.0, 1.0), TAU, 48, 1e-3).unwrap(), Some(48.0 * (TAU / 48.0).sin() * 1.5), Some(TAU * 1.5));
    add("revolve_axis", revolve(&Region::rect(v2(0.0, 0.0), v2(1.0, 2.0)), v2(0.0, 0.0), v2(0.0, 1.0), TAU, 40, 1e-3).unwrap(), Some(ngon(40, 1.0) * 2.0), Some(PI * 2.0));
    add("revolve_partial", revolve(&rect, v2(0.0, 0.0), v2(0.0, 1.0), 0.75 * TAU, 36, 1e-3).unwrap(), Some(36.0 * (0.75 * TAU / 36.0).sin() * 1.5), Some(0.75 * TAU * 1.5));
    let path = [v3(0.0, 0.0, 0.0), v3(0.0, 0.0, 3.0), v3(2.0, 0.0, 5.0), v3(4.0, 1.0, 5.0)];
    let len: f64 = path.windows(2).map(|w| w[0].dist(w[1])).sum();
    add("sweep_bent", sweep(&Region::rect(v2(-0.3, -0.2), v2(0.3, 0.2)), &path, 1e-3).unwrap(), Some(0.24 * len), None);
    let sq = solid::sweep::section_points(&solid::sweep::regular_polygon(v2(0.0, 0.0), 1.5, 4, PI / 4.0), &Xform3::translate(Vec3::ZERO));
    let hexagon = solid::sweep::section_points(&solid::sweep::regular_polygon(v2(0.0, 0.0), 0.8, 6, 0.0), &Xform3::translate(v3(0.0, 0.0, 2.0)));
    let tri = solid::sweep::section_points(&solid::sweep::regular_polygon(v2(0.3, 0.0), 0.6, 3, 0.0), &Xform3::translate(v3(0.0, 0.0, 3.5)));
    add("loft3", loft(&[sq, hexagon, tri]).unwrap(), None, None);
    let block = Solid::box_(v3(-2.0, -2.0, 0.0), v3(2.0, 2.0, 1.0)).unwrap();
    let hole = Solid::cylinder(v3(0.0, 0.0, -1.0), 0.5, 3.0, 48).unwrap();
    add("box_minus_cylinder", block.subtract(&hole).unwrap(), Some(16.0 - ngon(48, 0.5)), None);
    // A bracket: plate and upright, a bore through the upright, a slot through the plate, a gusset.
    let plate = Solid::box_(v3(0.0, 0.0, 0.0), v3(6.0, 4.0, 1.0)).unwrap();
    let upright = Solid::box_(v3(0.0, 0.0, 0.0), v3(1.0, 4.0, 5.0)).unwrap();
    let bore = Solid::cylinder(Vec3::ZERO, 0.75, 4.0, 32).unwrap().transform(&Xform3::rotate(Vec3::Y, PI / 2.0)).transform(&Xform3::translate(v3(-1.0, 2.0, 3.5)));
    let slot = Solid::cylinder(v3(4.0, 2.0, -1.0), 0.6, 3.0, 24).unwrap();
    let gusset = Solid::wedge(v3(1.0, 1.75, 1.0), v3(3.0, 2.25, 3.0)).unwrap();
    let bracket = plate.union(&upright).unwrap().subtract(&bore).unwrap().subtract(&slot).unwrap().union(&gusset).unwrap();
    add("bracket", bracket, None, None);
    let shell = Solid::sphere(Vec3::ZERO, 2.0, 32, 16).unwrap().subtract(&Solid::sphere(Vec3::ZERO, 1.5, 24, 12).unwrap()).unwrap();
    add("hollow_sphere", shell, None, Some(4.0 / 3.0 * PI * (8.0 - 3.375)));
    let a = Solid::cylinder(v3(0.0, 0.0, -2.0), 1.0, 4.0, 40).unwrap();
    let b = a.transform(&Xform3::rotate(Vec3::X, PI / 2.0));
    let c = a.transform(&Xform3::rotate(Vec3::Y, PI / 2.0));
    add("steinmetz3", a.intersect(&b).unwrap().intersect(&c).unwrap(), None, Some(8.0 * (2.0 - 2f64.sqrt())));
    v
}

fn validation_json(s: &Solid) -> String {
    let r = s.validate();
    format!(
        "{{\"valid\": {}, \"closed\": {}, \"manifold\": {}, \"oriented\": {}, \"vertices\": {}, \"edges\": {}, \"faces\": {}, \"loops\": {}, \"shells\": {}, \"genus\": {}, \"euler\": {}}}",
        r.is_valid(),
        r.closed,
        r.manifold,
        r.oriented,
        r.vertices,
        r.edges,
        r.faces,
        r.loops,
        r.shells,
        r.genus,
        r.euler
    )
}

fn write_cases(dir: &Path, cases: &[(String, Solid, Option<f64>, Option<f64>)]) {
    let mut j = String::from("[\n");
    for (k, (name, s, exact, smooth)) in cases.iter().enumerate() {
        let base = dir.join("cases").join(name);
        fs::write(base.with_extension("stl"), stl::write_ascii(s, name)).unwrap();
        fs::write(base.with_extension("bin.stl"), stl::write_binary(s)).unwrap();
        fs::write(base.with_extension("obj"), obj::write(s)).unwrap();
        fs::write(base.with_extension("tri.obj"), tri_obj(s)).unwrap();
        let sat = acis::write(s);
        fs::write(base.with_extension("sat"), &sat).unwrap();
        // gnomon's own round trips through each format.
        let rt = |t: solid::Result<Solid>| t.map(|b| (b.validate().is_valid(), b.volume())).map_or("null".into(), |(ok, v)| format!("{{\"valid\": {ok}, \"volume\": {v:e}}}"));
        let m = s.mass_props();
        let _ = write!(
            j,
            "  {{\"name\": \"{name}\", \"validation\": {}, \"volume\": {:e}, \"area\": {:e}, \"centroid\": {}, \"inertia_c\": {}, \"principal_moments\": {}, \"bbox\": [{}, {}], \"exact_volume\": {}, \"smooth_volume\": {}, \"roundtrip\": {{\"stl_ascii\": {}, \"stl_binary\": {}, \"obj\": {}, \"sat\": {}}}}}{}\n",
            validation_json(s),
            m.volume,
            m.area,
            vec(m.centroid),
            mat(&m.inertia_c),
            vec(v3(m.principal_moments[0], m.principal_moments[1], m.principal_moments[2])),
            vec(m.bbox.min),
            vec(m.bbox.max),
            opt(*exact),
            opt(*smooth),
            rt(stl::read(stl::write_ascii(s, name).as_bytes())),
            rt(stl::read(&stl::write_binary(s))),
            rt(obj::read(&obj::write(s))),
            rt(acis::read(&sat)),
            if k + 1 < cases.len() { "," } else { "" }
        );
    }
    j.push(']');
    fs::write(dir.join("cases.json"), j).unwrap();
}

/// A seeded random solid: snapped boxes, cylinders and cones on grid points (many coplanar and touching cases), spheres, rotated boxes.
fn random_solid(rng: &mut Rng) -> (Solid, String) {
    let snap = |rng: &mut Rng, lo: f64, hi: f64| (rng.range(lo, hi) * 4.0).round() / 4.0;
    match rng.below(6) {
        0 | 1 => {
            let p = v3(snap(rng, 0.0, 3.0), snap(rng, 0.0, 3.0), snap(rng, 0.0, 3.0));
            let q = p + v3(snap(rng, 0.25, 2.5), snap(rng, 0.25, 2.5), snap(rng, 0.25, 2.5));
            (Solid::box_(p, q).unwrap(), format!("box {p:?} {q:?}"))
        }
        2 => {
            let n = [4, 6, 8, 12, 16, 24][rng.below(6)];
            let c = v3(snap(rng, 0.5, 3.0), snap(rng, 0.5, 3.0), snap(rng, 0.0, 2.0));
            let (r, h) = (snap(rng, 0.25, 1.5), snap(rng, 0.5, 3.0));
            let s = Solid::cylinder(Vec3::ZERO, r, h, n).unwrap();
            let s = match rng.below(3) {
                0 => s,
                1 => s.transform(&Xform3::rotate(Vec3::X, PI / 2.0)),
                _ => s.transform(&Xform3::rotate(Vec3::Y, PI / 2.0)),
            };
            (s.transform(&Xform3::translate(c)), format!("cylinder n={n} r={r} h={h} at {c:?}"))
        }
        3 => {
            let c = v3(rng.range(0.5, 3.0), rng.range(0.5, 3.0), rng.range(0.5, 3.0));
            let r = rng.range(0.4, 1.6);
            let (nl, nb) = (6 + rng.below(20), 3 + rng.below(10));
            (Solid::sphere(c, r, nl, nb).unwrap(), format!("sphere r={r} {nl}x{nb} at {c:?}"))
        }
        4 => {
            let c = v3(snap(rng, 0.5, 3.0), snap(rng, 0.5, 3.0), snap(rng, 0.0, 2.0));
            let (r0, r1, h) = (snap(rng, 0.5, 1.5), snap(rng, 0.0, 0.5), snap(rng, 0.5, 3.0));
            let n = 3 + rng.below(20);
            (Solid::cone(c, r0, r1, h, n).unwrap(), format!("cone n={n} at {c:?}"))
        }
        _ => {
            let c = v3(rng.range(0.5, 3.0), rng.range(0.5, 3.0), rng.range(0.5, 3.0));
            let size = v3(rng.range(0.3, 2.5), rng.range(0.3, 2.5), rng.range(0.3, 2.5));
            let axis = v3(rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(-1.0, 1.0));
            let s = Solid::box_centered(Vec3::ZERO, size).unwrap().transform(&Xform3::rotate(axis, rng.range(0.0, TAU))).transform(&Xform3::translate(c));
            (s, format!("rotated box at {c:?}"))
        }
    }
}

fn write_pairs(dir: &Path, n: usize) {
    let mut rng = Rng::new(20_261_210);
    let mut j = String::from("[\n");
    for k in 0..n {
        let (a, da) = random_solid(&mut rng);
        let (b, db) = random_solid(&mut rng);
        let p = dir.join("pairs");
        fs::write(p.join(format!("{k}_a.tri.obj")), tri_obj(&a)).unwrap();
        fs::write(p.join(format!("{k}_b.tri.obj")), tri_obj(&b)).unwrap();
        let mut ops = Vec::new();
        for (op, r) in [("union", a.union(&b)), ("intersect", a.intersect(&b)), ("subtract", a.subtract(&b))] {
            match r {
                Ok(s) => {
                    fs::write(p.join(format!("{k}_{op}.tri.obj")), tri_obj(&s)).unwrap();
                    ops.push(format!(
                        "\"{op}\": {{\"volume\": {:e}, \"valid\": {}, \"empty\": {}, \"faces\": {}, \"shells\": {}}}",
                        s.volume(),
                        s.is_empty() || s.validate().is_valid(),
                        s.is_empty(),
                        s.faces.len(),
                        s.validate().shells
                    ));
                }
                Err(e) => ops.push(format!("\"{op}\": {{\"error\": \"{e}\"}}")),
            }
        }
        let _ = write!(j, "  {{\"k\": {k}, \"a\": \"{da}\", \"b\": \"{db}\", \"va\": {:e}, \"vb\": {:e}, {}}}{}\n", a.volume(), b.volume(), ops.join(", "), if k + 1 < n { "," } else { "" });
    }
    j.push(']');
    fs::write(dir.join("pairs.json"), j).unwrap();
}

fn write_sections(dir: &Path, cases: &[(String, Solid, Option<f64>, Option<f64>)]) {
    let planes = [(v3(0.0, 0.0, 0.3), v3(0.0, 0.0, 1.0)), (v3(0.1, 0.2, 0.5), v3(1.0, 0.5, 0.25)), (v3(0.5, 1.0, 0.25), v3(-0.3, 1.0, 0.7)), (v3(0.0, 0.0, 0.0), v3(1.0, 0.0, 0.0))];
    let mut items = Vec::new();
    for (name, s, _, _) in cases {
        let c = s.bbox().center();
        for (o, n) in planes {
            let origin = c + o;
            let loops = s.section(origin, n);
            let area: f64 = loops.iter().map(|l| gnomon::math::polygon_area(l)).sum();
            let (up, down) = s.slice(origin, n).unwrap();
            items.push(format!(
                "  {{\"name\": \"{name}\", \"origin\": {}, \"normal\": {}, \"area\": {:e}, \"loops\": {}, \"above\": {:e}, \"below\": {:e}, \"above_valid\": {}, \"below_valid\": {}}}",
                vec(origin),
                vec(n.norm()),
                area,
                loops.len(),
                up.volume(),
                down.volume(),
                up.is_empty() || up.validate().is_valid(),
                down.is_empty() || down.validate().is_valid()
            ));
        }
    }
    fs::write(dir.join("sections.json"), format!("[\n{}\n]", items.join(",\n"))).unwrap();
}

fn write_views(dir: &Path, cases: &[(String, Solid, Option<f64>, Option<f64>)]) {
    let pick = ["box", "cylinder24", "sphere32x16", "torus32x16", "extrude_hole", "revolve_partial", "box_minus_cylinder", "bracket", "steinmetz3", "loft3"];
    let views = [("top", View::Top), ("front", View::Front), ("right", View::Right), ("iso_se", View::IsoSE), ("iso_nw", View::IsoNW)];
    let mut items = Vec::new();
    for (name, s, _, _) in cases.iter().filter(|c| pick.contains(&c.0.as_str())) {
        for (vn, v) in views {
            let (d, up) = v.direction();
            let (r, u, w) = solid::hlr::view_frame(d, up);
            let h = s.view(v);
            let segs = |ss: &[[gnomon::math::Vec2; 2]]| ss.iter().map(|g| format!("[{:e}, {:e}, {:e}, {:e}]", g[0].x, g[0].y, g[1].x, g[1].y)).collect::<Vec<_>>().join(", ");
            items.push(format!(
                "  {{\"name\": \"{name}\", \"view\": \"{vn}\", \"r\": {}, \"u\": {}, \"w\": {}, \"visible\": [{}], \"hidden\": [{}]}}",
                vec(r),
                vec(u),
                vec(w),
                segs(&h.visible),
                segs(&h.hidden)
            ));
        }
    }
    fs::write(dir.join("views.json"), format!("[\n{}\n]", items.join(",\n"))).unwrap();
}

fn write_imports(dir: &Path) {
    let mut items = Vec::new();
    let mut files: Vec<_> = fs::read_dir(dir.join("in")).map(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).collect()).unwrap_or_default();
    files.sort();
    for f in files {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = fs::read(&f).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let r = if name.ends_with(".stl") {
            stl::read(&bytes)
        } else if name.ends_with(".obj") {
            obj::read(&text)
        } else if name.ends_with(".sat") {
            acis::read(&text)
        } else {
            continue;
        };
        items.push(match r {
            Ok(s) => {
                format!("  {{\"file\": \"{name}\", \"validation\": {}, \"volume\": {:e}, \"area\": {:e}, \"centroid\": {}}}", validation_json(&s), s.volume(), s.area(), vec(s.mass_props().centroid))
            }
            Err(e) => format!("  {{\"file\": \"{name}\", \"error\": \"{}\"}}", e.to_string().replace('"', "'")),
        });
    }
    fs::write(dir.join("imports.json"), format!("[\n{}\n]", items.join(",\n"))).unwrap();
}
