//! Writing a checked drawing back with its faults put right.

use super::graph::turn;
use super::{Check, Options, Piece, Role, gather, unit_mm};
use crate::geom::*;
use crate::math::*;
use crate::model::explode::text_world_strokes;
use crate::model::*;
use std::collections::HashSet;

/// Which repairs to make. Curves on cut layers come out as closed polylines, arcs and circles
/// (and splines and ellipses, unless `arcs` turns them into arcs); everything else is kept.
#[derive(Clone, Debug)]
pub struct Repair {
    /// Close gaps up to this wide, in millimetres (0 leaves them).
    pub gaps: f64,
    /// Take out cuts that lie on other cuts.
    pub doubles: bool,
    /// Take out specks.
    pub specks: bool,
    /// Join pieces into polylines.
    pub join: bool,
    /// Circles saved as many short lines become true circles.
    pub rounds: bool,
    /// Turn splines and ellipses into arcs within this distance, in millimetres (0 keeps them).
    pub arcs: f64,
    /// Turn text into single-stroke lines.
    pub letters: bool,
    /// Take out the edge of the sheet the parts lie on, where one is drawn.
    pub frame: bool,
    /// Leave out layers that are not for the machine.
    pub drop_notes: bool,
    /// Write in this INSUNITS unit, scaling to match.
    pub unit: Option<i16>,
}

impl Default for Repair {
    fn default() -> Self {
        Repair { gaps: 2.0, doubles: true, specks: true, join: true, rounds: true, arcs: 0.0, letters: false, frame: false, drop_notes: false, unit: None }
    }
}

/// The repaired drawing.
pub fn repair(dwg: &Drawing, check: &Check, opts: &Options, r: &Repair) -> Drawing {
    let g = gather(dwg, opts);
    let source = match g.sheet {
        Some(i) => &dwg.layouts[i].entities,
        None => &dwg.entities,
    };
    let mut out: Vec<Entity> = Vec::new();
    // What is not cut stays as it was. A source entity with nothing to cut in it is kept whole.
    let mut broken: HashSet<usize> = HashSet::new();
    for p in &g.parts {
        if p.role == Role::Cut && p.ent.kind.curve().is_some() || r.letters && matches!(p.ent.kind, EntityKind::Text(_)) && p.role != Role::Note {
            broken.insert(p.src);
        }
    }
    let mut done: HashSet<usize> = HashSet::new();
    for p in &g.parts {
        if p.role == Role::Note && r.drop_notes {
            continue;
        }
        if !broken.contains(&p.src) {
            if done.insert(p.src) {
                out.push(source[p.src].clone());
            }
            continue;
        }
        match &p.ent.kind {
            EntityKind::Text(t) if r.letters && p.role != Role::Note => {
                for s in text_world_strokes(t) {
                    if s.len() > 1 {
                        out.push(Entity::with_props(EntityKind::Polyline { pl: Polyline2::from_points(&s, false), width: 0.0, elevation: 0.0 }, p.ent.props.clone()));
                    }
                }
            }
            k if p.role == Role::Cut && k.curve().is_some() => {}
            _ => out.push(p.ent.clone()),
        }
    }
    // Entities on layers that are switched off are kept too.
    for e in source {
        if !dwg.is_visible(e) && !r.drop_notes {
            out.push(e.clone());
        }
    }

    let mut c = check.clone();
    if r.frame && c.frame.is_some() {
        let edge = c.frame_pieces();
        c.leave_out(&edge);
    }
    if r.gaps > 0.0 {
        close_gaps(&mut c, r.gaps / check.unit);
    } else {
        c.trace();
        c.nest();
    }
    if !r.doubles {
        for x in &check.extras {
            out.push(entity(&x.curve, &props_on(dwg, x.layer)));
        }
    }
    if !r.specks {
        for &i in check.specks.iter().filter(|i| !c.dropped.contains(i)) {
            out.push(entity(&check.pieces[i].curve, &check.pieces[i].props));
        }
    }
    let mut w = Writer { r, tol: check.tol, arcs: r.arcs / check.unit, out: &mut out };
    let mut used = vec![false; c.pieces.len()];
    if r.join {
        for l in &c.loops {
            l.run.iter().for_each(|x| used[x.0] = true);
            match l.circle {
                Some((o, rad)) if r.rounds && l.run.len() > 1 && (l.facets > 0 || !matches!(c.pieces[l.run[0].0].curve, Curve2::Line(_))) => {
                    w.out.push(Entity::with_props(EntityKind::Circle { c: o.to3(0.0), r: rad }, c.pieces[l.run[0].0].props.clone()));
                }
                Some((o, rad)) if r.rounds && matches!(c.pieces[l.run[0].0].curve, Curve2::Spline(_) | Curve2::Ellipse(_)) => {
                    w.out.push(Entity::with_props(EntityKind::Circle { c: o.to3(0.0), r: rad }, c.pieces[l.run[0].0].props.clone()));
                }
                _ => w.chain(&c.pieces, &l.run, true),
            }
        }
        for p in &c.paths {
            if p.run.iter().all(|x| !used[x.0]) {
                p.run.iter().for_each(|x| used[x.0] = true);
                w.chain(&c.pieces, &p.run, p.closed);
            }
        }
    }
    for (i, p) in c.pieces.iter().enumerate() {
        if !used[i] && !c.specks.contains(&i) && !(p.shared && r.join) {
            w.chain(&c.pieces, &[(i, true)], false);
        }
    }

    let mut d = dwg.clone();
    d.entities = Vec::with_capacity(out.len());
    if let Some(i) = g.sheet {
        d.layouts[i].entities.clear();
        d.entities.extend(dwg.entities.iter().cloned());
    }
    for mut e in out {
        e.handle = d.new_handle();
        d.entities.push(e);
    }
    if check.unit_stated && r.unit.is_none() {
        return d;
    }
    let code = r.unit.unwrap_or(match check.unit {
        u if (u - 25.4).abs() < 1e-9 => 1,
        u if (u - 304.8).abs() < 1e-9 => 2,
        u if (u - 10.0).abs() < 1e-9 => 5,
        u if (u - 1000.0).abs() < 1e-9 => 6,
        _ => 4,
    });
    let k = check.unit / unit_mm(code).unwrap_or(check.unit);
    if (k - 1.0).abs() > 1e-12 {
        scale_drawing(&mut d, k);
    }
    d.header.insunits = code;
    d.header.measurement = if matches!(code, 1 | 2 | 3 | 8 | 9 | 10) { 0 } else { 1 };
    d
}

/// Scale model space about the origin, annotation sizes with it.
pub(crate) fn scale_drawing(d: &mut Drawing, k: f64) {
    let x = Xform2::scale(k, k);
    for e in &mut d.entities {
        e.kind = e.kind.transform(&x);
    }
    for s in &mut d.dim_styles {
        s.dimscale = if s.dimscale > 0.0 { s.dimscale * k } else { k };
    }
    for l in &mut d.layouts {
        for v in &mut l.viewports {
            v.view_center = v.view_center * k;
            v.view_height *= k;
        }
    }
    d.header.ltscale *= k;
    d.header.textsize *= k;
}

fn props_on(dwg: &Drawing, layer: usize) -> Props {
    Props { layer: dwg.layers.get(layer).map(|l| l.name.clone()).unwrap_or_else(|| "0".into()), ..Props::default() }
}

fn entity(c: &Curve2, props: &Props) -> Entity {
    Entity::with_props(EntityKind::from_curve(c, 0.0), props.clone())
}

/// Bring the two sides of each gap together: lines run on to where they meet, a line follows a
/// curve's end, and two curves get a short line between them.
pub(super) fn close_gaps(c: &mut Check, widest: f64) {
    let gaps = std::mem::take(&mut c.gaps);
    for g in &gaps {
        if g.width > widest {
            continue;
        }
        let (pa, pb) = (c.end(g.a), c.end(g.b));
        let line = |c: &Check, e: (usize, usize)| match &c.pieces[e.0].curve {
            Curve2::Line(l) if l.len() > 4.0 * g.width => Some(*l),
            _ => None,
        };
        let (la, lb) = (line(c, g.a), line(c, g.b));
        let node = c.pieces[g.a.0].n[g.a.1];
        let put = |c: &mut Check, e: (usize, usize), p: Vec2| {
            if let Curve2::Line(l) = &mut c.pieces[e.0].curve {
                if e.1 == 0 { l.a = p } else { l.b = p }
            }
            c.nodes[node] = p;
        };
        let meet = match (la, lb) {
            (Some(x), Some(y)) if g.a.0 != g.b.0 => {
                let (u, v) = (x.dir().norm(), y.dir().norm());
                let s = u.cross(v);
                let hit = if s.abs() > 0.05 { Some(x.a + u * ((y.a - x.a).cross(v) / s)) } else { None };
                Some(hit.filter(|h| h.dist(pa) <= 3.0 * g.width && h.dist(pb) <= 3.0 * g.width).unwrap_or(pa.mid(pb)))
            }
            (Some(_), None) => Some(pb),
            (None, Some(_)) => Some(pa),
            _ => None,
        };
        match meet {
            Some(m) => {
                if la.is_some() {
                    put(c, g.a, m);
                }
                if lb.is_some() {
                    put(c, g.b, m);
                }
                c.pieces[g.b.0].n[g.b.1] = node;
            }
            None => {
                let mut p = c.pieces[g.a.0].clone();
                p.curve = Curve2::Line(Line2::new(pa, pb));
                p.len = pa.dist(pb);
                p.n = [node, c.pieces[g.b.0].n[g.b.1]];
                p.shared = false;
                c.pieces.push(p);
            }
        }
    }
    c.trace();
    c.nest();
}

struct Writer<'a> {
    r: &'a Repair,
    tol: f64,
    arcs: f64,
    out: &'a mut Vec<Entity>,
}

impl Writer<'_> {
    /// One path as entities: a polyline where it is lines and arcs, broken where the layer or colour changes.
    fn chain(&mut self, pieces: &[Piece], run: &[(usize, bool)], closed: bool) {
        let key = |i: usize| (&pieces[i].props.layer, pieces[i].props.color);
        // Start a closed path at a change of layer, so that no run is split across its start.
        let n = run.len();
        let mut run = run.to_vec();
        let one = run.iter().all(|x| key(x.0) == key(run[0].0));
        if closed && !one {
            if let Some(k) = (0..n).find(|&k| key(run[k].0) != key(run[(k + n - 1) % n].0)) {
                run.rotate_left(k);
            }
        }
        let mut segs: Vec<Seg> = Vec::new();
        let mut whole = closed && one;
        let mut k = 0;
        while k < n {
            let (i, fwd) = run[k];
            let p = &pieces[i];
            let c = if fwd { p.curve.clone() } else { p.curve.reversed() };
            let last = k + 1 == n || key(run[k + 1].0) != key(i);
            match &c {
                Curve2::Arc(a) if a.is_full() => self.out.push(entity(&c, &p.props)),
                Curve2::Line(l) => segs.push(Seg::Line(*l)),
                Curve2::Arc(a) if a.sweep.abs() > 3.0 && (n > 1 || closed) => {
                    segs.push(Seg::Arc(a.sub(0.0, 0.5)));
                    segs.push(Seg::Arc(a.sub(0.5, 1.0)));
                }
                Curve2::Arc(a) => segs.push(Seg::Arc(*a)),
                c if self.arcs > 0.0 => segs.extend(arcs_through(c, self.arcs)),
                c => {
                    whole = false;
                    self.flush(&mut segs, false, &p.props);
                    self.out.push(entity(c, &p.props));
                }
            }
            if last {
                self.flush(&mut segs, whole, &p.props);
            }
            k += 1;
        }
    }

    fn flush(&mut self, segs: &mut Vec<Seg>, closed: bool, props: &Props) {
        let segs = std::mem::take(segs);
        if segs.is_empty() {
            return;
        }
        if segs.len() == 1 && !closed || !self.r.join {
            for s in &segs {
                let c = match s {
                    Seg::Line(l) => Curve2::Line(*l),
                    Seg::Arc(a) => Curve2::Arc(*a),
                };
                self.out.push(entity(&c, props));
            }
            return;
        }
        let mut pl = Polyline2::from_segs(&segs, closed);
        // Ends that met within the tolerance become one corner.
        pl.verts.dedup_by(|b, a| {
            let same = a.p.dist(b.p) < 1e-3 * self.tol;
            if same {
                a.bulge = b.bulge;
            }
            same
        });
        self.out.push(Entity::with_props(EntityKind::Polyline { pl, width: 0.0, elevation: 0.0 }, props.clone()));
    }
}

/// Lines and arcs that follow a curve within `tol`, tangent to one another.
pub fn arcs_through(c: &Curve2, tol: f64) -> Vec<Seg> {
    let mut cuts: Vec<f64> = match c {
        Curve2::Spline(s) => s.breakpoints().iter().map(|&u| s.t_of(u)).collect(),
        _ => (0..=8).map(|k| k as f64 / 8.0 * c.t_max()).collect(),
    };
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    let mut out = Vec::new();
    for w in cuts.windows(2) {
        fit(c, w[0], w[1], tol, 0, &mut out);
    }
    out
}

fn fit(c: &Curve2, t0: f64, t1: f64, tol: f64, depth: u32, out: &mut Vec<Seg>) {
    let (p0, p1) = (c.at(t0), c.at(t1));
    let h = 1e-6 * (t1 - t0);
    let (d0, d1) = (c.deriv(t0 + h).norm(), c.deriv(t1 - h).norm());
    let pts: Vec<Vec2> = (1..12).map(|k| c.at(t0 + (t1 - t0) * k as f64 / 12.0)).collect();
    if p0.dist(p1) > 1e-12 {
        let l = Line2::new(p0, p1);
        if pts.iter().all(|p| l.closest(*p).1.dist(*p) <= 0.05 * tol) {
            out.push(Seg::Line(l));
            return;
        }
        if let Some(two) = biarc(p0, d0, p1, d1) {
            let off = pts.iter().map(|p| two.iter().map(|s| s.closest(*p).1.dist(*p)).fold(f64::MAX, f64::min)).fold(0.0, f64::max);
            if off <= tol {
                out.extend(two);
                return;
            }
        }
    }
    if depth >= 14 {
        out.push(Seg::Line(Line2::new(p0, p1)));
        return;
    }
    let m = 0.5 * (t0 + t1);
    fit(c, t0, m, tol, depth + 1, out);
    fit(c, m, t1, tol, depth + 1, out);
}

/// Two arcs from `p0` heading along `d0` to `p1` heading along `d1`, tangent where they meet.
fn biarc(p0: Vec2, d0: Vec2, p1: Vec2, d1: Vec2) -> Option<[Seg; 2]> {
    let v = p1 - p0;
    let vt = v.dot(d0 + d1);
    let a = 2.0 * (1.0 - d0.dot(d1));
    let d = if a < 1e-9 {
        if vt.abs() < 1e-12 {
            return None;
        }
        v.dot(v) / (2.0 * vt)
    } else {
        (-vt + (vt * vt + a * v.dot(v)).sqrt()) / a
    };
    if !d.is_finite() || d <= 0.0 {
        return None;
    }
    let m = (p0 + d0 * d).mid(p1 - d1 * d);
    let (c0, c1) = (m - p0, p1 - m);
    if c0.len() < 1e-12 || c1.len() < 1e-12 {
        return None;
    }
    let (a0, a1) = (turn(d0, c0), turn(c1, d1));
    if a0.abs() > 1.6 || a1.abs() > 1.6 {
        return None;
    }
    Some([Seg::from_bulge(p0, m, (a0 / 2.0).tan()), Seg::from_bulge(m, p1, (a1 / 2.0).tan())])
}
