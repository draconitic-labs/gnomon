//! DXF: reading R12–R2018 (ASCII and binary) and writing R12, R2000 and R2007.

pub mod read;
pub mod tags;
pub mod write;

pub use read::{ReadReport, read, read_with_report};
pub use tags::DxfError;
pub use write::{Version, write};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::*;
    use crate::model::*;

    use crate::samples::all_entities as sample;

    fn kinds(d: &Drawing) -> Vec<&'static str> {
        let mut v: Vec<&'static str> = d.entities.iter().map(|e| e.type_name()).collect();
        v.sort();
        v
    }

    #[test]
    fn round_trip_modern() {
        let d = sample();
        for ver in [Version::R2000, Version::R2007] {
            let text = write(&d, ver);
            let (r, report) = read_with_report(text.as_bytes()).unwrap();
            assert!(report.skipped.is_empty(), "{:?}", report.skipped);
            assert_eq!(kinds(&r), kinds(&d), "{ver:?}");
            // Geometry survives exactly (shortest round-trip float formatting).
            for (a, b) in d.entities.iter().zip(r.entities.iter()) {
                match (&a.kind, &b.kind) {
                    (EntityKind::Dimension(x), EntityKind::Dimension(y)) => {
                        assert_eq!((x.kind, x.def, x.p13, x.p14, x.p15), (y.kind, y.def, y.p13, y.p14, y.p15));
                    }
                    (EntityKind::Hatch(x), EntityKind::Hatch(y)) => {
                        assert_eq!(x.loops, y.loops);
                        assert_eq!(x.solid, y.solid);
                        if !x.solid {
                            assert_eq!(x.lines.len(), y.lines.len());
                            for (p, q) in x.lines.iter().zip(&y.lines) {
                                assert!((p.angle - q.angle).abs() < 1e-9 && p.delta.approx_eq(q.delta, 1e-9) && p.origin.approx_eq(q.origin, 1e-9), "{p:?} {q:?}");
                            }
                        }
                    }
                    (EntityKind::Text(x), EntityKind::Text(y)) => {
                        assert_eq!(x.value, y.value);
                        assert!((x.rotation - y.rotation).abs() < 1e-12 && x.align_pt == y.align_pt && x.halign == y.halign && x.valign == y.valign);
                    }
                    (EntityKind::Arc { start: s0, end: e0, .. }, EntityKind::Arc { start: s1, end: e1, .. }) => {
                        assert!((norm_angle(*s0) - *s1).abs() < 1e-12 && (norm_angle(*e0) - *e1).abs() < 1e-12);
                    }
                    (EntityKind::Ellipse(x), EntityKind::Ellipse(y)) => {
                        assert!(x.c == y.c && x.major == y.major && x.ratio == y.ratio && (x.e0 - y.e0).abs() < 1e-12 && (x.sweep - y.sweep).abs() < 1e-12);
                    }
                    (EntityKind::XLine { dir: d0, .. }, EntityKind::XLine { dir: d1, .. }) => assert!(d0.norm().approx_eq(*d1, 1e-12)),
                    (x, y) => assert_eq!(x, y),
                }
                assert_eq!(a.props.layer, b.props.layer);
            }
            assert_eq!(r.layouts.len(), 1);
            assert_eq!(r.layouts[0].name, "Sheet A3");
            assert_eq!(r.layouts[0].viewports.len(), 1);
            assert_eq!(r.layouts[0].entities.len(), 1);
            assert!(r.block("BOLT").is_some());
            assert_eq!(r.layer("Hidden").unwrap().linetype, "HIDDEN");
            assert_eq!(r.layer("Walls").unwrap().color, Color::RED);
            // Writing what was read gives the same file again (floats equal to 1e-12 relative:
            // hatch pattern offsets pass through a rotation and its inverse).
            let again = write(&r, ver);
            let same = |x: &&str, y: &&str| x == y || matches!((x.trim().parse::<f64>(), y.trim().parse::<f64>()), (Ok(p), Ok(q)) if (p - q).abs() <= 1e-12 * p.abs().max(1.0));
            let (a, b): (Vec<&str>, Vec<&str>) = (text.lines().collect(), again.lines().collect());
            if a.len() != b.len() || !a.iter().zip(&b).all(|(x, y)| same(x, y)) {
                let i = a.iter().zip(&b).position(|(x, y)| !same(x, y)).unwrap_or(a.len().min(b.len()));
                panic!(
                    "{ver:?} second generation differs at line {i}:\n{}\n---\n{}",
                    a[i.saturating_sub(30)..(i + 10).min(a.len())].join("|"),
                    b[i.saturating_sub(30)..(i + 10).min(b.len())].join("|")
                );
            }
        }
    }

    #[test]
    fn output_is_reproducible() {
        // The same drawing writes the same file, even across a clock tick (the sample holds
        // a 3DSOLID, whose ACIS header carries a date).
        let d = sample();
        let a = write(&d, Version::R2007);
        std::thread::sleep(std::time::Duration::from_millis(1100));
        assert!(a == write(&d, Version::R2007));
    }

    #[test]
    fn round_trip_r12() {
        let d = sample();
        let text = write(&d, Version::R12);
        assert!(!text.contains("LWPOLYLINE") && !text.contains("ELLIPSE") && !text.contains("HATCH") && !text.contains("MTEXT"));
        let (r, report) = read_with_report(text.as_bytes()).unwrap();
        assert!(report.skipped.is_empty(), "{:?}", report.skipped);
        // Same drawing extents (ellipse and spline become fine polylines; the xline is dropped).
        let (e0, e1) = (d.extents(), r.extents());
        assert!(e0.min.approx_eq(e1.min, 0.05) && e0.max.approx_eq(e1.max, 0.05), "{e0:?} {e1:?}");
        // Solid hatch area is preserved by the trapezoids.
        let solid_area: f64 = r
            .entities
            .iter()
            .filter_map(|e| if let EntityKind::Solid2d { pts } = &e.kind { Some(pts) } else { None })
            .filter(|p| (199.0..=221.0).contains(&p[0].x))
            .map(|p| polygon_area(&[p[0], p[1], p[3], p[2]]).abs())
            .sum();
        assert!((solid_area - 400.0).abs() < 1e-9, "{solid_area}");
    }

    #[test]
    fn ocs_mirrored_arc() {
        // An arc with extrusion (0,0,-1): OCS x is world -x.
        let dxf = "0\nSECTION\n2\nENTITIES\n0\nARC\n8\n0\n10\n5\n20\n0\n30\n0\n40\n2\n50\n0\n51\n90\n210\n0\n220\n0\n230\n-1\n0\nENDSEC\n0\nEOF\n";
        let d = read(dxf.as_bytes()).unwrap();
        let c = d.entities[0].curve().unwrap();
        // OCS (7,0) → world (-7,0); OCS (5,2) → world (-5,2).
        let pts = c.endpoints();
        assert!(pts.iter().any(|p| p.approx_eq(v2(-7.0, 0.0), 1e-12)) && pts.iter().any(|p| p.approx_eq(v2(-5.0, 2.0), 1e-12)), "{pts:?}");
        assert!(c.at(0.5).y > 0.0);
    }

    #[test]
    fn inch_layout_plots_at_paper_size() {
        // An ARCH D sheet set up in inches: groups 44 and 45 stay in millimetres, the border line
        // and the viewport are in inches.
        let dxf = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n10\n21\n0\n\
                   0\nLINE\n67\n1\n8\n0\n10\n1\n20\n1\n11\n35\n21\n1\n\
                   0\nVIEWPORT\n67\n1\n8\n0\n10\n18\n20\n12\n40\n20\n41\n10\n69\n2\n12\n5\n22\n0\n45\n10\n0\nENDSEC\n\
                   0\nSECTION\n2\nOBJECTS\n0\nLAYOUT\n100\nAcDbPlotSettings\n44\n914.4\n45\n609.6\n72\n0\n\
                   100\nAcDbLayout\n1\nARCH D\n71\n1\n10\n0\n20\n0\n11\n36\n21\n24\n0\nENDSEC\n0\nEOF\n";
        let d = read(dxf.as_bytes()).unwrap();
        let check = |d: &Drawing| {
            let l = &d.layouts[0];
            assert_eq!((l.paper, l.unit), (v2(914.4, 609.6), 25.4));
            let sheet = crate::render::plot_layout(d, l);
            assert_eq!(sheet.size, v2(914.4, 609.6));
            let b = crate::render::prims_bbox(&sheet.prims);
            // The border runs from 1 to 35 inches; the 1:1 viewport puts the model line at y = 12 inches.
            assert!(b.min.approx_eq(v2(25.4, 25.4), 1e-9) && b.max.approx_eq(v2(889.0, 304.8), 1e-9), "{b:?}");
        };
        check(&d);
        check(&read(write(&d, Version::R2000).as_bytes()).unwrap());
    }
}
