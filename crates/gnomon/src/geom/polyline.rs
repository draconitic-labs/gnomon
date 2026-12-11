//! Polylines made of line and arc segments (the LWPOLYLINE model: vertices with bulges).

use super::prim::{Arc2, Line2};
use crate::math::*;

/// One segment of a polyline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Line(Line2),
    Arc(Arc2),
}

/// Bulges smaller than this are treated as straight.
pub const BULGE_EPS: f64 = 1e-12;

impl Seg {
    pub fn from_bulge(p0: Vec2, p1: Vec2, bulge: f64) -> Seg {
        if bulge.abs() < BULGE_EPS || p0.approx_eq(p1, 1e-15) {
            Seg::Line(Line2::new(p0, p1))
        } else {
            Seg::Arc(Arc2::from_bulge(p0, p1, bulge))
        }
    }
    pub fn start(&self) -> Vec2 {
        match self {
            Seg::Line(l) => l.a,
            Seg::Arc(a) => a.start(),
        }
    }
    pub fn end(&self) -> Vec2 {
        match self {
            Seg::Line(l) => l.b,
            Seg::Arc(a) => a.end(),
        }
    }
    pub fn at(&self, t: f64) -> Vec2 {
        match self {
            Seg::Line(l) => l.at(t),
            Seg::Arc(a) => a.at(t),
        }
    }
    pub fn deriv(&self, t: f64) -> Vec2 {
        match self {
            Seg::Line(l) => l.dir(),
            Seg::Arc(a) => a.deriv(t),
        }
    }
    pub fn len(&self) -> f64 {
        match self {
            Seg::Line(l) => l.len(),
            Seg::Arc(a) => a.len(),
        }
    }
    pub fn bulge(&self) -> f64 {
        match self {
            Seg::Line(_) => 0.0,
            Seg::Arc(a) => a.bulge(),
        }
    }
    pub fn closest(&self, p: Vec2) -> (f64, Vec2) {
        match self {
            Seg::Line(l) => l.closest(p),
            Seg::Arc(a) => a.closest(p),
        }
    }
    pub fn reversed(&self) -> Seg {
        match self {
            Seg::Line(l) => Seg::Line(l.reversed()),
            Seg::Arc(a) => Seg::Arc(a.reversed()),
        }
    }
    pub fn sub(&self, t0: f64, t1: f64) -> Seg {
        match self {
            Seg::Line(l) => Seg::Line(Line2::new(l.at(t0), l.at(t1))),
            Seg::Arc(a) => Seg::Arc(a.sub(t0, t1)),
        }
    }
    pub fn bbox(&self) -> Bbox2 {
        match self {
            Seg::Line(l) => Bbox2::new(l.a, l.b),
            Seg::Arc(a) => a.bbox(),
        }
    }
    /// Contribution to the signed enclosed area: the trapezoid/chord term plus the arc's segment.
    pub fn area_term(&self) -> f64 {
        let chord = 0.5 * self.start().cross(self.end());
        match self {
            Seg::Line(_) => chord,
            Seg::Arc(a) => chord + a.segment_area(),
        }
    }
    /// Offset to the left of travel by `d`; `None` if an arc collapses.
    pub fn offset(&self, d: f64) -> Option<Seg> {
        match self {
            Seg::Line(l) => Some(Seg::Line(l.offset(d))),
            Seg::Arc(a) => a.offset(d).map(Seg::Arc),
        }
    }
    pub fn transform(&self, x: &Xform2) -> Option<Seg> {
        match self {
            Seg::Line(l) => Some(Seg::Line(l.transform(x))),
            Seg::Arc(a) => a.transform(x).map(Seg::Arc),
        }
    }
    /// Unit tangent at the start and at the end.
    pub fn start_tangent(&self) -> Vec2 {
        self.deriv(0.0).norm()
    }
    pub fn end_tangent(&self) -> Vec2 {
        self.deriv(1.0).norm()
    }
    /// Points along the segment within chord tolerance `tol` (including both ends).
    pub fn flatten(&self, tol: f64, out: &mut Vec<Vec2>) {
        match self {
            Seg::Line(l) => {
                if out.last().is_none_or(|q| !q.approx_eq(l.a, 0.0)) {
                    out.push(l.a);
                }
                out.push(l.b);
            }
            Seg::Arc(a) => {
                let n = arc_segments(a.r, a.sweep.abs(), tol);
                if out.last().is_none_or(|q| !q.approx_eq(a.start(), 0.0)) {
                    out.push(a.start());
                }
                for i in 1..=n {
                    out.push(a.at(i as f64 / n as f64));
                }
            }
        }
    }
}

/// Number of chords approximating an arc within sagitta tolerance `tol`.
pub fn arc_segments(r: f64, sweep: f64, tol: f64) -> usize {
    if r <= tol {
        return 1;
    }
    let step = 2.0 * (1.0 - tol / r).clamp(-1.0, 1.0).acos();
    if step <= 0.0 {
        return 1024;
    }
    ((sweep / step).ceil() as usize).clamp(1, 4096)
}

/// A polyline vertex: its position and the bulge of the segment that starts here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PVert {
    pub p: Vec2,
    pub bulge: f64,
}

/// A connected chain of line and arc segments.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Polyline2 {
    pub verts: Vec<PVert>,
    pub closed: bool,
}

impl Polyline2 {
    pub fn new(closed: bool) -> Polyline2 {
        Polyline2 { verts: Vec::new(), closed }
    }
    pub fn from_points(pts: &[Vec2], closed: bool) -> Polyline2 {
        Polyline2 { verts: pts.iter().map(|&p| PVert { p, bulge: 0.0 }).collect(), closed }
    }
    /// Build from segments that join end to start.
    pub fn from_segs(segs: &[Seg], closed: bool) -> Polyline2 {
        let mut pl = Polyline2::new(closed);
        for s in segs {
            pl.verts.push(PVert { p: s.start(), bulge: s.bulge() });
        }
        if !closed {
            if let Some(s) = segs.last() {
                pl.verts.push(PVert { p: s.end(), bulge: 0.0 });
            }
        }
        pl
    }
    pub fn rect(a: Vec2, b: Vec2) -> Polyline2 {
        Polyline2::from_points(&[a, v2(b.x, a.y), b, v2(a.x, b.y)], true)
    }
    pub fn push(&mut self, p: Vec2, bulge: f64) {
        self.verts.push(PVert { p, bulge });
    }
    pub fn n_segs(&self) -> usize {
        let n = self.verts.len();
        if n < 2 {
            0
        } else if self.closed {
            n
        } else {
            n - 1
        }
    }
    pub fn seg(&self, i: usize) -> Seg {
        let n = self.verts.len();
        let a = self.verts[i];
        let b = self.verts[(i + 1) % n];
        Seg::from_bulge(a.p, b.p, a.bulge)
    }
    pub fn segs(&self) -> impl Iterator<Item = Seg> + '_ {
        (0..self.n_segs()).map(|i| self.seg(i))
    }
    pub fn start(&self) -> Vec2 {
        self.verts[0].p
    }
    pub fn end(&self) -> Vec2 {
        if self.closed { self.verts[0].p } else { self.verts[self.verts.len() - 1].p }
    }
    fn locate(&self, t: f64) -> (usize, f64) {
        let n = self.n_segs();
        if n == 0 {
            return (0, 0.0);
        }
        let t = t.clamp(0.0, n as f64);
        let i = (t.floor() as usize).min(n - 1);
        (i, t - i as f64)
    }
    pub fn at(&self, t: f64) -> Vec2 {
        if self.n_segs() == 0 {
            return self.verts.first().map(|v| v.p).unwrap_or_default();
        }
        let (i, u) = self.locate(t);
        self.seg(i).at(u)
    }
    pub fn deriv(&self, t: f64) -> Vec2 {
        let (i, u) = self.locate(t);
        self.seg(i).deriv(u)
    }
    pub fn len(&self) -> f64 {
        self.segs().map(|s| s.len()).sum()
    }
    /// Signed area enclosed (positive counter-clockwise); open polylines are treated as closed.
    pub fn area(&self) -> f64 {
        let n = self.verts.len();
        if n < 2 {
            return 0.0;
        }
        let mut s: f64 = self.segs().map(|s| s.area_term()).sum();
        if !self.closed {
            s += 0.5 * self.verts[n - 1].p.cross(self.verts[0].p);
        }
        s
    }
    pub fn bbox(&self) -> Bbox2 {
        let mut b = Bbox2::from_points(self.verts.iter().map(|v| v.p));
        for s in self.segs() {
            if let Seg::Arc(_) = s {
                b = b.union(&s.bbox());
            }
        }
        b
    }
    pub fn closest(&self, p: Vec2) -> (f64, Vec2) {
        let mut best = (0.0, self.verts.first().map(|v| v.p).unwrap_or_default(), f64::INFINITY);
        for (i, s) in self.segs().enumerate() {
            let (u, q) = s.closest(p);
            let d = q.dist2(p);
            if d < best.2 {
                best = (i as f64 + u, q, d);
            }
        }
        (best.0, best.1)
    }
    pub fn reversed(&self) -> Polyline2 {
        let n = self.verts.len();
        let mut out = Polyline2::new(self.closed);
        if n == 0 {
            return out;
        }
        if self.closed {
            // Keep vertex 0 first: v0, v(n-1), ..., v1 with bulges negated from the segment ending there.
            out.push(self.verts[0].p, -self.verts[n - 1].bulge);
            for i in (1..n).rev() {
                out.push(self.verts[i].p, -self.verts[i - 1].bulge);
            }
        } else {
            for i in (0..n).rev() {
                let b = if i > 0 { -self.verts[i - 1].bulge } else { 0.0 };
                out.push(self.verts[i].p, b);
            }
        }
        out
    }
    /// The piece between parameters `t0 < t1` as an open polyline.
    pub fn sub(&self, t0: f64, t1: f64) -> Polyline2 {
        let (i0, u0) = self.locate(t0);
        let (i1, u1) = self.locate(t1);
        let mut segs = Vec::new();
        if i0 == i1 {
            segs.push(self.seg(i0).sub(u0, u1));
        } else {
            segs.push(self.seg(i0).sub(u0, 1.0));
            for i in i0 + 1..i1 {
                segs.push(self.seg(i));
            }
            if u1 > 0.0 {
                segs.push(self.seg(i1).sub(0.0, u1));
            }
        }
        segs.retain(|s| s.len() > 1e-12);
        Polyline2::from_segs(&segs, false)
    }
    pub fn transform(&self, x: &Xform2) -> Option<Polyline2> {
        if !x.is_similarity(1e-9) {
            // Pure-line polylines map fine under any affine transform.
            if self.verts.iter().any(|v| v.bulge.abs() > BULGE_EPS) {
                return None;
            }
        }
        let flip = x.is_mirroring();
        Some(Polyline2 {
            verts: self.verts.iter().map(|v| PVert { p: x.apply(v.p), bulge: if flip { -v.bulge } else { v.bulge } }).collect(),
            closed: self.closed,
        })
    }
    /// Winding number of the closed polyline around `p` (exact for arcs).
    ///
    /// The count is the winding of the chord polygon plus ±1 for each arc whose
    /// circular segment (between chord and arc) holds `p`. A point lying exactly on
    /// an arc's chord is off the true boundary, so it is nudged off the chord first.
    pub fn winding(&self, p: Vec2) -> i32 {
        let n = self.verts.len();
        if n < 2 {
            return 0;
        }
        let on_chord = self.segs().any(|s| {
            if let Seg::Arc(a) = s {
                let (s0, s1) = (a.start(), a.end());
                orient2d(s0, s1, p) == 0.0 && (p - s0).dot(s1 - s0) > 0.0 && (p - s1).dot(s0 - s1) > 0.0
            } else {
                false
            }
        });
        if on_chord {
            let scale = self.bbox().diag().max(1e-300);
            for k in 1..8 {
                let q = p + v2(0.618_033_988_749_894_8, 0.414_213_562_373_095_1) * (scale * 1e-9 * k as f64);
                if !self.segs().any(|s| matches!(s, Seg::Arc(a) if orient2d(a.start(), a.end(), q) == 0.0)) {
                    return self.winding(q);
                }
            }
        }
        let chords: Vec<Vec2> = self.verts.iter().map(|v| v.p).collect();
        let mut w = winding_number(&chords, p);
        for s in self.segs() {
            if let Seg::Arc(a) = s {
                let inside_circle = p.dist2(a.c) < a.r * a.r;
                if !inside_circle {
                    continue;
                }
                let o = orient2d(a.start(), a.end(), p);
                if a.sweep > 0.0 && o < 0.0 {
                    w += 1;
                } else if a.sweep < 0.0 && o > 0.0 {
                    w -= 1;
                }
            }
        }
        w
    }
    pub fn contains(&self, p: Vec2) -> bool {
        self.winding(p) != 0
    }
    /// Points within chord tolerance `tol`.
    pub fn flatten(&self, tol: f64) -> Vec<Vec2> {
        let mut out = Vec::new();
        for s in self.segs() {
            s.flatten(tol, &mut out);
        }
        if self.closed && out.len() > 1 && out[0].approx_eq(*out.last().unwrap(), 1e-12) {
            out.pop();
        }
        if out.is_empty() {
            out.extend(self.verts.iter().map(|v| v.p));
        }
        out
    }
    /// Remove zero-length segments and merge collinear line segments.
    pub fn simplify(&self, tol: f64) -> Polyline2 {
        let mut v: Vec<PVert> = Vec::new();
        for pv in &self.verts {
            if let Some(last) = v.last() {
                if last.p.approx_eq(pv.p, tol) {
                    // Keep the bulge of the later segment.
                    let l = v.len() - 1;
                    v[l].bulge = pv.bulge;
                    continue;
                }
            }
            v.push(*pv);
        }
        if self.closed && v.len() > 1 && v[0].p.approx_eq(v[v.len() - 1].p, tol) {
            v.pop();
        }
        // Collinear merge for straight runs.
        let mut i = 0;
        while v.len() > 2 && i < v.len() {
            let n = v.len();
            if !self.closed && (i == 0 || i == n - 1) {
                i += 1;
                continue;
            }
            let prev = (i + n - 1) % n;
            let next = (i + 1) % n;
            if v[prev].bulge.abs() < BULGE_EPS && v[i].bulge.abs() < BULGE_EPS {
                let l = Line2::new(v[prev].p, v[next].p);
                let d = l.dir();
                if l.side_dist(v[i].p).abs() <= tol && (v[i].p - v[prev].p).dot(d) > 0.0 && (v[next].p - v[i].p).dot(d) > 0.0 {
                    v.remove(i);
                    continue;
                }
            }
            i += 1;
        }
        Polyline2 { verts: v, closed: self.closed }
    }
    pub fn is_ccw(&self) -> bool {
        self.area() > 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn bulge_semicircle() {
        let s = Seg::from_bulge(v2(-1.0, 0.0), v2(1.0, 0.0), 1.0);
        let Seg::Arc(a) = s else { panic!() };
        assert!(a.c.approx_eq(Vec2::ZERO, 1e-12));
        assert!((a.r - 1.0).abs() < 1e-12);
        assert!(a.mid().approx_eq(v2(0.0, -1.0), 1e-12));
        assert!((a.bulge() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn area_of_slot() {
        // Stadium: 2×2 square with semicircular ends of radius 1 → 4 + π.
        let mut pl = Polyline2::new(true);
        pl.push(v2(0.0, -1.0), 0.0);
        pl.push(v2(2.0, -1.0), 1.0);
        pl.push(v2(2.0, 1.0), 0.0);
        pl.push(v2(0.0, 1.0), 1.0);
        assert!((pl.area() - (4.0 + PI)).abs() < 1e-12);
        assert!((pl.len() - (4.0 + 2.0 * PI)).abs() < 1e-12);
        assert!((pl.reversed().area() + (4.0 + PI)).abs() < 1e-12);
        assert_eq!(pl.winding(v2(-0.5, 0.0)), 1);
        assert_eq!(pl.winding(v2(2.9, 0.0)), 1);
        assert_eq!(pl.winding(v2(3.1, 0.0)), 0);
        assert_eq!(pl.winding(v2(-0.9, 0.9)), 0);
        let b = pl.bbox();
        assert!(b.min.approx_eq(v2(-1.0, -1.0), 1e-12) && b.max.approx_eq(v2(3.0, 1.0), 1e-12));
    }

    #[test]
    fn winding_matches_flattened() {
        let mut rng = Rng::new(3);
        for _ in 0..200 {
            let mut pl = Polyline2::new(true);
            let n = 3 + rng.below(5);
            for k in 0..n {
                let a = 2.0 * PI * k as f64 / n as f64;
                let r = rng.range(2.0, 4.0);
                pl.push(Vec2::polar(Vec2::ZERO, r, a), rng.range(-0.6, 0.6));
            }
            let flat = pl.flatten(1e-5);
            for _ in 0..50 {
                let p = rng.point2(-6.0, 6.0);
                // Skip points too close to the boundary for the flattened comparison.
                let (_, q) = pl.closest(p);
                if q.dist(p) < 1e-3 {
                    continue;
                }
                assert_eq!(pl.winding(p), winding_number(&flat, p));
            }
            let fa = polygon_area(&flat);
            assert!((pl.area() - fa).abs() < 1e-3 * pl.area().abs().max(1.0));
        }
    }
}
