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
    let planted =
        [("17-small-gap", "gap"), ("18-drawn-twice", "duplicate"), ("19-overlap", "overlap"), ("20-crumbs", "speck"), ("21-live-text", "text"), ("22-no-units", "units"), ("23-hole-over-the-edge", "crossing"), ("24-loose-middle", "island")];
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
