//! Editing operations on curves: trim, extend, break, fillet, chamfer, join, lengthen, divide.

use super::curve::Curve2;
use super::intersect::{intersect, intersect_ext};
use super::offset::stitch;
use super::polyline::{Polyline2, Seg};
use super::prim::{Arc2, Line2};
use crate::math::*;
use std::f64::consts::{PI, TAU};

/// Remove the piece of `c` that contains `pick`, bounded by the cutting curves.
/// Returns the remaining pieces, or `None` if nothing bounds the picked piece.
pub fn trim(c: &Curve2, cutters: &[Curve2], pick: Vec2, tol: f64) -> Option<Vec<Curve2>> {
    let mut ts: Vec<f64> = Vec::new();
    for k in cutters {
        if k == c {
            continue;
        }
        for h in intersect(c, k, tol) {
            ts.push(h.ta);
        }
    }
    ts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ts.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    let tmax = c.t_max();
    let tp = c.closest(pick).0;
    if c.is_closed() {
        if ts.len() < 2 {
            return None;
        }
        // Cyclic interval containing tp.
        let (lo, hi) = match ts.iter().position(|&t| t > tp) {
            Some(0) | None => (*ts.last().unwrap(), ts[0]),
            Some(k) => (ts[k - 1], ts[k]),
        };
        return Some(vec![c.sub_wrapping(hi, lo)]);
    }
    let inner: Vec<f64> = ts.into_iter().filter(|&t| t > 1e-9 && t < tmax - 1e-9).collect();
    if inner.is_empty() {
        return None;
    }
    let lo = inner.iter().copied().filter(|&t| t <= tp).fold(0.0, f64::max);
    let hi = inner.iter().copied().filter(|&t| t > tp).fold(tmax, f64::min);
    let mut out = Vec::new();
    if lo > 1e-9 {
        out.push(c.sub(0.0, lo));
    }
    if hi < tmax - 1e-9 {
        out.push(c.sub(hi, tmax));
    }
    Some(out)
}

/// Lengthen the end of `c` nearest `pick` to the nearest boundary it meets.
pub fn extend(c: &Curve2, boundaries: &[Curve2], pick: Vec2, tol: f64) -> Option<Curve2> {
    if c.is_closed() {
        return None;
    }
    let at_end = pick.dist(c.end()) < pick.dist(c.start());
    match c {
        Curve2::Line(_) | Curve2::Arc(_) | Curve2::Ellipse(_) => {
            let period = match c {
                Curve2::Arc(a) => TAU / a.sweep.abs(),
                Curve2::Ellipse(e) => TAU / e.sweep.abs(),
                _ => f64::INFINITY,
            };
            let mut best: Option<f64> = None;
            for b in boundaries {
                if b == c {
                    continue;
                }
                for h in intersect_ext(c, b, true, false, tol) {
                    // Express the hit beyond the chosen end.
                    let mut t = h.ta;
                    if period.is_finite() {
                        t = t.rem_euclid(period);
                        if !at_end && t > 1e-9 {
                            t -= period;
                        }
                    }
                    let ok = if at_end { t > 1.0 + 1e-9 } else { t < -1e-9 };
                    if ok && best.is_none_or(|bt| if at_end { t < bt } else { t > bt }) {
                        best = Some(t);
                    }
                }
            }
            let t = best?;
            Some(if at_end { c.sub(0.0, t) } else { c.sub(t, 1.0) })
        }
        Curve2::Poly(p) => {
            // Extend the end segment as a line or arc, then splice it back.
            let k = if at_end { p.n_segs() - 1 } else { 0 };
            let seg = p.seg(k);
            let sc = match seg {
                Seg::Line(l) => Curve2::Line(l),
                Seg::Arc(a) => Curve2::Arc(a),
            };
            let probe = if at_end { sc.end() } else { sc.start() };
            let ext = extend(&sc, boundaries, probe, tol)?;
            let mut q = p.clone();
            let n = q.verts.len();
            if at_end {
                q.verts[n - 1].p = ext.end();
                if let Curve2::Arc(a) = ext {
                    q.verts[n - 2].bulge = a.bulge();
                }
            } else {
                q.verts[0].p = ext.start();
                if let Curve2::Arc(a) = ext {
                    q.verts[0].bulge = a.bulge();
                }
            }
            Some(Curve2::Poly(q))
        }
        Curve2::Spline(_) => None,
    }
}

/// Split `c` at the points nearest `p1` and `p2`, removing the piece between them.
/// With `p1 == p2` the curve is split in two at that point.
pub fn break_between(c: &Curve2, p1: Vec2, p2: Vec2) -> Vec<Curve2> {
    let t1 = c.closest(p1).0;
    let t2 = c.closest(p2).0;
    let tmax = c.t_max();
    if c.is_closed() {
        if (t1 - t2).abs() < 1e-12 {
            return vec![c.clone()];
        }
        // AutoCAD removes the counter-clockwise piece from the first to the second point.
        return vec![c.sub_wrapping(t2, t1)];
    }
    let (a, b) = if t1 <= t2 { (t1, t2) } else { (t2, t1) };
    let mut out = Vec::new();
    if a > 1e-12 {
        out.push(c.sub(0.0, a));
    }
    if b < tmax - 1e-12 {
        out.push(c.sub(b, tmax));
    }
    out
}

/// Keep the part of `c` from the parameter `t` towards the side containing `keep_t`.
fn keep_side(c: &Curve2, t: f64, keep_t: f64) -> Curve2 {
    if keep_t < t { c.sub(0.0, t) } else { c.sub(t, c.t_max()) }
}

/// The result of a fillet or chamfer: the two edited curves and the connecting curve.
#[derive(Clone, Debug)]
pub struct Corner {
    pub first: Curve2,
    pub second: Curve2,
    pub joint: Option<Curve2>,
}

fn as_line_or_arc(c: &Curve2) -> bool {
    matches!(c, Curve2::Line(_) | Curve2::Arc(_))
}

/// Parameter of point `p` on the extension of a line or arc.
fn ext_param(c: &Curve2, p: Vec2) -> f64 {
    match c {
        Curve2::Line(l) => l.project(p),
        Curve2::Arc(a) => {
            let t = a.param_near((p - a.c).angle());
            t
        }
        _ => c.closest(p).0,
    }
}

/// Round the corner between two lines/arcs with radius `r`; the picks choose which parts to keep.
/// A zero radius makes a sharp corner (both curves trimmed or extended to meet).
pub fn fillet(c1: &Curve2, pick1: Vec2, c2: &Curve2, pick2: Vec2, r: f64, tol: f64) -> Option<Corner> {
    if !as_line_or_arc(c1) || !as_line_or_arc(c2) {
        return None;
    }
    let tp1 = ext_param(c1, c1.closest(pick1).1);
    let tp2 = ext_param(c2, c2.closest(pick2).1);
    if r <= tol {
        let hits = intersect_ext(c1, c2, true, true, tol);
        let h = hits.iter().min_by(|a, b| {
            let da = a.p.dist(pick1) + a.p.dist(pick2);
            let db = b.p.dist(pick1) + b.p.dist(pick2);
            da.partial_cmp(&db).unwrap()
        })?;
        return Some(Corner { first: keep_side(c1, ext_param(c1, h.p), tp1), second: keep_side(c2, ext_param(c2, h.p), tp2), joint: None });
    }
    // Candidate centres: intersections of the ±r offsets of both curves (extended).
    let offs = |c: &Curve2| -> Vec<Curve2> {
        match c {
            Curve2::Line(l) => vec![Curve2::Line(l.offset(r)), Curve2::Line(l.offset(-r))],
            Curve2::Arc(a) => {
                let mut v = vec![Curve2::Arc(Arc2 { r: a.r + r, ..Arc2::circle(a.c, 1.0) })];
                if a.r - r > tol {
                    v.push(Curve2::Arc(Arc2 { r: a.r - r, ..Arc2::circle(a.c, 1.0) }));
                }
                v
            }
            _ => vec![],
        }
    };
    let full1 = matches!(c1, Curve2::Arc(a) if a.is_full());
    let full2 = matches!(c2, Curve2::Arc(a) if a.is_full());
    let corner = intersect_ext(c1, c2, true, true, tol).into_iter().map(|h| h.p).min_by(|a, b| (a.dist(pick1) + a.dist(pick2)).partial_cmp(&(b.dist(pick1) + b.dist(pick2))).unwrap());
    let (tp1, tp2) = (keep_param(c1, corner, tp1), keep_param(c2, corner, tp2));
    let mut best: Option<(f64, Corner)> = None;
    for o1 in offs(c1) {
        for o2 in offs(c2) {
            for h in intersect_ext(&o1, &o2, true, true, tol) {
                let ctr = h.p;
                let foot = |c: &Curve2| -> Vec2 {
                    match c {
                        Curve2::Line(l) => l.at(l.project(ctr)),
                        Curve2::Arc(a) => a.c + (ctr - a.c).norm() * a.r,
                        _ => unreachable!(),
                    }
                };
                let f1 = foot(c1);
                let f2 = foot(c2);
                let t1 = ext_param(c1, f1);
                let t2 = ext_param(c2, f2);
                // The fillet must keep the picked parts: the tangent point lies between the
                // pick and the corner, so the picked side must be the kept side.
                // Circles are not trimmed (as in AutoCAD): the fillet only touches them.
                let k1 = if full1 { c1.clone() } else { keep_side(c1, t1, tp1) };
                let k2 = if full2 { c2.clone() } else { keep_side(c2, t2, tp2) };
                if k1.len() < tol || k2.len() < tol {
                    continue;
                }
                // The arc runs from f1 to f2 the short way round, and must leave each kept
                // curve tangentially in the direction away from it (no cusp).
                let a1 = (f1 - ctr).angle();
                let a2 = (f2 - ctr).angle();
                let ccw = ccw_sweep(a1, a2);
                // Direction of travel along k1 arriving at f1, and leaving f2 along k2.
                let k1_dir_at_f = if keep_side_is_before(t1, tp1) { k1.deriv(k1.t_max()).norm() } else { -k1.deriv(0.0).norm() };
                let k2_dir_at_f = if keep_side_is_before(t2, tp2) { -k2.deriv(k2.t_max()).norm() } else { k2.deriv(0.0).norm() };
                // Either way round may be the tangent-continuous one.
                for sweep in [ccw, ccw - TAU] {
                    let arc = Arc2 { c: ctr, r, a0: a1, sweep };
                    let at = arc.deriv(0.0).norm();
                    let bt = arc.deriv(1.0).norm();
                    // A whole circle is tangent to the fillet either way round.
                    let mis = if full1 { 0.0 } else { 1.0 - k1_dir_at_f.dot(at) } + if full2 { 0.0 } else { 1.0 - k2_dir_at_f.dot(bt) };
                    if mis > 1e-6 {
                        continue;
                    }
                    let score = f1.dist(pick1) + f2.dist(pick2) + arc.len() * 1e-3;
                    if best.as_ref().is_none_or(|(s, _)| score < *s) {
                        best = Some((score, Corner { first: k1.clone(), second: k2.clone(), joint: Some(Curve2::Arc(arc)) }));
                    }
                }
            }
        }
    }
    best.map(|b| b.1)
}

/// For a line meeting a corner at `x`: a parameter on the picked side of the corner, far beyond
/// it, so the kept part is chosen by the side of the corner the pick lies on (as AutoCAD does)
/// rather than by the side of the cut point. Arcs keep the pick parameter.
fn keep_param(c: &Curve2, corner: Option<Vec2>, tp: f64) -> f64 {
    let (Curve2::Line(l), Some(x)) = (c, corner) else { return tp };
    let tx = l.project(x);
    let side = if (tp - tx).abs() > 1e-12 {
        (tp - tx).signum()
    } else if tx > 0.5 {
        -1.0
    } else {
        1.0
    };
    tx + side * 1e9
}

fn keep_side_is_before(t: f64, keep_t: f64) -> bool {
    keep_t < t
}

/// Bevel the corner of two lines, cutting `d1` from the first and `d2` from the second.
pub fn chamfer(c1: &Curve2, pick1: Vec2, c2: &Curve2, pick2: Vec2, d1: f64, d2: f64, tol: f64) -> Option<Corner> {
    let (Curve2::Line(l1), Curve2::Line(l2)) = (c1, c2) else { return None };
    let hits = intersect_ext(c1, c2, true, true, tol);
    let x = hits.first()?.p;
    let tp1 = l1.project(c1.closest(pick1).1);
    let tp2 = l2.project(c2.closest(pick2).1);
    let tx1 = l1.project(x);
    let tx2 = l2.project(x);
    // Unit directions from the corner towards the picked sides.
    let u1 = (l1.at(tp1) - x).norm();
    let u2 = (l2.at(tp2) - x).norm();
    let u1 = if u1.len2() == 0.0 { (l1.at(if tx1 > 0.5 { 0.0 } else { 1.0 }) - x).norm() } else { u1 };
    let u2 = if u2.len2() == 0.0 { (l2.at(if tx2 > 0.5 { 0.0 } else { 1.0 }) - x).norm() } else { u2 };
    let q1 = x + u1 * d1;
    let q2 = x + u2 * d2;
    let first = keep_side(c1, l1.project(q1), keep_param(c1, Some(x), tp1));
    let second = keep_side(c2, l2.project(q2), keep_param(c2, Some(x), tp2));
    let joint = if q1.approx_eq(q2, tol) { None } else { Some(Curve2::Line(Line2::new(q1, q2))) };
    Some(Corner { first, second, joint })
}

/// Round every vertex between two line segments of a polyline (FILLET Polyline).
pub fn fillet_polyline(p: &Polyline2, r: f64) -> Polyline2 {
    corner_polyline(p, |prev: Line2, next: Line2| {
        let u1 = (prev.a - prev.b).norm();
        let u2 = (next.b - next.a).norm();
        let theta = u1.dot(u2).clamp(-1.0, 1.0).acos();
        if theta < 1e-9 || (PI - theta) < 1e-9 {
            return None;
        }
        let d = r / (theta / 2.0).tan();
        if d > prev.len() + 1e-12 || d > next.len() + 1e-12 {
            return None;
        }
        let a = prev.b + u1 * d;
        let b = next.a + u2 * d;
        // Bulge of the tangent arc: included angle is π − θ, sign from the turn direction.
        let turn = (prev.b - prev.a).cross(next.b - next.a);
        let incl = (PI - theta) * turn.signum();
        Some((a, b, (incl / 4.0).tan()))
    })
}

/// Bevel every vertex between two line segments of a polyline (CHAMFER Polyline).
pub fn chamfer_polyline(p: &Polyline2, d1: f64, d2: f64) -> Polyline2 {
    corner_polyline(p, |prev: Line2, next: Line2| {
        if d1 > prev.len() + 1e-12 || d2 > next.len() + 1e-12 {
            return None;
        }
        let u1 = (prev.a - prev.b).norm();
        let u2 = (next.b - next.a).norm();
        if u1.cross(u2).abs() < 1e-12 {
            return None;
        }
        Some((prev.b + u1 * d1, next.a + u2 * d2, 0.0))
    })
}

fn corner_polyline(p: &Polyline2, f: impl Fn(Line2, Line2) -> Option<(Vec2, Vec2, f64)>) -> Polyline2 {
    let n = p.verts.len();
    let mut out = Polyline2::new(p.closed);
    for i in 0..n {
        let has_prev = p.closed || i > 0;
        let has_next = p.closed || i + 1 < n;
        let v = p.verts[i];
        if has_prev && has_next {
            let pv = p.verts[(i + n - 1) % n];
            let nv = p.verts[(i + 1) % n];
            if pv.bulge.abs() < 1e-12 && v.bulge.abs() < 1e-12 {
                if let Some((a, b, bulge)) = f(Line2::new(pv.p, v.p), Line2::new(v.p, nv.p)) {
                    out.push(a, bulge);
                    out.push(b, 0.0);
                    continue;
                }
            }
        }
        out.push(v.p, v.bulge);
    }
    out.simplify(1e-12)
}

/// Join lines, arcs and polylines whose ends meet into polylines (PEDIT Join / JOIN).
pub fn join(curves: &[Curve2], tol: f64) -> Vec<Polyline2> {
    let mut pieces = Vec::new();
    for c in curves {
        let pl = match c {
            Curve2::Line(l) => Polyline2::from_points(&[l.a, l.b], false),
            Curve2::Arc(a) if !a.is_full() => Polyline2::from_segs(&[Seg::Arc(*a)], false),
            Curve2::Poly(p) if !p.closed => p.clone(),
            _ => continue,
        };
        pieces.push(pl);
    }
    // Pieces may need reversing to chain; try both orientations greedily.
    let mut out = Vec::new();
    while let Some(mut chain) = pieces.pop() {
        loop {
            let end = chain.end();
            let start = chain.start();
            let mut found = false;
            for k in 0..pieces.len() {
                let p = &pieces[k];
                let (fwd_end, rev_end) = (p.start().approx_eq(end, tol), p.end().approx_eq(end, tol));
                let (fwd_start, rev_start) = (p.end().approx_eq(start, tol), p.start().approx_eq(start, tol));
                if fwd_end || rev_end {
                    let next = if fwd_end { pieces.remove(k) } else { pieces.remove(k).reversed() };
                    let mut tmp = vec![chain.clone(), next];
                    tmp.reverse();
                    chain = stitch(tmp, tol).remove(0);
                    found = true;
                    break;
                }
                if fwd_start || rev_start {
                    let prev = if fwd_start { pieces.remove(k) } else { pieces.remove(k).reversed() };
                    chain = stitch(vec![prev, chain.clone()], tol).remove(0);
                    found = true;
                    break;
                }
            }
            if !found || chain.closed {
                break;
            }
        }
        out.push(chain);
    }
    out
}

/// Change the length of an open line, arc or polyline by `delta` at the end nearest `pick`.
pub fn lengthen(c: &Curve2, delta: f64, pick: Vec2) -> Option<Curve2> {
    let at_end = pick.dist(c.end()) <= pick.dist(c.start());
    match c {
        Curve2::Line(l) => {
            let u = l.dir().norm();
            Some(Curve2::Line(if at_end { Line2::new(l.a, l.b + u * delta) } else { Line2::new(l.a - u * delta, l.b) }))
        }
        Curve2::Arc(a) if !a.is_full() => {
            let dt = delta / a.len();
            let n = if at_end { a.sub(0.0, 1.0 + dt) } else { a.sub(-dt, 1.0) };
            if n.sweep.abs() >= TAU || n.sweep * a.sweep <= 0.0 { None } else { Some(Curve2::Arc(n)) }
        }
        Curve2::Poly(p) if !p.closed => {
            let k = if at_end { p.n_segs() - 1 } else { 0 };
            let sc = match p.seg(k) {
                Seg::Line(l) => Curve2::Line(l),
                Seg::Arc(a) => Curve2::Arc(a),
            };
            let probe = if at_end { sc.end() } else { sc.start() };
            let e = lengthen(&sc, delta, probe)?;
            let mut q = p.clone();
            let n = q.verts.len();
            if at_end {
                q.verts[n - 1].p = e.end();
                if let Curve2::Arc(a) = e {
                    q.verts[n - 2].bulge = a.bulge();
                }
            } else {
                q.verts[0].p = e.start();
                if let Curve2::Arc(a) = e {
                    q.verts[0].bulge = a.bulge();
                }
            }
            Some(Curve2::Poly(q))
        }
        _ => None,
    }
}

/// Points dividing a curve into `n` pieces of equal length (DIVIDE), excluding the ends of open curves.
pub fn divide(c: &Curve2, n: usize) -> Vec<Vec2> {
    if n < 2 {
        return vec![];
    }
    let total = c.len();
    let count = if c.is_closed() { n } else { n - 1 };
    (0..count)
        .map(|i| {
            let k = if c.is_closed() { i } else { i + 1 };
            c.at(c.param_at_len(total * k as f64 / n as f64))
        })
        .collect()
}

/// Points every `step` along a curve from its start (MEASURE).
pub fn measure(c: &Curve2, step: f64) -> Vec<Vec2> {
    if step <= 0.0 {
        return vec![];
    }
    let total = c.len();
    let mut out = Vec::new();
    let mut s = step;
    while s < total - 1e-12 && out.len() < 100_000 {
        out.push(c.at(c.param_at_len(s)));
        s += step;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: (f64, f64), b: (f64, f64)) -> Curve2 {
        Curve2::Line(Line2::new(v2(a.0, a.1), v2(b.0, b.1)))
    }

    #[test]
    fn trim_line_between_cutters() {
        let l = line((0.0, 0.0), (10.0, 0.0));
        let cut = [line((3.0, -1.0), (3.0, 1.0)), line((7.0, -1.0), (7.0, 1.0))];
        let r = trim(&l, &cut, v2(5.0, 0.0), 1e-9).unwrap();
        assert_eq!(r.len(), 2);
        assert!(r[0].end().approx_eq(v2(3.0, 0.0), 1e-12));
        assert!(r[1].start().approx_eq(v2(7.0, 0.0), 1e-12));
        let r2 = trim(&l, &cut, v2(9.0, 0.0), 1e-9).unwrap();
        assert_eq!(r2.len(), 1);
        assert!((r2[0].len() - 7.0).abs() < 1e-12);
    }

    #[test]
    fn trim_circle_to_arc() {
        let c = Curve2::Arc(Arc2::circle(v2(0.0, 0.0), 5.0));
        let cut = [line((-10.0, 3.0), (10.0, 3.0))];
        // Pick the top cap: what remains is the big arc below y = 3.
        let r = trim(&c, &cut, v2(0.0, 5.0), 1e-9).unwrap();
        let Curve2::Arc(a) = &r[0] else { panic!() };
        assert!(!a.is_full());
        // Remaining arc spans angles beyond the chord: length = r·(2π − 2·acos(3/5)·...)
        let cap = 2.0 * (4.0f64).atan2(3.0);
        assert!((a.len() - 5.0 * (TAU - cap)).abs() < 1e-9, "{}", a.len());
        assert!(a.mid().y < 0.0);
    }

    #[test]
    fn extend_line_and_arc() {
        let l = line((0.0, 0.0), (5.0, 0.0));
        let b = [line((8.0, -2.0), (8.0, 2.0)), line((12.0, -2.0), (12.0, 2.0))];
        let e = extend(&l, &b, v2(4.0, 0.0), 1e-9).unwrap();
        assert!(e.end().approx_eq(v2(8.0, 0.0), 1e-12));
        assert!(e.start().approx_eq(v2(0.0, 0.0), 1e-12));
        let a = Curve2::Arc(Arc2::ccw(v2(0.0, 0.0), 5.0, 0.0, PI / 4.0));
        let wall = [line((-10.0, 0.0001), (10.0, 0.0001)), line((-10.0, -3.0), (10.0, -3.0))];
        // Extend the end (at 45°) forward until it meets y = 0.0001 on the left side.
        let ea = extend(&a, &wall, v2(3.6, 3.6), 1e-9).unwrap();
        assert!((ea.end().y - 0.0001).abs() < 1e-9 && ea.end().x < 0.0);
        // Extend the start backwards to y = -3 on the right side.
        let eb = extend(&a, &wall, v2(5.0, 0.0), 1e-9).unwrap();
        assert!((eb.start().y + 3.0).abs() < 1e-9 && eb.start().x > 0.0);
    }

    #[test]
    fn fillet_two_lines() {
        let l1 = line((0.0, 0.0), (10.0, 0.0));
        let l2 = line((12.0, 2.0), (12.0, 10.0));
        let c = fillet(&l1, v2(5.0, 0.0), &l2, v2(12.0, 6.0), 2.0, 1e-9).unwrap();
        let Some(Curve2::Arc(a)) = c.joint else { panic!() };
        assert!(a.c.approx_eq(v2(10.0, 2.0), 1e-9));
        assert!((a.r - 2.0).abs() < 1e-12);
        assert!(c.first.end().approx_eq(v2(10.0, 0.0), 1e-9) || c.first.start().approx_eq(v2(10.0, 0.0), 1e-9));
        assert!(c.second.start().approx_eq(v2(12.0, 2.0), 1e-9) || c.second.end().approx_eq(v2(12.0, 2.0), 1e-9));
        assert!((a.sweep.abs() - PI / 2.0).abs() < 1e-9);
        // Tangency: the arc's ends meet the kept curves.
        assert!(c.first.dist(a.start()) < 1e-9 && c.second.dist(a.end()) < 1e-9);
        // Zero radius: sharp corner at (12, 0).
        let z = fillet(&l1, v2(5.0, 0.0), &l2, v2(12.0, 6.0), 0.0, 1e-9).unwrap();
        assert!(z.first.end().approx_eq(v2(12.0, 0.0), 1e-9));
        assert!(z.second.start().approx_eq(v2(12.0, 0.0), 1e-9));
    }

    #[test]
    fn fillet_line_arc_tangency_property() {
        let mut rng = Rng::new(17);
        let mut ok = 0;
        for _ in 0..300 {
            let a = Curve2::Arc(Arc2::ccw(rng.point2(-2.0, 2.0), rng.range(3.0, 6.0), rng.range(0.0, 1.0), rng.range(2.0, 3.0)));
            let l = Curve2::Line(Line2::new(rng.point2(-10.0, -6.0), rng.point2(6.0, 10.0)));
            let r = rng.range(0.2, 1.5);
            let pa = a.at(0.5);
            let pl = l.at(0.2);
            if let Some(cn) = fillet(&a, pa, &l, pl, r, 1e-9) {
                let Some(Curve2::Arc(f)) = cn.joint else { panic!() };
                assert!((f.r - r).abs() < 1e-12);
                // Fillet endpoints lie on the curves, with matching tangents.
                assert!(cn.first.dist(f.start()) < 1e-7, "{cn:?}");
                assert!(cn.second.dist(f.end()) < 1e-7);
                ok += 1;
            }
        }
        assert!(ok > 100, "only {ok} fillets formed");
    }

    #[test]
    fn chamfer_lines() {
        let l1 = line((0.0, 0.0), (10.0, 0.0));
        let l2 = line((10.0, 0.0), (10.0, 10.0));
        let c = chamfer(&l1, v2(2.0, 0.0), &l2, v2(10.0, 8.0), 2.0, 3.0, 1e-9).unwrap();
        let Some(Curve2::Line(j)) = c.joint else { panic!() };
        assert!(j.a.approx_eq(v2(8.0, 0.0), 1e-12) && j.b.approx_eq(v2(10.0, 3.0), 1e-12));
        assert!((c.first.len() - 8.0).abs() < 1e-12 && (c.second.len() - 7.0).abs() < 1e-12);
    }

    #[test]
    fn polyline_fillet_area() {
        // Filleting all corners of a 10×10 square with r=2 removes (4 − π)·r² of area.
        let sq = Polyline2::rect(v2(0.0, 0.0), v2(10.0, 10.0));
        let f = fillet_polyline(&sq, 2.0);
        assert_eq!(f.verts.len(), 8);
        assert!((f.area() - (100.0 - (4.0 - PI) * 4.0)).abs() < 1e-9, "{}", f.area());
        let ch = chamfer_polyline(&sq, 1.0, 1.0);
        assert!((ch.area() - (100.0 - 4.0 * 0.5)).abs() < 1e-12);
    }

    #[test]
    fn join_and_divide() {
        let parts = vec![
            line((0.0, 0.0), (10.0, 0.0)),
            line((10.0, 10.0), (10.0, 0.0)), // reversed orientation
            Curve2::Arc(Arc2::ccw(v2(5.0, 10.0), 5.0, 0.0, PI)),
            line((0.0, 10.0), (0.0, 0.0)),
        ];
        let j = join(&parts, 1e-9);
        assert_eq!(j.len(), 1);
        assert!(j[0].closed);
        assert!((j[0].area().abs() - (100.0 + PI * 12.5)).abs() < 1e-9, "{}", j[0].area());
        let c = Curve2::Arc(Arc2::circle(v2(0.0, 0.0), 1.0));
        let pts = divide(&c, 4);
        assert_eq!(pts.len(), 4);
        let l = line((0.0, 0.0), (10.0, 0.0));
        assert_eq!(divide(&l, 5).len(), 4);
        assert_eq!(measure(&l, 3.0).len(), 3);
        let sp = Curve2::Spline(crate::geom::Nurbs2::clamped_uniform(3, vec![v2(0.0, 0.0), v2(3.0, 5.0), v2(6.0, -5.0), v2(9.0, 0.0)]));
        let dp = divide(&sp, 6);
        let mut prev = sp.start();
        let total = sp.len();
        for p in dp.iter().chain(std::iter::once(&sp.end())) {
            let (t, _) = sp.closest(*p);
            let (t0, _) = sp.closest(prev);
            let seg = sp.len_to(t) - sp.len_to(t0);
            assert!((seg - total / 6.0).abs() < 1e-6, "{seg}");
            prev = *p;
        }
    }

    #[test]
    fn lengthen_and_break() {
        let l = line((0.0, 0.0), (10.0, 0.0));
        let e = lengthen(&l, 2.5, v2(9.0, 0.0)).unwrap();
        assert!((e.len() - 12.5).abs() < 1e-12);
        let a = Curve2::Arc(Arc2::ccw(v2(0.0, 0.0), 2.0, 0.0, PI / 2.0));
        let ea = lengthen(&a, 1.0, a.end()).unwrap();
        assert!((ea.len() - (PI + 1.0)).abs() < 1e-12);
        let b = break_between(&l, v2(3.0, 1.0), v2(6.0, -1.0));
        assert_eq!(b.len(), 2);
        assert!((b[0].len() - 3.0).abs() < 1e-12 && (b[1].len() - 4.0).abs() < 1e-12);
        let c = Curve2::Arc(Arc2::circle(v2(0.0, 0.0), 1.0));
        let bc = break_between(&c, v2(1.0, 0.0), v2(0.0, 1.0));
        // Removes the CCW quarter from (1,0) to (0,1): three quarters remain.
        assert!((bc[0].len() - 1.5 * PI).abs() < 1e-12);
    }

    #[test]
    fn fillet_keeps_the_side_of_the_corner_that_was_picked() {
        let v = Curve2::Line(Line2::new(v2(30.0, 62.0), v2(30.0, 70.0)));
        let h = Curve2::Line(Line2::new(v2(30.0, 70.0), v2(90.0, 70.0)));
        // Picks at the tangent point and between it and the corner keep the far parts.
        for pick in [v2(30.0, 66.0), v2(30.0, 69.0), v2(30.0, 63.0)] {
            let c = fillet(&v, pick, &h, v2(60.0, 70.0), 4.0, 1e-9).unwrap();
            let Some(Curve2::Arc(a)) = c.joint else { panic!() };
            assert!(a.c.approx_eq(v2(34.0, 66.0), 1e-9), "pick {pick:?}: centre {:?}", a.c);
            assert!((a.len() - 2.0 * std::f64::consts::PI).abs() < 1e-9);
            assert!(c.first.start().approx_eq(v2(30.0, 62.0), 1e-9) && c.first.end().approx_eq(v2(30.0, 66.0), 1e-9));
        }
        let c = chamfer(&v, v2(30.0, 69.0), &h, v2(31.0, 70.0), 2.0, 2.0, 1e-9).unwrap();
        assert!(c.first.end().approx_eq(v2(30.0, 68.0), 1e-9) && c.second.start().approx_eq(v2(32.0, 70.0), 1e-9));
    }

    #[test]
    fn fillet_with_a_circle_leaves_it_whole_and_sits_by_the_picks() {
        // Line y = 0, circle centre (50, 30) radius 12: radius-10 fillet centres at x = 50 ± √84.
        let line = Curve2::Line(Line2::new(v2(0.0, 0.0), v2(100.0, 0.0)));
        let circle = Curve2::Arc(Arc2::circle(v2(50.0, 30.0), 12.0));
        let c = fillet(&line, v2(30.0, 0.0), &circle, v2(50.0, 18.0), 10.0, 1e-9).unwrap();
        let Some(Curve2::Arc(a)) = c.joint else { panic!() };
        assert!(a.c.approx_eq(v2(50.0 - 84f64.sqrt(), 10.0), 1e-9), "{:?}", a.c);
        assert!(matches!(c.second, Curve2::Arc(b) if b.is_full()));
        assert!(a.sweep.abs() < std::f64::consts::PI);
    }
}
