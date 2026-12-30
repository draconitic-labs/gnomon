//! The checker against parts whose measures were worked out by hand, in every form a DXF
//! commonly takes, and against files with one planted fault each.

use gnomon::check::{Check, Level, Options, Repair, repair};
use gnomon::io::{dxf, plot};
use gnomon::math::v2;
use gnomon::model::{Drawing, Text};
use gnomon::model::{Entity, EntityKind};
use gnomon::sheet::{SheetOptions, drawing_sheet, plot_first, template, template_count};

fn open(name: &str) -> Drawing {
    let path = format!("{}/tests/parts/{name}", env!("CARGO_MANIFEST_DIR"));
    dxf::read(&std::fs::read(path).unwrap()).unwrap()
}

fn look(d: &Drawing) -> Check {
    Check::new(d, &Options::default())
}

fn kinds(c: &Check) -> Vec<&'static str> {
    c.findings.iter().map(|f| f.kind).collect()
}

fn answers() -> Vec<(String, f64, f64, f64, usize)> {
    let t = include_str!("parts/answers.tsv");
    t.lines()
        .skip(1)
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f[0].into(), f[2].parse().unwrap(), f[3].parse().unwrap(), f[4].parse().unwrap(), f[5].parse().unwrap())
        })
        .collect()
}

#[test]
fn every_part_measures_as_worked_out() {
    for (file, w, h, len, paths) in answers() {
        let c = look(&open(&file));
        let k = c.unit;
        assert!((c.bbox.width() * k - w).abs() < 1e-3, "{file} width {}", c.bbox.width() * k);
        assert!((c.bbox.height() * k - h).abs() < 1e-3, "{file} height {}", c.bbox.height() * k);
        assert!((c.len * k - len).abs() < 1e-2, "{file} length {}", c.len * k);
        assert_eq!(c.pierces, paths, "{file} pierces");
    }
}

#[test]
fn planted_faults_are_found_and_sound_parts_pass() {
    let planted = [
        ("17-small-gap", "gap"),
        ("18-drawn-twice", "duplicate"),
        ("19-overlap", "overlap"),
        ("20-crumbs", "speck"),
        ("21-live-text", "text"),
        ("22-no-units", "units"),
        ("23-hole-over-the-edge", "crossing"),
        ("24-loose-middle", "island"),
    ];
    for (file, ..) in answers() {
        let c = look(&open(&file));
        match planted.iter().find(|p| file.starts_with(p.0)) {
            Some((_, kind)) => assert!(kinds(&c).contains(kind), "{file}: {:?}", kinds(&c)),
            // R12 has no place to say its units.
            None => assert!(c.findings.iter().all(|f| f.level == Level::Note || f.kind == "units"), "{file}: {:?}", kinds(&c)),
        }
    }
}

#[test]
fn repair_leaves_the_same_part_without_the_fault() {
    let plain = look(&open("01-plain.dxf"));
    for file in ["17-small-gap.dxf", "18-drawn-twice.dxf", "19-overlap.dxf", "20-crumbs.dxf"] {
        let d = open(file);
        let o = Options::default();
        let fixed = repair(&d, &Check::new(&d, &o), &o, &Repair::default());
        // Through a file and back, in each version written.
        for v in [dxf::Version::R12, dxf::Version::R2000, dxf::Version::R2007] {
            let c = look(&dxf::read(dxf::write(&fixed, v).as_bytes()).unwrap());
            let left: Vec<&str> = kinds(&c).into_iter().filter(|k| !(v == dxf::Version::R12 && *k == "units")).collect();
            assert!(left.is_empty(), "{file}: {left:?}");
            assert!((c.len * c.unit - plain.len).abs() < 0.05, "{file} {}", c.len);
            assert_eq!((c.parts, c.holes, c.pierces), (plain.parts, plain.holes, plain.pierces), "{file}");
        }
    }
}

#[test]
fn a_wrong_file_is_named_for_what_it_is() {
    let say = |b: &[u8]| dxf::read(b).unwrap_err().to_string();
    assert!(say(b"AC1032\0\0\0").contains("DWG"));
    assert!(say(b"%PDF-1.7\n").contains("PDF"));
    assert!(say(b"<!DOCTYPE html><html>").contains("web page"));
    assert!(say(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>").contains("SVG"));
    assert!(say(b"").contains("empty"));
}

#[test]
fn a_sheet_carries_its_dimensions_into_the_file() {
    let d = open("01-plain.dxf");
    let o = SheetOptions { paper: v2(297.0, 210.0), inch: false, title: "Plate".into(), cells: vec![], dims: true };
    let s = drawing_sheet(&d, &look(&d), &o);
    let back = dxf::read(dxf::write(&s, dxf::Version::R2000).as_bytes()).unwrap();
    let texts: Vec<String> = back.entities.iter().filter_map(|e| if let EntityKind::Text(t) = &e.kind { Some(t.value.clone()) } else { None }).collect();
    for want in ["2x %%c9", "%%c25", "30 x 10", "4x R12"] {
        assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
    }
    assert!(back.entities.iter().filter(|e| matches!(e.kind, EntityKind::Dimension(_))).count() >= 8);
    // The dimensions are notes: the part under them still measures the same.
    let c = look(&back);
    assert!((c.len - 585.902634).abs() < 1e-3 && c.findings.iter().all(|f| f.level == Level::Note), "{:?}", kinds(&c));
    assert!(plot::to_pdf(&[plot_first(&s).unwrap()], "Plate").starts_with(b"%PDF"));
}

#[test]
fn a_template_covers_the_part_at_full_size() {
    let d = open("01-plain.dxf");
    let c = look(&d);
    let a4 = v2(210.0, 297.0);
    assert_eq!(template(&d, c.unit, c.bbox, a4, false).len(), 1);
    // Ten times the size takes a grid, and the count is known without drawing it.
    let n = template(&d, 10.0, c.bbox, a4, false).len();
    assert!(n > 12, "{n}");
    assert_eq!(n, template_count(10.0, c.bbox, a4));
}

#[test]
fn text_on_a_cut_layer_can_become_lines() {
    let mut d = open("01-plain.dxf");
    let layer = d.entities[0].props.layer.clone();
    let mut e = Entity::new(EntityKind::Text(Text::new(v2(20.0, 5.0), 6.0, "A1")));
    e.props.layer = layer;
    d.add_raw(e);
    let o = Options::default();
    let c = Check::new(&d, &o);
    assert!(kinds(&c).contains(&"text"));
    let f = repair(&d, &c, &o, &Repair { letters: true, ..Repair::default() });
    let c = Check::new(&f, &o);
    assert!(!kinds(&c).contains(&"text"));
    assert!(c.len > 590.0);
}

#[test]
fn a_sheet_edge_is_told_from_a_part() {
    let mut s = gnomon::cmd::Session::new(Drawing::new());
    // Two drilled plates on a drawn sheet.
    s.execute("RECTANG F 0 0,0 300,200\nRECTANG F 5 10,10 110,70\nCIRCLE 20,20 3\nCIRCLE 100,60 3\nRECTANG F 5 120,10 220,70\nCIRCLE 130,20 3\nCIRCLE 210,60 3").unwrap();
    let o = Options::default();
    let c = Check::new(&s.dwg, &o);
    assert_eq!(kinds(&c), ["frame"]);
    assert_eq!((c.parts, c.holes, c.pierces), (2, 4, 7));
    let c = Check::new(&repair(&s.dwg, &c, &o, &Repair { frame: true, ..Repair::default() }), &o);
    assert!(c.findings.is_empty());
    assert_eq!((c.parts, c.holes, c.pierces), (2, 4, 6));
    // A sign with two O's in it is one part whose middles fall out.
    let mut s = gnomon::cmd::Session::new(Drawing::new());
    s.execute("RECTANG F 0 0,0 100,50\nCIRCLE 25,25 15\nCIRCLE 25,25 8\nCIRCLE 70,25 15\nCIRCLE 70,25 8").unwrap();
    assert_eq!(kinds(&Check::new(&s.dwg, &o)), ["island"]);
}

#[test]
fn a_line_that_ends_on_one_and_is_met_by_others_keeps_its_ends() {
    let mut s = gnomon::cmd::Session::new(Drawing::new());
    // A frame with a title block: the block's top line ends on the frame and has two uprights on it.
    s.execute("LINE 0,0 400,0 400,280 0,280 C\nLINE 200,0 200,50 400,50 \nLINE 200,20 400,20 \nLINE 320,0 320,20 \nLINE 360,0 360,20 ").unwrap();
    let c = Check::new(&s.dwg, &Options::default());
    let area = c.loops.iter().map(|l| l.area).fold(0.0, f64::max);
    assert!((area - 400.0 * 280.0).abs() < 1e-6, "{area}");
    assert_eq!(kinds(&c), ["branch"]);
}

/// Ends a hundredth of a millimetre apart count as met, but the reader is told, and a repair closes them.
#[test]
fn a_corner_that_does_not_quite_meet_is_mentioned() {
    let lines = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n";
    let line = |a: (f64, f64), b: (f64, f64)| format!("0\nLINE\n8\n0\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n", a.0, a.1, b.0, b.1);
    let side = |g: f64| [line((0.0, 0.0), (100.0, 0.0)), line((100.0, 0.0), (100.0, 60.0)), line((100.0, 60.0), (0.0, 60.0)), line((0.0, 60.0), (0.0, g))].concat();
    let one = |g: f64| format!("0\nLWPOLYLINE\n8\n0\n90\n5\n70\n0\n10\n0\n20\n0\n10\n100\n20\n0\n10\n100\n20\n60\n10\n0\n20\n60\n10\n0\n20\n{g}\n");
    for (body, told) in [(side(0.009), true), (one(0.009), true), (side(0.001), false), (side(0.0), false)] {
        let d = dxf::read(format!("{lines}{body}0\nENDSEC\n0\nEOF\n").as_bytes()).unwrap();
        let c = look(&d);
        assert_eq!((kinds(&c).contains(&"loose"), c.parts), (told, 1));
        assert!(c.findings.iter().all(|f| f.level == Level::Note));
        let fixed = look(&repair(&d, &c, &Options::default(), &Repair::default()));
        assert_eq!(kinds(&fixed), Vec::<&str>::new());
    }
}
