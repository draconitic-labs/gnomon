use super::*;
use std::f64::consts::PI;

fn run(script: &str) -> Session {
    let mut s = Session::default();
    s.run_script(script).unwrap_or_else(|e| panic!("{e}"));
    s
}

fn kinds(s: &Session) -> Vec<&EntityKind> {
    s.ents().iter().map(|e| &e.kind).collect()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9 * (1.0 + a.abs().max(b.abs()))
}

fn area_of(k: &EntityKind) -> f64 {
    match k {
        EntityKind::Polyline { pl, .. } => pl.area().abs(),
        EntityKind::Hatch(h) => h.region().area(),
        EntityKind::Region(r) => r.area(),
        k => k.curve().map(|c| c.area().abs()).unwrap_or(0.0),
    }
}

#[test]
fn script_tokens() {
    let mut i = Input::new("; comment line\nLINE 0,0  \"a b\"\n\nTEXT rest of line\n");
    assert_eq!(i.token().as_deref(), Some("LINE"));
    assert_eq!(i.token().as_deref(), Some("0,0"));
    assert_eq!(i.token().as_deref(), Some(""), "a doubled space is Enter");
    assert_eq!(i.token().as_deref(), Some("a b"), "quoted input keeps spaces");
    assert_eq!(i.token().as_deref(), Some(""), "a blank line is Enter");
    assert_eq!(i.token().as_deref(), Some("TEXT"));
    assert_eq!(i.rest_of_line().as_deref(), Some("rest of line"));
    assert_eq!(i.token(), None);
}

#[test]
fn keywords_use_capital_abbreviations() {
    assert_eq!(keyword("ce", &["CEnter", "CLose"]), Some("CEnter"));
    assert_eq!(keyword("CL", &["CEnter", "CLose"]), Some("CLose"));
    assert_eq!(keyword("close", &["CEnter", "CLose"]), Some("CLose"));
    assert_eq!(keyword("C", &["CEnter", "CLose"]), None);
    assert_eq!(keyword("_U", &["Close", "Undo"]), Some("Undo"));
}

#[test]
fn coordinate_input() {
    let s = Session::default();
    let base = v2(10.0, 5.0);
    assert_eq!(s.parse_point("3,4", base), Some(v2(3.0, 4.0)));
    assert_eq!(s.parse_point("@3,4", base), Some(v2(13.0, 9.0)));
    assert_eq!(s.parse_point("#3,4", base), Some(v2(3.0, 4.0)));
    let p = s.parse_point("@10<90", base).unwrap();
    assert!(p.approx_eq(v2(10.0, 15.0), 1e-12));
    let p = s.parse_point("2<30", base).unwrap();
    assert!(p.approx_eq(v2(3f64.sqrt(), 1.0), 1e-12));
    // Architectural lengths: 3'6" = 42 inches.
    assert_eq!(s.parse_point("@3'6\",0", Vec2::ZERO), Some(v2(42.0, 0.0)));
    assert_eq!(s.parse_point("@", base), Some(base));
}

#[test]
fn line_close_and_undo() {
    let s = run("LINE 0,0 10,0 99,99 U 10,10 C\n");
    assert_eq!(s.ents().len(), 3);
    let ends: Vec<(Vec2, Vec2)> = kinds(&s)
        .iter()
        .map(|k| match k {
            EntityKind::Line { a, b } => (a.xy(), b.xy()),
            _ => panic!(),
        })
        .collect();
    assert_eq!(ends, vec![(v2(0.0, 0.0), v2(10.0, 0.0)), (v2(10.0, 0.0), v2(10.0, 10.0)), (v2(10.0, 10.0), v2(0.0, 0.0))]);
}

#[test]
fn pline_with_tangent_arc() {
    // A 10×10 square whose right side bulges out in a semicircle.
    let s = run("PLINE 0,0 10,0 A 10,10 L 0,10 C\n");
    let a = area_of(kinds(&s)[0]);
    assert!(close(a, 100.0 + PI * 25.0 / 2.0), "{a}");
    let EntityKind::Polyline { pl, .. } = kinds(&s)[0] else { panic!() };
    assert!(pl.closed);
    assert!(close(pl.verts[1].bulge, 1.0));
}

#[test]
fn circle_constructions() {
    let s = run("CIRCLE 5,5 2\nCIRCLE 0,0 D 6\nCIRCLE 2P 0,0 4,0\nCIRCLE 3P 1,0 0,1 -1,0\n");
    let got: Vec<(Vec2, f64)> = kinds(&s)
        .iter()
        .map(|k| match k {
            EntityKind::Circle { c, r } => (c.xy(), *r),
            _ => panic!(),
        })
        .collect();
    assert_eq!(got[0], (v2(5.0, 5.0), 2.0));
    assert_eq!(got[1], (v2(0.0, 0.0), 3.0));
    assert_eq!(got[2], (v2(2.0, 0.0), 2.0));
    assert!(got[3].0.approx_eq(Vec2::ZERO, 1e-12) && close(got[3].1, 1.0));
}

#[test]
fn circle_tangent_tangent_radius() {
    // Two perpendicular lines; picks near the corner region x>0, y>0.
    let s = run("LINE 0,0 20,0\n\nLINE 0,0 0,20\n\nCIRCLE TTR 5,0 0,5 3\n");
    let EntityKind::Circle { c, r } = kinds(&s)[2] else { panic!() };
    assert!(c.xy().approx_eq(v2(3.0, 3.0), 1e-9), "{c:?}");
    assert_eq!(*r, 3.0);
}

#[test]
fn arc_constructions() {
    let s = run("ARC 1,0 0,1 -1,0\nARC 2,0 C 0,0 0,2\nARC 0,0 E 2,0 R 1\nARC C 0,0 3,0 A 90\n");
    let k = kinds(&s);
    for (i, want) in [(0, (Vec2::ZERO, 1.0, 0.0, PI)), (1, (Vec2::ZERO, 2.0, 0.0, PI / 2.0)), (3, (Vec2::ZERO, 3.0, 0.0, PI / 2.0))] {
        let EntityKind::Arc { c, r, start, end } = k[i] else { panic!() };
        assert!(c.xy().approx_eq(want.0, 1e-9) && close(*r, want.1) && close(*start, want.2) && close(*end, want.3), "arc {i}: {:?}", k[i]);
    }
    // Start, end, radius: a counter-clockwise semicircle from (0,0) to (2,0) passes below.
    let EntityKind::Arc { c, r, .. } = k[2] else { panic!() };
    assert!(c.xy().approx_eq(v2(1.0, 0.0), 1e-9) && close(*r, 1.0));
    let mid = k[2].curve().unwrap().at(0.5);
    assert!(mid.approx_eq(v2(1.0, -1.0), 1e-9), "{mid:?}");
}

#[test]
fn rectangle_and_polygon_areas() {
    let s = run("RECTANG F 2 0,0 10,5\nPOLYGON 6 0,0 I 2\nPOLYGON 4 0,0 C 1\nPOLYGON 3 E 0,0 4,0\n");
    let k = kinds(&s);
    assert!(close(area_of(k[0]), 50.0 - (4.0 - PI) * 4.0));
    assert!(close(area_of(k[1]), 1.5 * 3f64.sqrt() * 4.0));
    assert!(close(area_of(k[2]), 4.0));
    assert!(close(area_of(k[3]), 3f64.sqrt() / 4.0 * 16.0));
    // The typed-radius polygon has a horizontal bottom edge.
    let EntityKind::Polyline { pl, .. } = k[2] else { panic!() };
    assert!(close(pl.verts[0].p.y, pl.verts[3].p.y));
}

#[test]
fn ellipse_by_axis_and_center() {
    let s = run("ELLIPSE 0,0 10,0 2\nELLIPSE C 0,0 0,5 1\n");
    let k = kinds(&s);
    let EntityKind::Ellipse(e) = k[0] else { panic!() };
    assert!(e.c.approx_eq(v2(5.0, 0.0), 1e-12) && close(e.ratio, 0.4) && close(e.major.len(), 5.0));
    let EntityKind::Ellipse(e) = k[1] else { panic!() };
    assert!(close(e.ratio, 0.2) && e.major.approx_eq(v2(0.0, 5.0), 1e-12));
}

#[test]
fn trim_and_extend() {
    let s = run("LINE 0,0 10,0\n\nLINE 5,-5 5,5\n\nTRIM  8,0\n\n");
    let EntityKind::Line { a, b } = kinds(&s)[0] else { panic!() };
    assert_eq!((a.xy(), b.xy()), (v2(0.0, 0.0), v2(5.0, 0.0)));
    let s = run("LINE 0,0 3,0\n\nLINE 5,-5 5,5\n\nEXTEND  2.9,0\n\n");
    let EntityKind::Line { b, .. } = kinds(&s)[0] else { panic!() };
    assert!(b.xy().approx_eq(v2(5.0, 0.0), 1e-9));
}

#[test]
fn fillet_two_lines() {
    let s = run("LINE 0,0 10,0\n\nLINE 0,0 0,10\n\nFILLET R 2 5,0 0,5\n");
    let k = kinds(&s);
    assert_eq!(k.len(), 3);
    let EntityKind::Arc { c, r, .. } = k[2] else { panic!("{:?}", k[2]) };
    assert!(c.xy().approx_eq(v2(2.0, 2.0), 1e-9) && close(*r, 2.0));
    let EntityKind::Line { a, b } = k[0] else { panic!() };
    assert!(a.xy().approx_eq(v2(2.0, 0.0), 1e-9) || b.xy().approx_eq(v2(2.0, 0.0), 1e-9));
}

#[test]
fn offset_circle_by_side() {
    let s = run("CIRCLE 0,0 5\nOFFSET 1 5,0 0,0 5,0 9,0\n\n");
    let radii: Vec<f64> = kinds(&s)
        .iter()
        .map(|k| match k {
            EntityKind::Circle { r, .. } => *r,
            _ => panic!(),
        })
        .collect();
    assert_eq!(radii, vec![5.0, 4.0, 6.0]);
}

#[test]
fn transforms_and_mirrtext() {
    let s = run("LINE 0,0 1,0\n\nCOPY L  0,0 0,1 0,2\n\nMOVE L  0,0 5,0\nROTATE ALL  0,0 90\nSCALE ALL  0,0 2\n");
    let mut ends: Vec<(Vec2, Vec2)> = kinds(&s)
        .iter()
        .map(|k| match k {
            EntityKind::Line { a, b } => (a.xy(), b.xy()),
            _ => panic!(),
        })
        .collect();
    ends.sort_by(|p, q| p.0.y.partial_cmp(&q.0.y).unwrap().then(p.0.x.partial_cmp(&q.0.x).unwrap()));
    assert!(ends[2].0.approx_eq(v2(-4.0, 10.0), 1e-9), "{ends:?}");
    // MIRRTEXT 0: mirrored text still reads forwards.
    let s = run("TEXT 2,0 1 0\nABC\nMIRROR ALL  0,0 0,1 N\n");
    let EntityKind::Text(t) = kinds(&s)[1] else { panic!() };
    assert!(!t.backward && close(norm_angle(t.rotation), 0.0) && t.at.x < 0.0, "{t:?}");
}

#[test]
fn arrays() {
    let s = run("CIRCLE 0,0 1\n-ARRAY L  R 2 3 10 5\n");
    assert_eq!(s.ents().len(), 6);
    let s = run("POINT 10,0\nARRAY L  P 0,0 4  Y\n");
    let pts: Vec<Vec2> = kinds(&s)
        .iter()
        .map(|k| match k {
            EntityKind::Point { p, .. } => p.xy(),
            _ => panic!(),
        })
        .collect();
    assert_eq!(pts.len(), 4);
    assert!(pts.iter().any(|p| p.approx_eq(v2(0.0, 10.0), 1e-9)) && pts.iter().any(|p| p.approx_eq(v2(-10.0, 0.0), 1e-9)));
}

#[test]
fn hatch_by_internal_point() {
    let s = run("RECTANG 0,0 10,4\nCIRCLE 5,2 1\nHATCH P ANSI31 1 0 5,0.5\n\n");
    let k = kinds(&s);
    let EntityKind::Hatch(h) = k[2] else { panic!() };
    assert_eq!(h.pattern, "ANSI31");
    assert!(close(h.region().area(), 40.0 - PI), "{}", h.region().area());
}

#[test]
fn dimensions_and_baseline() {
    let s = run("DIMLINEAR 0,0 30,10 15,-8\nDIMBASELINE 50,0\n\nDIMALIGNED 0,0 30,40 0,10\n");
    let ds = DimStyle::standard();
    let m: Vec<f64> = kinds(&s)
        .iter()
        .filter_map(|k| match k {
            EntityKind::Dimension(d) => Some(dim::measure(d, &ds)),
            _ => None,
        })
        .collect();
    assert_eq!(m.len(), 3);
    assert!(close(m[0], 30.0) && close(m[1], 50.0) && close(m[2], 50.0), "{m:?}");
    let k = kinds(&s);
    let (EntityKind::Dimension(a), EntityKind::Dimension(b)) = (k[0], k[1]) else { panic!() };
    assert!(close(b.def.y, a.def.y - 3.75), "baseline steps away by DIMDLI");
}

#[test]
fn undo_redo() {
    let mut s = run("LINE 0,0 1,0\n\nCIRCLE 0,0 1\n");
    assert_eq!(s.ents().len(), 2);
    s.execute("U").unwrap();
    assert_eq!(s.ents().len(), 1);
    s.execute("REDO").unwrap();
    assert_eq!(s.ents().len(), 2);
    // A failing command changes nothing and leaves no undo step.
    assert!(s.execute("CIRCLE 0,0 -1").is_err());
    assert_eq!(s.ents().len(), 2);
    s.execute("UNDO 2").unwrap();
    assert_eq!(s.ents().len(), 0);
}

#[test]
fn layers_and_selection() {
    let mut s = run("-LAYER M Walls C red  \nLINE 0,0 10,0\n\n-LAYER S 0 \nCIRCLE 20,0 1\n");
    assert_eq!(s.ents()[0].props.layer, "Walls");
    assert_eq!(s.dwg.layer("Walls").unwrap().color, Color::RED);
    // Window selects only what lies inside; crossing also what it touches.
    let mut i = Input::new("W -1,-1 11,1\n\n");
    assert_eq!(s.select(&mut i).unwrap().len(), 1);
    let mut i = Input::new("C 5,-1 25,1\n\n");
    assert_eq!(s.select(&mut i).unwrap().len(), 2);
    s.execute("-LAYER F Walls ").unwrap();
    let mut i = Input::new("ALL\n\n");
    assert_eq!(s.select(&mut i).unwrap().len(), 1, "frozen layers are not selectable");
}

#[test]
fn object_snaps() {
    let s = run("LINE 0,0 10,0\n\nCIRCLE 20,0 5\nLINE 5,-5 5,5\n\n");
    assert_eq!(s.snap(Snap::End, v2(9.9, 0.05), None), Some(v2(10.0, 0.0)));
    assert_eq!(s.snap(Snap::Mid, v2(4.0, 0.1), None), Some(v2(5.0, 0.0)));
    assert_eq!(s.snap(Snap::Cen, v2(25.0, 0.1), None), Some(v2(20.0, 0.0)));
    assert!(s.snap(Snap::Int, v2(5.1, 0.1), None).unwrap().approx_eq(v2(5.0, 0.0), 1e-9));
    assert!(s.snap(Snap::Qua, v2(20.1, 4.9), None).unwrap().approx_eq(v2(20.0, 5.0), 1e-9));
    let t = s.snap(Snap::Tan, v2(17.0, 4.0), Some(v2(10.0, 0.0))).unwrap();
    assert!(close((t - v2(20.0, 0.0)).dot(t - v2(10.0, 0.0)), 0.0), "the tangent is perpendicular to the radius");
    // Snaps inside commands.
    let s = run("LINE 0,0 10,0\n\nLINE END 9.9,0.1 @0,5\n\n");
    let EntityKind::Line { a, .. } = kinds(&s)[1] else { panic!() };
    assert_eq!(a.xy(), v2(10.0, 0.0));
}

#[test]
fn stretch_moves_vertices_in_window() {
    let s = run("RECTANG 0,0 10,5\nSTRETCH C 8,-1 12,6  0,0 5,0\n");
    let EntityKind::Polyline { pl, .. } = kinds(&s)[0] else { panic!() };
    assert!(close(pl.area().abs(), 75.0));
}

#[test]
fn blocks_with_attributes() {
    let s = run("CIRCLE 0,0 1\nATTDEF  TAG\nTag value?\nX\n0,-2 0.5 0\nBLOCK MARK 0,0 ALL \nINSERT MARK 10,10 2  0\nA-17\n");
    let k = kinds(&s);
    assert_eq!(k.len(), 1);
    let EntityKind::Insert(i) = k[0] else { panic!() };
    assert_eq!(i.attribs.len(), 1);
    assert_eq!(i.attribs[0].text.value, "A-17");
    assert!(i.attribs[0].text.at.approx_eq(v2(10.0, 6.0), 1e-9), "attribute placed through the insert transform");
    assert!(close(s.dwg.entity_bbox(&s.ents()[0]).min.x, 8.0));
}

#[test]
fn errors_name_the_line() {
    let mut s = Session::default();
    let e = s.run_script("LINE 0,0 1,0\n\nFROBNICATE\n").unwrap_err();
    assert!(e.starts_with("line 3"), "{e}");
}

#[test]
fn scripted_drawing_round_trips_through_dxf() {
    let s = run("LINE 0,0 100,0\n\nCIRCLE 50,50 20\nDIMLINEAR 0,0 100,0 50,-10\nHATCH 50,50\n\n");
    let text = crate::io::dxf::write(&s.dwg, crate::io::dxf::Version::R2000);
    let back = crate::io::dxf::read(text.as_bytes()).unwrap();
    assert_eq!(back.entities.len(), 4);
    let e1 = s.dwg.extents();
    let e2 = back.extents();
    assert!(e1.min.approx_eq(e2.min, 1e-9) && e1.max.approx_eq(e2.max, 1e-9));
}

#[test]
fn inquiry_reports() {
    let mut s = Session::default();
    s.run_script("DIST 0,0 3,4\nAREA 0,0 4,0 4,3 \n").unwrap();
    assert!(s.log[0].starts_with("Distance = 5.0000"), "{}", s.log[0]);
    assert!(s.log[1].starts_with("Area = 6.0000, Perimeter = 12.0000"), "{}", s.log[1]);
}

fn solids(s: &Session) -> Vec<&crate::solid::Solid> {
    s.ents()
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::Solid3d(b) => Some(&**b),
            _ => None,
        })
        .collect()
}

/// Area of the regular n-gon inscribed in a circle of radius r.
fn ngon_area(r: f64, n: usize) -> f64 {
    0.5 * n as f64 * r * r * (std::f64::consts::TAU / n as f64).sin()
}

#[test]
fn solid_primitives_and_booleans() {
    let s = run("BOX 0,0,0 10,20,30\nBOX 20,0 30,10 5\nCYLINDER 50,0,0 5 10\n");
    let v: Vec<f64> = solids(&s).iter().map(|b| b.volume()).collect();
    assert!(close(v[0], 6000.0) && close(v[1], 500.0), "{v:?}");
    let n = s.segments(5.0);
    assert!(close(v[2], ngon_area(5.0, n) * 10.0), "{} vs {}", v[2], ngon_area(5.0, n) * 10.0);
    // A box with a through hole.
    let s = run("BOX 0,0,0 20,20,10\nCYLINDER 10,10,-1 4 12\nSUBTRACT 0,5  10,6  \n");
    let b = solids(&s);
    assert_eq!(b.len(), 1);
    let n = s.segments(4.0);
    assert!(close(b[0].volume(), 4000.0 - ngon_area(4.0, n) * 10.0), "{}", b[0].volume());
    let val = b[0].validate();
    assert!(val.is_valid(), "{val:?}");
    assert_eq!(val.genus, 1);
}

#[test]
fn extrude_revolve_slice() {
    let s = run("RECTANG 0,0 10,10\nEXTRUDE L  5\n");
    assert!(close(solids(&s)[0].volume(), 500.0));
    assert!(s.ents().len() == 1, "the profile is consumed");
    // A rectangle 2..4 × 0..10 turned about the Y axis: a tube.
    let s = run("RECTANG 2,0 4,10\nREVOLVE L  Y 360\n");
    let v = solids(&s)[0].volume();
    let exact = std::f64::consts::PI * (16.0 - 4.0) * 10.0;
    assert!((v - exact).abs() / exact < 0.01, "{v} vs {exact}");
    // Slicing keeps both halves; the volumes add up.
    let s = run("BOX 0,0,0 10,10,10\nSLICE L  XY 0,0,3 B\n");
    let mut v: Vec<f64> = solids(&s).iter().map(|b| b.volume()).collect();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert!(close(v[0], 300.0) && close(v[1], 700.0), "{v:?}");
    let s = run("BOX 0,0,0 10,10,10\nSLICE L  XY 0,0,3 0,0,9\n");
    assert_eq!(solids(&s).len(), 1);
    assert!(close(solids(&s)[0].volume(), 700.0));
}

#[test]
fn flatshot_and_massprop() {
    let mut s = run("BOX 0,0,0 20,20,10\nCYLINDER 10,10,-1 4 12\nSUBTRACT 0,5  10,6  \nFLATSHOT Front 100,0\n");
    let flat = |e: &&Entity| matches!(e.kind, EntityKind::Line { .. } | EntityKind::Polyline { .. });
    let hidden = s.ents().iter().filter(flat).filter(|e| e.props.layer == "Hidden").count();
    let visible = s.ents().iter().filter(flat).filter(|e| e.props.layer != "Hidden").count();
    // Front view: the outline is one closed polyline; the hole's two silhouettes are hidden lines.
    assert!(hidden == 2 && visible >= 1, "hidden {hidden}, visible {visible}");
    // The front view is 20 wide and 10 high, placed at (100, 0).
    let lines = s.ents().iter().filter(flat).map(|e| s.dwg.entity_bbox(e)).fold(Bbox2::EMPTY, |a, b| a.union(&b));
    assert!(lines.min.approx_eq(v2(100.0, 0.0), 1e-9) && lines.max.approx_eq(v2(120.0, 10.0), 1e-9), "{lines:?}");
    s.log.clear();
    s.execute("MASSPROP 0,5 ").unwrap();
    assert!(s.log[0].starts_with("Volume: "), "{:?}", s.log);
}

#[test]
fn solids_round_trip_through_dxf() {
    let s = run("BOX 0,0,0 20,20,10\nCYLINDER 10,10,-1 4 12\nSUBTRACT 0,5  10,6  \n");
    let v0 = solids(&s)[0].volume();
    for v in [crate::io::dxf::Version::R2000, crate::io::dxf::Version::R2007] {
        let text = crate::io::dxf::write(&s.dwg, v);
        assert!(text.contains("3DSOLID") && text.contains("AcDbModelerGeometry"));
        let back = crate::io::dxf::read(text.as_bytes()).unwrap();
        let EntityKind::Solid3d(b) = &back.entities[0].kind else { panic!("{:?}", back.entities[0].kind.type_name()) };
        assert!(close(b.volume(), v0), "{} vs {v0}", b.volume());
        assert!(b.validate().is_valid());
    }
    // R12 has no solids: a polyface mesh with the same volume.
    let text = crate::io::dxf::write(&s.dwg, crate::io::dxf::Version::R12);
    let back = crate::io::dxf::read(text.as_bytes()).unwrap();
    let EntityKind::Mesh(m) = &back.entities[0].kind else { panic!() };
    let polys: Vec<Vec<usize>> = m.faces.iter().map(|f| f.iter().map(|&i| i as usize).collect()).collect();
    let solid = crate::solid::Solid::from_mesh(m.verts.clone(), polys);
    assert!(close(solid.volume(), v0), "{} vs {v0}", solid.volume());
}
