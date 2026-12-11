//! Dimension measurement and graphics.
//!
//! A dimension is stored by its definition points; its picture (extension
//! lines, dimension line or arc, arrowheads, text) is generated from those
//! points and the dimension style, exactly as AutoCAD stores it in an anonymous
//! `*D` block.

use super::Drawing;
use super::color::Color;
use super::entity::*;
use super::font;
use super::tables::{Arrow, DimStyle};
use super::units::{AngleUnits, LinearUnits, format_angle, format_length};
use crate::geom::*;
use crate::math::*;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// The measured value: a length in drawing units, or an angle in radians.
pub fn measure(d: &Dimension, ds: &DimStyle) -> f64 {
    let lf = if ds.dimlfac != 0.0 { ds.dimlfac.abs() } else { 1.0 };
    match d.kind {
        DimKind::Linear { rotation } => (d.p14 - d.p13).dot(Vec2::from_angle(rotation)).abs() * lf,
        DimKind::Aligned => d.p13.dist(d.p14) * lf,
        DimKind::Radius => d.def.dist(d.p15) * lf,
        DimKind::Diameter => d.def.dist(d.p15) * lf,
        DimKind::Ordinate { x } => (if x { d.p13.x - d.def.x } else { d.p13.y - d.def.y }).abs() * lf,
        DimKind::Angular3p => angular_sector(d.p15, d.p13, d.p14, d.def).2,
        DimKind::Angular => match angular2_geometry(d) {
            Some((v, r1, r2)) => angular_sector(v, v + r1, v + r2, d.p16).2,
            None => 0.0,
        },
    }
}

/// For a vertex and two ray points, the start angle, end angle and counter-clockwise sweep of the
/// sector (between the rays) that contains the direction of `through`.
fn angular_sector(v: Vec2, p1: Vec2, p2: Vec2, through: Vec2) -> (f64, f64, f64) {
    let a1 = (p1 - v).angle();
    let a2 = (p2 - v).angle();
    let at = (through - v).angle();
    if angle_in_sweep(at, a1, a2, 0.0) { (a1, a2, ccw_sweep(a1, a2)) } else { (a2, a1, ccw_sweep(a2, a1)) }
}

/// Vertex and the two unit ray directions of a two-line angular dimension.
fn angular2_geometry(d: &Dimension) -> Option<(Vec2, Vec2, Vec2)> {
    let l1 = Line2::new(d.p13, d.p14);
    let l2 = Line2::new(d.p15, d.def);
    let h = intersect_ext(&Curve2::Line(l1), &Curve2::Line(l2), true, true, 1e-12);
    let v = h.first()?.p;
    let u1 = l1.dir().norm();
    let u2 = l2.dir().norm();
    // Pick the pair of opposite-or-not rays bounding the sector that holds p16.
    let at = (d.p16 - v).angle();
    let mut best = None;
    for s1 in [1.0, -1.0] {
        for s2 in [1.0, -1.0] {
            let (r1, r2) = (u1 * s1, u2 * s2);
            let (a1, a2) = (r1.angle(), r2.angle());
            let fwd = ccw_sweep(a1, a2) <= PI + 1e-12 && angle_in_sweep(at, a1, a2, 1e-12);
            let back = ccw_sweep(a2, a1) <= PI + 1e-12 && angle_in_sweep(at, a2, a1, 1e-12);
            if fwd || back {
                best = Some((v, r1, r2));
            }
        }
    }
    best
}

/// The dimension text: measurement formatted by the style, with prefix and user override applied.
pub fn text_string(d: &Dimension, ds: &DimStyle) -> String {
    let m = measure(d, ds);
    let trim = ds.dimzin & 8 != 0;
    let mut meas = match d.kind {
        DimKind::Angular | DimKind::Angular3p => format_angle(m, AngleUnits::from_code(ds.dimaunit), ds.dimadec as usize, trim),
        _ => {
            let v = if ds.dimrnd > 0.0 { (m / ds.dimrnd).round() * ds.dimrnd } else { m };
            let mut s = format_length(v, LinearUnits::from_code(ds.dimlunit), ds.dimdec as usize, trim);
            if ds.dimdsep != '.' && ds.dimlunit == 2 {
                s = s.replace('.', &ds.dimdsep.to_string());
            }
            if ds.dimzin & 4 != 0 && s.starts_with("0.") {
                s.remove(0);
            }
            s
        }
    };
    match d.kind {
        DimKind::Radius => meas = format!("R{meas}"),
        DimKind::Diameter => meas = format!("%%c{meas}"),
        _ => {}
    }
    if !ds.dimpost.is_empty() {
        meas = if ds.dimpost.contains("<>") { ds.dimpost.replace("<>", &meas) } else { format!("{meas}{}", ds.dimpost) };
    }
    if d.text.is_empty() || d.text == "<>" {
        meas
    } else if d.text == " " {
        String::new()
    } else {
        d.text.replace("<>", &meas)
    }
}

struct Painter<'a> {
    ds: &'a DimStyle,
    out: Vec<Entity>,
}

impl Painter<'_> {
    fn props(&self, c: Color) -> Props {
        Props { layer: "0".into(), color: c, linetype: "ByBlock".into(), lineweight: -2, ltscale: 1.0, invisible: false }
    }
    fn line(&mut self, a: Vec2, b: Vec2, c: Color) {
        if a.dist(b) > 1e-12 {
            self.out.push(Entity::with_props(EntityKind::Line { a: a.to3(0.0), b: b.to3(0.0) }, self.props(c)));
        }
    }
    fn dimline(&mut self, a: Vec2, b: Vec2) {
        self.line(a, b, self.ds.dimclrd);
    }
    fn extline(&mut self, a: Vec2, b: Vec2) {
        self.line(a, b, self.ds.dimclre);
    }
    /// Arrowhead with its tip at `tip`, pointing along unit `dir`.
    fn arrow(&mut self, tip: Vec2, dir: Vec2) {
        let a = self.ds.s(self.ds.dimasz);
        let c = self.ds.dimclrd;
        let n = dir.perp();
        let kind = if self.ds.dimtsz > 0.0 { Arrow::Oblique } else { self.ds.dimblk };
        match kind {
            Arrow::ClosedFilled => {
                let b1 = tip - dir * a + n * (a / 6.0);
                let b2 = tip - dir * a - n * (a / 6.0);
                self.out.push(Entity::with_props(EntityKind::Solid2d { pts: [tip, b1, b2, b2] }, self.props(c)));
            }
            Arrow::Closed => {
                let b1 = tip - dir * a + n * (a / 6.0);
                let b2 = tip - dir * a - n * (a / 6.0);
                self.line(tip, b1, c);
                self.line(b1, b2, c);
                self.line(b2, tip, c);
            }
            Arrow::Open => {
                self.line(tip, tip - dir * a + n * (a / 6.0), c);
                self.line(tip, tip - dir * a - n * (a / 6.0), c);
            }
            Arrow::Oblique => {
                let t = if self.ds.dimtsz > 0.0 { self.ds.s(self.ds.dimtsz) } else { a } / 2.0;
                let k = (dir + n).norm() * t * std::f64::consts::SQRT_2;
                self.line(tip - k, tip + k, c);
            }
            Arrow::Dot => {
                let r = a / 4.0;
                let mut pl = Polyline2::new(true);
                pl.push(tip + v2(r, 0.0), 1.0);
                pl.push(tip - v2(r, 0.0), 1.0);
                let h = Hatch::new(vec![pl], "SOLID", 1.0, 0.0);
                self.out.push(Entity::with_props(EntityKind::Hatch(Box::new(h)), self.props(c)));
            }
            Arrow::None => {}
        }
    }
    fn text(&mut self, at: Vec2, rotation: f64, s: &str) {
        let mut t = Text::justified(at, self.ds.s(self.ds.dimtxt), s, HAlign::Middle, VAlign::Baseline);
        t.rotation = rotation;
        t.style = self.ds.dimtxsty.clone();
        self.out.push(Entity::with_props(EntityKind::Text(t), self.props(self.ds.dimclrt)));
    }
    fn defpoint(&mut self, p: Vec2) {
        let mut pr = self.props(Color::ByBlock);
        pr.layer = "Defpoints".into();
        self.out.push(Entity::with_props(EntityKind::Point { p: p.to3(0.0), angle: 0.0 }, pr));
    }
}

/// Text rotation that reads left-to-right or bottom-to-top for a line at angle `a`.
pub fn readable(a: f64) -> f64 {
    let a = norm_angle(a);
    if a > FRAC_PI_2 + 1e-9 && a <= 3.0 * FRAC_PI_2 + 1e-9 { norm_angle(a + PI) } else { a }
}

/// Generate the dimension's graphics in world coordinates. Also returns the text midpoint used.
pub fn graphics(dwg: &Drawing, d: &Dimension) -> (Vec<Entity>, Vec2) {
    let ds = dwg.dim_style(&d.style);
    let mut p = Painter { ds, out: Vec::new() };
    let s = text_string(d, ds);
    let txt = ds.s(ds.dimtxt);
    let gap = ds.s(ds.dimgap);
    let asz = ds.s(ds.dimasz);
    let exo = ds.s(ds.dimexo);
    let exe = ds.s(ds.dimexe);
    let tw = font::text_width(&s, txt, 1.0);
    // Text centre offset from a line, for "above" placement: half the cap height plus the gap.
    let above = gap + txt / 2.0;
    // Text entities are justified Middle (vertical centre of the cap height).
    let mid_shift = 0.0;
    let text_mid;
    match d.kind {
        DimKind::Linear { .. } | DimKind::Aligned => {
            let u = match d.kind {
                DimKind::Linear { rotation } => Vec2::from_angle(rotation),
                _ => (d.p14 - d.p13).norm(),
            };
            let n = u.perp();
            let d1 = d.p13 + n * (d.def - d.p13).dot(n);
            let d2 = d.p14 + n * (d.def - d.p14).dot(n);
            for (o, q) in [(d.p13, d1), (d.p14, d2)] {
                let v = q - o;
                if v.len() > 1e-12 {
                    let w = v.norm();
                    p.extline(o + w * exo, q + w * exe);
                }
            }
            let rot = readable(u.angle());
            let up = Vec2::from_angle(rot).perp();
            let len = d1.dist(d2);
            let inside = len >= 2.0 * asz + if ds.dimtad { 0.0 } else { tw + 2.0 * gap };
            let dir = if len > 1e-12 { (d2 - d1).norm() } else { u };
            text_mid = if d.text_user {
                d.text_mid
            } else if ds.dimtad {
                d1.mid(d2) + up * above
            } else {
                d1.mid(d2)
            };
            if inside {
                if !ds.dimtad && !d.text_user {
                    // Break the dimension line around the text.
                    let half = tw / 2.0 + gap;
                    let m = d1.mid(d2);
                    p.dimline(d1, m - dir * half);
                    p.dimline(m + dir * half, d2);
                } else {
                    p.dimline(d1, d2);
                }
                p.arrow(d1, -dir);
                p.arrow(d2, dir);
            } else {
                // Arrows outside, pointing in, with short tails.
                p.dimline(d1, d2);
                p.dimline(d1 - dir * (2.0 * asz), d1);
                p.dimline(d2, d2 + dir * (2.0 * asz));
                p.arrow(d1, dir);
                p.arrow(d2, -dir);
            }
            p.text(text_mid + up * mid_shift, rot, &s);
            p.defpoint(d.p13);
            p.defpoint(d.p14);
            p.defpoint(d.def);
        }
        DimKind::Radius => {
            let c = d.def;
            let q = d.p15;
            let dir = (q - c).norm();
            let rot = readable(dir.angle());
            let up = Vec2::from_angle(rot).perp();
            p.dimline(c, q);
            p.arrow(q, dir);
            text_mid = if d.text_user { d.text_mid } else { c.mid(q) + up * above };
            p.text(text_mid, rot, &s);
            p.defpoint(c);
            p.defpoint(q);
        }
        DimKind::Diameter => {
            let a = d.p15;
            let b = d.def;
            let dir = (a - b).norm();
            let rot = readable(dir.angle());
            let up = Vec2::from_angle(rot).perp();
            p.dimline(b, a);
            p.arrow(a, dir);
            p.arrow(b, -dir);
            text_mid = if d.text_user { d.text_mid } else { a.mid(b) + up * above };
            p.text(text_mid, rot, &s);
            p.defpoint(a);
            p.defpoint(b);
        }
        DimKind::Angular3p | DimKind::Angular => {
            let (v, q1, q2, arcpt) = match d.kind {
                DimKind::Angular3p => (d.p15, d.p13, d.p14, d.def),
                _ => match angular2_geometry(d) {
                    Some((v, r1, r2)) => {
                        // Use the far endpoint of each line along its ray for extension lines.
                        let far = |a: Vec2, b: Vec2, r: Vec2| if (a - v).dot(r) > (b - v).dot(r) { a } else { b };
                        (v, far(d.p13, d.p14, r1), far(d.p15, d.def, r2), d.p16)
                    }
                    None => return (vec![], d.text_mid),
                },
            };
            let r = v.dist(arcpt);
            let (a1, a2, sweep) = angular_sector(v, q1, q2, arcpt);
            let arc = Arc2 { c: v, r, a0: a1, sweep };
            // Extension lines out to the arc when the defining points lie inside its radius.
            for (q, ang) in [(q1, a1), (q2, a2)] {
                let dq = v.dist(q);
                let w = Vec2::from_angle(ang);
                if dq + exo < r {
                    p.extline(v + w * (dq + exo), v + w * (r + exe));
                } else if dq - exo > r {
                    p.extline(v + w * (dq - exo), v + w * (r - exe));
                }
            }
            p.out.push(Entity::with_props(EntityKind::from_curve(&Curve2::Arc(arc), 0.0), p.props(ds.dimclrd)));
            let t0 = arc.deriv(0.0).norm();
            let t1 = arc.deriv(1.0).norm();
            p.arrow(arc.start(), -t0);
            p.arrow(arc.end(), t1);
            let mid_ang = a1 + sweep / 2.0;
            let rot = readable(mid_ang - FRAC_PI_2);
            let radial = Vec2::from_angle(mid_ang);
            text_mid = if d.text_user { d.text_mid } else { v + radial * (r + above) };
            p.text(text_mid, rot, &s);
            p.defpoint(q1);
            p.defpoint(q2);
            p.defpoint(arcpt);
            let _ = TAU;
        }
        DimKind::Ordinate { x } => {
            let f = d.p13;
            let e = d.p14;
            // Leader from just off the feature to the leader end, jogging when needed.
            let (start, jog) = if x {
                let s = f + v2(0.0, if e.y > f.y { exo } else { -exo });
                (s, v2(f.x, (f.y + e.y) / 2.0))
            } else {
                let s = f + v2(if e.x > f.x { exo } else { -exo }, 0.0);
                (s, v2((f.x + e.x) / 2.0, f.y))
            };
            let jog2 = if x { v2(e.x, jog.y + (e.y - jog.y) / 2.0) } else { v2(jog.x + (e.x - jog.x) / 2.0, e.y) };
            p.extline(start, jog);
            p.extline(jog, jog2);
            p.extline(jog2, e);
            let (rot, dir) = if x { (FRAC_PI_2, v2(0.0, (e.y - f.y).signum())) } else { (0.0, v2((e.x - f.x).signum(), 0.0)) };
            text_mid = if d.text_user { d.text_mid } else { e + dir * (gap + tw / 2.0) };
            p.text(text_mid, rot, &s);
            p.defpoint(d.def);
            p.defpoint(f);
            p.defpoint(e);
        }
    }
    (p.out, text_mid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dwg() -> Drawing {
        Drawing::new()
    }

    #[test]
    fn linear_measurement_and_text() {
        let d = Dimension::linear(v2(0.0, 0.0), v2(100.0, 30.0), v2(50.0, -20.0), 0.0);
        let ds = DimStyle::standard();
        assert!((measure(&d, &ds) - 100.0).abs() < 1e-12);
        assert_eq!(text_string(&d, &ds), "100");
        let v = Dimension::linear(v2(0.0, 0.0), v2(100.0, 30.0), v2(-20.0, 0.0), FRAC_PI_2);
        assert!((measure(&v, &ds) - 30.0).abs() < 1e-12);
        let a = Dimension::aligned(v2(0.0, 0.0), v2(30.0, 40.0), v2(0.0, 10.0));
        assert_eq!(text_string(&a, &ds), "50");
        let mut ds2 = DimStyle::standard();
        ds2.dimzin = 0;
        ds2.dimdec = 3;
        assert_eq!(text_string(&a, &ds2), "50.000");
        ds2.dimlunit = 4;
        ds2.dimdec = 4;
        let ar = Dimension::aligned(v2(0.0, 0.0), v2(78.5, 0.0), v2(0.0, 10.0));
        assert_eq!(text_string(&ar, &ds2), "6'-6 1/2\"");
    }

    #[test]
    fn linear_graphics_geometry() {
        let d = Dimension::linear(v2(0.0, 0.0), v2(100.0, 30.0), v2(50.0, -20.0), 0.0);
        let (ents, mid) = graphics(&dwg(), &d);
        // Two extension lines, a dimension line, two arrows, a text, three defpoints.
        let lines: Vec<_> = ents.iter().filter(|e| matches!(e.kind, EntityKind::Line { .. })).collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(ents.iter().filter(|e| matches!(e.kind, EntityKind::Solid2d { .. })).count(), 2);
        // Dimension line at y = -20 from x = 0 to 100.
        assert!(lines.iter().any(|e| matches!(e.kind, EntityKind::Line { a, b } if (a.y + 20.0).abs() < 1e-12 && (b.y + 20.0).abs() < 1e-12 && (a.x - b.x).abs() == 100.0)));
        // Text sits above the dimension line at the middle.
        assert!((mid.x - 50.0).abs() < 1e-12 && mid.y > -20.0);
        // Extension line of the second point overshoots the dimension line by DIMEXE.
        assert!(lines.iter().any(|e| matches!(e.kind, EntityKind::Line { a, b } if (a.x - 100.0).abs() < 1e-12 && (b.y - (-20.0 - 1.25)).abs() < 1e-12)));
    }

    #[test]
    fn angular_measure() {
        let ds = DimStyle::standard();
        let d = Dimension::angular3p(v2(0.0, 0.0), v2(10.0, 0.0), v2(0.0, 10.0), v2(5.0, 5.0));
        assert!((measure(&d, &ds) - FRAC_PI_2).abs() < 1e-12);
        assert_eq!(text_string(&d, &ds), "90°");
        // The reflex side when the arc point is on the other side.
        let r = Dimension::angular3p(v2(0.0, 0.0), v2(10.0, 0.0), v2(0.0, 10.0), v2(-5.0, -5.0));
        assert!((measure(&r, &ds) - 1.5 * PI).abs() < 1e-12);
        // Two-line form: lines y=0 and y=x, arc in the first octant → 45°.
        let mut l = Dimension::new(DimKind::Angular);
        l.p13 = v2(2.0, 0.0);
        l.p14 = v2(10.0, 0.0);
        l.p15 = v2(1.0, 1.0);
        l.def = v2(8.0, 8.0);
        l.p16 = v2(6.0, 2.0);
        assert!((measure(&l, &ds) - PI / 4.0).abs() < 1e-12);
        l.p16 = v2(-6.0, 2.0);
        assert!((measure(&l, &ds) - 3.0 * PI / 4.0).abs() < 1e-12);
        let (ents, _) = graphics(&dwg(), &l);
        assert!(ents.iter().any(|e| matches!(e.kind, EntityKind::Arc { .. })));
    }

    #[test]
    fn radial() {
        let ds = DimStyle::standard();
        let r = Dimension::radius(v2(0.0, 0.0), v2(3.0, 4.0));
        assert_eq!(text_string(&r, &ds), "R5");
        let dd = Dimension::diameter(v2(0.0, 0.0), 12.5, 0.3);
        assert_eq!(text_string(&dd, &ds), "%%c25");
        assert_eq!(font::decode_controls(&text_string(&dd, &ds)), "Ø25");
    }
}
