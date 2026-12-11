//! Offset curves.
//!
//! Lines and arcs offset exactly. Polylines follow the raw-offset-and-clip
//! method: offset each segment, join neighbours (extending to their meeting
//! point across gaps, trimming where they overlap), split the raw result at its
//! self-intersections, and keep only the pieces that stay at the full offset
//! distance from the original. Ellipses and splines offset to interpolating
//! splines whose deviation from the true offset is checked against the tolerance.

use super::curve::Curve2;
use super::intersect::{intersect_ext, self_intersect};
use super::nurbs::Nurbs2;
use super::polyline::{Polyline2, Seg};
use super::prim::{Arc2, Line2};
use crate::math::*;

/// How gaps at convex corners of polylines are closed (AutoCAD's OFFSETGAPTYPE).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GapType {
    /// Extend the neighbouring segments to their intersection.
    #[default]
    Extend,
    /// Fill with an arc around the original vertex.
    Round,
    /// Fill with a straight chamfer between the segment ends.
    Chamfer,
}

/// Offset `c` by `d` (positive to the left of the direction of travel).
pub fn offset(c: &Curve2, d: f64, tol: f64) -> Vec<Curve2> {
    offset_with(c, d, tol, GapType::Extend)
}

pub fn offset_with(c: &Curve2, d: f64, tol: f64, gap: GapType) -> Vec<Curve2> {
    if d == 0.0 {
        return vec![c.clone()];
    }
    match c {
        Curve2::Line(l) => vec![Curve2::Line(l.offset(d))],
        Curve2::Arc(a) => a.offset(d).map(Curve2::Arc).into_iter().collect(),
        Curve2::Poly(p) => offset_polyline(p, d, tol, gap).into_iter().map(Curve2::Poly).collect(),
        Curve2::Ellipse(_) | Curve2::Spline(_) => offset_smooth(c, d, tol).into_iter().collect(),
    }
}

/// The side a pick point lies on: +1 left of the curve's travel, -1 right.
pub fn side_of(c: &Curve2, p: Vec2) -> f64 {
    if c.is_closed() {
        // For closed curves "inside" is left of a counter-clockwise curve.
        let inside = match c {
            Curve2::Poly(pl) => pl.contains(p),
            Curve2::Arc(a) => p.dist(a.c) < a.r,
            _ => {
                let pts = c.flatten(c.bbox().diag() * 1e-5);
                winding_number(&pts, p) != 0
            }
        };
        let ccw = c.area() > 0.0;
        return if inside == ccw { 1.0 } else { -1.0 };
    }
    let (t, q) = c.closest(p);
    let tan = c.deriv(t);
    let s = tan.cross(p - q);
    if s >= 0.0 { 1.0 } else { -1.0 }
}

fn offset_smooth(c: &Curve2, d: f64, tol: f64) -> Option<Curve2> {
    let tol = tol.max(1e-9);
    let true_off = |t: f64| {
        let tan = c.deriv(t).norm();
        c.at(t) + tan.perp() * d
    };
    let tmax = c.t_max();
    let closed = c.is_closed();
    let mut n = 16usize;
    while n <= 4096 {
        let pts: Vec<Vec2> = (0..=n).map(|i| true_off(tmax * i as f64 / n as f64)).collect();
        let (st, et) = if closed {
            // Matching end tangents make the interpolant close smoothly.
            let tn = c.deriv(0.0).norm();
            (Some(tn), Some(tn))
        } else {
            (None, None)
        };
        let s = Nurbs2::interpolate(&pts, 3, st, et)?;
        // Check deviation at the midpoints between samples.
        let mut worst: f64 = 0.0;
        for i in 0..n {
            let t = tmax * (i as f64 + 0.5) / n as f64;
            let q = true_off(t);
            worst = worst.max(Curve2::Spline(s.clone()).dist(q));
        }
        if worst <= tol {
            return Some(Curve2::Spline(s));
        }
        n *= 2;
    }
    None
}

/// Trim or extend `s` so it ends at point `p` (which lies on its extension).
fn set_end(s: &Seg, p: Vec2) -> Seg {
    match s {
        Seg::Line(l) => Seg::Line(Line2::new(l.a, p)),
        Seg::Arc(a) => {
            let t = a.param_near((p - a.c).angle());
            let t = if t <= 1e-12 { t + std::f64::consts::TAU / a.sweep.abs() } else { t };
            Seg::Arc(a.sub(0.0, t))
        }
    }
}

fn set_start(s: &Seg, p: Vec2) -> Seg {
    match s {
        Seg::Line(l) => Seg::Line(Line2::new(p, l.b)),
        Seg::Arc(a) => {
            let t = a.param_near((p - a.c).angle());
            let t = if t >= 1.0 - 1e-12 { t - std::f64::consts::TAU / a.sweep.abs() } else { t };
            Seg::Arc(a.sub(t, 1.0))
        }
    }
}

fn seg_curve(s: &Seg) -> Curve2 {
    match s {
        Seg::Line(l) => Curve2::Line(*l),
        Seg::Arc(a) => Curve2::Arc(*a),
    }
}

/// Offset a polyline; may produce several pieces where the offset pinches off.
pub fn offset_polyline(pl: &Polyline2, d: f64, tol: f64, gap: GapType) -> Vec<Polyline2> {
    let pl = pl.simplify(1e-12);
    let segs: Vec<Seg> = pl.segs().filter(|s| s.len() > 1e-12).collect();
    if segs.is_empty() {
        return vec![];
    }
    let scale = pl.bbox().diag().max(d.abs());
    let tol = tol.max(scale * 1e-12);
    // Raw offsets; collapsed arcs become None and are bridged by their neighbours' joins.
    let raw: Vec<(usize, Seg)> = segs.iter().enumerate().filter_map(|(i, s)| s.offset(d).map(|o| (i, o))).collect();
    if raw.is_empty() {
        return vec![];
    }
    let n = raw.len();
    let closed = pl.closed;
    let mut out: Vec<Seg> = Vec::new();
    let mut cur: Vec<Seg> = raw.iter().map(|x| x.1).collect();
    let joins = if closed { n } else { n - 1 };
    // Bridges are inserted after each join index.
    let mut bridges: Vec<Vec<Seg>> = vec![Vec::new(); n];
    for k in 0..joins {
        let i = k;
        let j = (k + 1) % n;
        let s1 = cur[i];
        let s2 = cur[j];
        if s1.end().approx_eq(s2.start(), tol) {
            continue;
        }
        // The original vertex between the two segments (end of the segment s1 came from).
        let vtx = segs[raw[i].0].end();
        let t1 = s1.end_tangent();
        let t2 = s2.start_tangent();
        let turn = t1.cross(t2);
        let is_gap = turn * d < 0.0 || (turn.abs() < 1e-12 && t1.dot(t2) < 0.0);
        let c1 = seg_curve(&s1);
        let c2 = seg_curve(&s2);
        if is_gap {
            let mut joined = false;
            if gap == GapType::Extend {
                let hits = intersect_ext(&c1, &c2, true, true, tol);
                // Use the meeting point nearest the original vertex, ahead of s1 and behind s2.
                let best = hits
                    .iter()
                    .filter(|h| h.ta >= 1.0 - 1e-9 && h.tb <= 1e-9)
                    .min_by(|a, b| a.p.dist(vtx).partial_cmp(&b.p.dist(vtx)).unwrap());
                if let Some(h) = best {
                    cur[i] = set_end(&s1, h.p);
                    cur[j] = set_start(&s2, h.p);
                    joined = true;
                }
            }
            if !joined {
                if gap == GapType::Chamfer {
                    bridges[i].push(Seg::Line(Line2::new(s1.end(), s2.start())));
                } else {
                    // Round join centred on the original vertex.
                    let a0 = (s1.end() - vtx).angle();
                    let a1 = (s2.start() - vtx).angle();
                    let sweep = if d > 0.0 { -ccw_sweep(a1, a0) } else { ccw_sweep(a0, a1) };
                    let arc = Arc2 { c: vtx, r: d.abs(), a0, sweep };
                    bridges[i].push(Seg::Arc(arc));
                }
            }
        } else {
            // Overlap: trim both to their intersection nearest the vertex, else bridge
            // through the vertex and let the clipping stage remove what is invalid.
            let hits = super::intersect::intersect(&c1, &c2, tol);
            let best = hits.iter().min_by(|a, b| a.p.dist(vtx).partial_cmp(&b.p.dist(vtx)).unwrap());
            match best {
                Some(h) => {
                    cur[i] = set_end(&s1, h.p);
                    cur[j] = set_start(&s2, h.p);
                }
                None => {
                    bridges[i].push(Seg::Line(Line2::new(s1.end(), vtx)));
                    bridges[i].push(Seg::Line(Line2::new(vtx, s2.start())));
                }
            }
        }
    }
    for i in 0..n {
        out.push(cur[i]);
        out.extend(bridges[i].iter().copied());
    }
    out.retain(|s| s.len() > tol * 0.01);
    if out.is_empty() {
        return vec![];
    }
    let raw_pl = Polyline2::from_segs(&out, closed);
    clip_offset(&pl, &raw_pl, d.abs(), tol)
}

/// Split the raw offset at its self-intersections and keep the pieces at full distance.
fn clip_offset(orig: &Polyline2, raw: &Polyline2, dist: f64, tol: f64) -> Vec<Polyline2> {
    let rc = Curve2::Poly(raw.clone());
    let tmax = rc.t_max();
    let mut cuts: Vec<f64> = Vec::new();
    for h in self_intersect(&rc, tol) {
        cuts.push(h.ta);
        cuts.push(h.tb);
    }
    // The raw offset can also cross the original's end caps for open polylines; nothing to add.
    cuts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    let valid = |piece: &Polyline2| -> bool {
        let c = Curve2::Poly(piece.clone());
        let m = c.t_max();
        if m <= 0.0 {
            return false;
        }
        [0.5, 0.25, 0.75].iter().all(|&f| {
            let q = c.at(m * f);
            orig.closest(q).1.dist(q) >= dist - tol.max(dist * 1e-7)
        })
    };
    if cuts.is_empty() {
        return if valid(raw) { vec![raw.simplify(tol)] } else { vec![] };
    }
    let mut pieces: Vec<Polyline2> = Vec::new();
    if raw.closed {
        for w in cuts.windows(2) {
            pieces.push(raw.sub(w[0], w[1]));
        }
        // The piece across the seam.
        if let Curve2::Poly(p) = rc.sub_wrapping(*cuts.last().unwrap(), cuts[0]) {
            pieces.push(p);
        }
    } else {
        let mut bounds = vec![0.0];
        bounds.extend(cuts.iter().copied().filter(|&t| t > 1e-9 && t < tmax - 1e-9));
        bounds.push(tmax);
        for w in bounds.windows(2) {
            pieces.push(raw.sub(w[0], w[1]));
        }
    }
    let kept: Vec<Polyline2> = pieces.into_iter().filter(|p| p.n_segs() > 0 && valid(p)).collect();
    stitch(kept, tol)
}

/// Join open polylines whose ends meet into longer chains, closing loops.
pub fn stitch(mut pieces: Vec<Polyline2>, tol: f64) -> Vec<Polyline2> {
    let mut out = Vec::new();
    while let Some(mut chain) = pieces.pop() {
        loop {
            let end = chain.end();
            let start = chain.start();
            if let Some(k) = pieces.iter().position(|p| p.start().approx_eq(end, tol * 10.0)) {
                let next = pieces.remove(k);
                append(&mut chain, &next);
            } else if let Some(k) = pieces.iter().position(|p| p.end().approx_eq(start, tol * 10.0)) {
                let mut prev = pieces.remove(k);
                append(&mut prev, &chain);
                chain = prev;
            } else {
                break;
            }
        }
        if !chain.closed && chain.verts.len() > 2 && chain.start().approx_eq(chain.end(), tol * 10.0) {
            chain.verts.pop();
            chain.closed = true;
        }
        out.push(chain.simplify(tol));
    }
    out
}

fn append(a: &mut Polyline2, b: &Polyline2) {
    // a ends where b starts; the last vertex of a takes b's first bulge.
    if let Some(last) = a.verts.last_mut() {
        last.bulge = b.verts[0].bulge;
    }
    a.verts.extend(b.verts.iter().skip(1).copied());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn rectangle_offsets() {
        let r = Polyline2::rect(v2(0.0, 0.0), v2(10.0, 5.0)); // CCW
        // Inwards (left of CCW travel): 8 × 3 rectangle.
        let inner = offset_polyline(&r, 1.0, 1e-9, GapType::Extend);
        assert_eq!(inner.len(), 1);
        assert!((inner[0].area() - 24.0).abs() < 1e-9, "{:?}", inner[0]);
        // Outwards with extended corners: 12 × 7.
        let outer = offset_polyline(&r, -1.0, 1e-9, GapType::Extend);
        assert!((outer[0].area() - 84.0).abs() < 1e-9);
        // Outwards with round corners: 10×5 + perimeter·1 + π.
        let round = offset_polyline(&r, -1.0, 1e-9, GapType::Round);
        assert!((round[0].area() - (50.0 + 30.0 + PI)).abs() < 1e-9, "{}", round[0].area());
        // Inwards past half the height: vanishes.
        assert!(offset_polyline(&r, 2.6, 1e-9, GapType::Extend).is_empty());
    }

    #[test]
    fn offset_distance_property() {
        // Every point of an offset lies at the offset distance from the original.
        let mut rng = Rng::new(5);
        for trial in 0..60 {
            let mut pl = Polyline2::new(true);
            let n = 5 + rng.below(6);
            for k in 0..n {
                let a = 2.0 * PI * k as f64 / n as f64;
                pl.push(Vec2::polar(Vec2::ZERO, rng.range(5.0, 10.0), a), if rng.f64() < 0.3 { rng.range(-0.4, 0.4) } else { 0.0 });
            }
            for &d in &[0.5, 1.5, -0.7, -2.0] {
                for res in offset_polyline(&pl, d, 1e-9, GapType::Round) {
                    let c = Curve2::Poly(res.clone());
                    for i in 0..200 {
                        let q = c.at(c.t_max() * i as f64 / 200.0);
                        let dist = pl.closest(q).1.dist(q);
                        assert!((dist - d.abs()).abs() < 1e-6, "trial {trial} d {d}: dist {dist}");
                    }
                }
            }
        }
    }

    #[test]
    fn concave_offset_removes_loops() {
        // A U: 10×10 with a 4-wide slot from y=3 up; arms and base are 3 thick.
        let u = Polyline2::from_points(&[v2(0.0, 0.0), v2(10.0, 0.0), v2(10.0, 10.0), v2(7.0, 10.0), v2(7.0, 3.0), v2(3.0, 3.0), v2(3.0, 10.0), v2(0.0, 10.0)], true);
        // Mitred inset by 1: x∈[1,9]×y∈[1,9] minus the slot x∈[2,8]×y∈[2,9] → 64 − 42 = 22.
        let res = offset_polyline(&u, 1.0, 1e-9, GapType::Extend);
        assert_eq!(res.len(), 1);
        assert!((res[0].area() - 22.0).abs() < 1e-9, "{}", res[0].area());
        for r in &res {
            let c = Curve2::Poly(r.clone());
            for i in 0..400 {
                let q = c.at(c.t_max() * i as f64 / 400.0);
                let dd = u.closest(q).1.dist(q);
                assert!(dd >= 1.0 - 1e-9 && dd <= 2f64.sqrt() + 1e-9);
            }
        }
        // Round joins keep a quarter disc instead of a unit square at the two slot corners.
        let rr = offset_polyline(&u, 1.0, 1e-9, GapType::Round);
        assert!((rr[0].area() - (22.0 + 2.0 * (1.0 - PI / 4.0))).abs() < 1e-9, "{}", rr[0].area());
        // Inset by 1.6 the 3-thick arms and base vanish.
        assert!(offset_polyline(&u, 1.6, 1e-9, GapType::Extend).is_empty());
        // Outset by 2.5 closes the 4-wide slot mouth? No: the slot is open at the top, so the outset
        // loses the slot's interior and keeps one loop.
        let out = offset_polyline(&u, -2.5, 1e-9, GapType::Round);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn open_polyline_and_arcs() {
        let mut pl = Polyline2::new(false);
        pl.push(v2(0.0, 0.0), 0.0);
        pl.push(v2(10.0, 0.0), 1.0); // semicircle up to (10,10)? bulge 1 from (10,0) to (10,10)
        pl.push(v2(10.0, 10.0), 0.0);
        pl.push(v2(0.0, 10.0), 0.0);
        for d in [1.0, -1.0, 3.0] {
            let res = offset_polyline(&pl, d, 1e-9, GapType::Extend);
            assert!(!res.is_empty());
            for r in &res {
                let c = Curve2::Poly(r.clone());
                for i in 0..300 {
                    let q = c.at(c.t_max() * i as f64 / 300.0);
                    let dd = pl.closest(q).1.dist(q);
                    assert!(dd >= d.abs() - 1e-6, "d={d} got {dd}");
                }
            }
        }
    }

    #[test]
    fn ellipse_offset_within_tolerance() {
        let e = Curve2::Ellipse(super::super::prim::Ellipse2::full(v2(0.0, 0.0), v2(10.0, 0.0), 0.5));
        let o = offset(&e, -1.0, 1e-6);
        assert_eq!(o.len(), 1);
        let c = &o[0];
        for i in 0..500 {
            let q = c.at(c.t_max() * i as f64 / 500.0);
            assert!((e.dist(q) - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn side_detection() {
        let l = Curve2::Line(Line2::new(v2(0.0, 0.0), v2(10.0, 0.0)));
        assert_eq!(side_of(&l, v2(5.0, 1.0)), 1.0);
        assert_eq!(side_of(&l, v2(5.0, -1.0)), -1.0);
        let c = Curve2::Arc(Arc2::circle(v2(0.0, 0.0), 5.0));
        assert_eq!(side_of(&c, v2(1.0, 0.0)), 1.0);
        assert_eq!(side_of(&c, v2(7.0, 0.0)), -1.0);
    }
}
