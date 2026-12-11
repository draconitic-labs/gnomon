//! Curve–curve intersection.
//!
//! Lines, circular arcs and line–ellipse pairs are solved in closed form.
//! Every other pair (ellipse–circle, ellipse–ellipse, anything with a spline)
//! goes through a numerical path: both curves are flattened, crossing and
//! near-touching chord pairs seed Newton iteration on the true curves, and the
//! converged roots are filtered and de-duplicated.

use super::curve::Curve2;
use super::nurbs::Nurbs2;
use super::polyline::Seg;
use super::prim::{Arc2, Ellipse2, Line2};
use crate::math::*;
use std::f64::consts::TAU;

/// An intersection point with its parameter on each curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub p: Vec2,
    pub ta: f64,
    pub tb: f64,
}

/// A primitive piece of a curve with the affine map from its local parameter to the parent's.
#[derive(Clone, Debug)]
enum Piece<'a> {
    Line(Line2),
    Arc(Arc2),
    Ellipse(Ellipse2),
    Spline(&'a Nurbs2),
}

struct Mapped<'a> {
    piece: Piece<'a>,
    t0: f64,
    scale: f64,
}

fn pieces(c: &Curve2) -> Vec<Mapped<'_>> {
    match c {
        Curve2::Line(l) => vec![Mapped { piece: Piece::Line(*l), t0: 0.0, scale: 1.0 }],
        Curve2::Arc(a) => vec![Mapped { piece: Piece::Arc(*a), t0: 0.0, scale: 1.0 }],
        Curve2::Ellipse(e) => vec![Mapped { piece: Piece::Ellipse(*e), t0: 0.0, scale: 1.0 }],
        Curve2::Spline(s) => vec![Mapped { piece: Piece::Spline(s), t0: 0.0, scale: 1.0 }],
        Curve2::Poly(p) => p
            .segs()
            .enumerate()
            .filter(|(_, s)| s.len() > 0.0)
            .map(|(i, s)| Mapped {
                piece: match s {
                    Seg::Line(l) => Piece::Line(l),
                    Seg::Arc(a) => Piece::Arc(a),
                },
                t0: i as f64,
                scale: 1.0,
            })
            .collect(),
    }
}

impl Piece<'_> {
    fn at(&self, t: f64) -> Vec2 {
        match self {
            Piece::Line(l) => l.at(t),
            Piece::Arc(a) => a.at(t),
            Piece::Ellipse(e) => e.at(t),
            Piece::Spline(s) => s.at(t),
        }
    }
    fn deriv(&self, t: f64) -> Vec2 {
        match self {
            Piece::Line(l) => l.dir(),
            Piece::Arc(a) => a.deriv(t),
            Piece::Ellipse(e) => e.deriv(t),
            Piece::Spline(s) => s.deriv(t),
        }
    }
    fn len(&self) -> f64 {
        match self {
            Piece::Line(l) => l.len(),
            Piece::Arc(a) => a.len(),
            Piece::Ellipse(e) => e.len(),
            Piece::Spline(s) => s.len(),
        }
    }
    fn bbox(&self) -> Bbox2 {
        match self {
            Piece::Line(l) => Bbox2::new(l.a, l.b),
            Piece::Arc(a) => a.bbox(),
            Piece::Ellipse(e) => e.bbox(),
            Piece::Spline(s) => s.ctrl_bbox(),
        }
    }
    /// The parameter range considered, honouring extension.
    fn range(&self, ext: bool) -> (f64, f64) {
        if !ext {
            return (0.0, 1.0);
        }
        match self {
            Piece::Line(_) => (f64::NEG_INFINITY, f64::INFINITY),
            Piece::Arc(a) => {
                let period = TAU / a.sweep.abs();
                // Full circle: the parameter wraps; measure from the start.
                (-(period - 1.0) / 2.0, 1.0 + (period - 1.0) / 2.0)
            }
            Piece::Ellipse(e) => {
                let period = TAU / e.sweep.abs();
                (-(period - 1.0) / 2.0, 1.0 + (period - 1.0) / 2.0)
            }
            Piece::Spline(_) => (0.0, 1.0),
        }
    }
    fn flatten(&self, tol: f64) -> Vec<(f64, Vec2)> {
        match self {
            Piece::Line(l) => vec![(0.0, l.a), (1.0, l.b)],
            Piece::Arc(a) => Curve2::Arc(*a).flatten_params(tol),
            Piece::Ellipse(e) => Curve2::Ellipse(*e).flatten_params(tol),
            Piece::Spline(s) => s.flatten_params(tol),
        }
    }
}

fn in_range(t: f64, r: (f64, f64), slack: f64) -> bool {
    t >= r.0 - slack && t <= r.1 + slack
}

/// Wrap a parameter of an extended arc/ellipse into the considered range.
/// The parameter period of a piece that closes on itself (a full circle or ellipse).
fn closed_period(p: &Piece) -> Option<f64> {
    match p {
        Piece::Arc(a) if a.sweep.abs() >= TAU - 1e-12 => Some(1.0),
        Piece::Ellipse(e) if e.sweep.abs() >= TAU - 1e-12 => Some(1.0),
        _ => None,
    }
}

/// Shortest parameter difference, cyclic when the piece is closed.
fn cyc(d: f64, period: Option<f64>) -> f64 {
    match period {
        Some(p) => d - (d / p).round() * p,
        None => d,
    }
}

fn wrap01(t: f64, period: Option<f64>) -> f64 {
    match period {
        Some(p) => t.rem_euclid(p),
        None => t,
    }
}

fn wrap_param(t: f64, piece: &Piece, ext: bool) -> f64 {
    let period = match piece {
        Piece::Arc(a) => TAU / a.sweep.abs(),
        Piece::Ellipse(e) => TAU / e.sweep.abs(),
        _ => return t,
    };
    if !ext {
        return t;
    }
    let (lo, _) = piece.range(true);
    lo + (t - lo).rem_euclid(period)
}

fn line_line(a: &Line2, b: &Line2, tol: f64) -> Vec<(f64, f64)> {
    let da = a.dir();
    let db = b.dir();
    let den = da.cross(db);
    let w = b.a - a.a;
    let scale = da.len() * db.len();
    if den.abs() > 1e-12 * scale {
        let s = w.cross(db) / den;
        let t = w.cross(da) / den;
        return vec![(s, t)];
    }
    // Parallel: report the ends of a collinear overlap.
    if a.side_dist(b.a).abs() > tol {
        return vec![];
    }
    let mut out = Vec::new();
    let la2 = da.len2().max(1e-300);
    let lb2 = db.len2().max(1e-300);
    for (p, tb) in [(b.a, 0.0), (b.b, 1.0)] {
        let s = (p - a.a).dot(da) / la2;
        out.push((s, tb));
    }
    for (p, ta) in [(a.a, 0.0), (a.b, 1.0)] {
        let t = (p - b.a).dot(db) / lb2;
        out.push((ta, t));
    }
    out
}

/// Line parameters where the infinite line meets the circle.
fn line_circle_params(l: &Line2, c: Vec2, r: f64, tol: f64) -> Vec<f64> {
    let d = l.dir();
    let f = l.a - c;
    let a = d.len2();
    if a == 0.0 {
        return vec![];
    }
    // Distance from centre to line decides tangency robustly.
    let t_closest = -f.dot(d) / a;
    let foot = l.a + d * t_closest;
    let h = foot.dist(c);
    if h > r + tol {
        return vec![];
    }
    if (h - r).abs() <= tol {
        return vec![t_closest];
    }
    let half = (r * r - h * h).max(0.0).sqrt() / a.sqrt();
    vec![t_closest - half, t_closest + half]
}

fn line_arc(l: &Line2, a: &Arc2, tol: f64) -> Vec<(f64, f64)> {
    line_circle_params(l, a.c, a.r, tol)
        .into_iter()
        .map(|s| {
            let p = l.at(s);
            (s, a.param_near((p - a.c).angle()))
        })
        .collect()
}

fn arc_arc(a: &Arc2, b: &Arc2, tol: f64) -> Vec<(f64, f64)> {
    let d = a.c.dist(b.c);
    if d < tol && (a.r - b.r).abs() < tol {
        // Same circle: report each arc's ends that lie on the other.
        let mut out = Vec::new();
        for t in [0.0, 1.0] {
            let p = a.at(t);
            out.push((t, b.param_near((p - b.c).angle())));
            let q = b.at(t);
            out.push((a.param_near((q - a.c).angle()), t));
        }
        return out;
    }
    if d > a.r + b.r + tol || d < (a.r - b.r).abs() - tol || d < 1e-300 {
        return vec![];
    }
    let u = (b.c - a.c) / d;
    let x = (d * d + a.r * a.r - b.r * b.r) / (2.0 * d);
    let h2 = a.r * a.r - x * x;
    let tangent = (d - (a.r + b.r)).abs() <= tol || (d - (a.r - b.r).abs()).abs() <= tol;
    let pts = if tangent || h2 <= 0.0 {
        vec![a.c + u * x.clamp(-a.r, a.r)]
    } else {
        let h = h2.sqrt();
        vec![a.c + u * x + u.perp() * h, a.c + u * x - u.perp() * h]
    };
    pts.into_iter().map(|p| (a.param_near((p - a.c).angle()), b.param_near((p - b.c).angle()))).collect()
}

fn line_ellipse(l: &Line2, e: &Ellipse2, tol: f64) -> Vec<(f64, f64)> {
    let Some(inv) = e.frame().inverse() else { return vec![] };
    // Affine maps preserve the line parameter, so solve against the unit circle.
    let ll = l.transform(&inv);
    let tol_u = tol / e.b().max(1e-300);
    line_circle_params(&ll, Vec2::ZERO, 1.0, tol_u)
        .into_iter()
        .map(|s| {
            let q = ll.at(s);
            (s, e.param_near(q.angle()))
        })
        .collect()
}

/// Newton iteration on A(u) = B(v) from a seed, with a damped least-squares fallback near tangency.
fn refine(a: &Piece, b: &Piece, mut u: f64, mut v: f64, ra: (f64, f64), rb: (f64, f64)) -> Option<(f64, f64, f64)> {
    let clamp = |x: f64, r: (f64, f64)| x.clamp(r.0.max(-1e6), r.1.min(1e6));
    let mut best = (u, v, a.at(u).dist(b.at(v)));
    for _ in 0..60 {
        let f = a.at(u) - b.at(v);
        let da = a.deriv(u);
        let db = b.deriv(v);
        // Solve [da, -db] [du dv]^T = -f, Levenberg–Marquardt damped.
        let j11 = da.dot(da);
        let j12 = -da.dot(db);
        let j22 = db.dot(db);
        let g1 = da.dot(f);
        let g2 = -db.dot(f);
        let lambda = 1e-12 * (j11 + j22);
        let det = (j11 + lambda) * (j22 + lambda) - j12 * j12;
        if det.abs() < 1e-300 {
            break;
        }
        let du = -((j22 + lambda) * g1 - j12 * g2) / det;
        let dv = -((j11 + lambda) * g2 - j12 * g1) / det;
        let nu = clamp(u + du, ra);
        let nv = clamp(v + dv, rb);
        let nd = a.at(nu).dist(b.at(nv));
        if nd < best.2 {
            best = (nu, nv, nd);
        }
        if (nu - u).abs() < 1e-16 && (nv - v).abs() < 1e-16 {
            break;
        }
        u = nu;
        v = nv;
    }
    Some(best)
}

/// The copy of a piece to flatten in the numeric path, and the parameter interval of the
/// original that the copy's [0, 1] covers.
fn flatten_copy<'a>(p: &Piece<'a>, ext: bool, other: &Bbox2) -> (Piece<'a>, f64, f64) {
    if !ext {
        return (p.clone(), 0.0, 1.0);
    }
    match p {
        Piece::Line(l) => {
            // Cover the other piece's box, with margin.
            let corners = [other.min, other.max, v2(other.min.x, other.max.y), v2(other.max.x, other.min.y)];
            let mut lo: f64 = 0.0;
            let mut hi: f64 = 1.0;
            for c in corners {
                let t = l.project(c);
                lo = lo.min(t);
                hi = hi.max(t);
            }
            let m = 0.1 * (hi - lo);
            let (lo, hi) = (lo - m, hi + m);
            (Piece::Line(Line2::new(l.at(lo), l.at(hi))), lo, hi)
        }
        Piece::Arc(a) => {
            let (lo, hi) = p.range(true);
            (Piece::Arc(a.sub(lo, hi)), lo, hi)
        }
        Piece::Ellipse(e) => {
            let (lo, hi) = p.range(true);
            (Piece::Ellipse(e.sub(lo, hi)), lo, hi)
        }
        Piece::Spline(_) => (p.clone(), 0.0, 1.0),
    }
}

fn numeric(a: &Piece, b: &Piece, ext_a: bool, ext_b: bool, tol: f64) -> Vec<(f64, f64)> {
    let (ea, lo_a, hi_a) = flatten_copy(a, ext_a, &b.bbox());
    let (eb, lo_b, hi_b) = flatten_copy(b, ext_b, &a.bbox());
    let map_a = |t: f64| lo_a + t * (hi_a - lo_a);
    let map_b = |t: f64| lo_b + t * (hi_b - lo_b);
    let size = ea.bbox().union(&eb.bbox()).diag().max(1e-9);
    let ftol = size * 1e-3;
    let fa = ea.flatten(ftol);
    let fb = eb.flatten(ftol);
    let mut seeds: Vec<(f64, f64)> = Vec::new();
    let near = 3.0 * ftol;
    for wa in fa.windows(2) {
        let ba = Bbox2::new(wa[0].1, wa[1].1).expand(near);
        for wb in fb.windows(2) {
            let bb = Bbox2::new(wb[0].1, wb[1].1);
            if !ba.overlaps(&bb) {
                continue;
            }
            let la = Line2::new(wa[0].1, wa[1].1);
            let lb = Line2::new(wb[0].1, wb[1].1);
            let mut cand = None;
            if let Some(&(s, t)) = line_line(&la, &lb, 0.0).first() {
                if (-0.05..=1.05).contains(&s) && (-0.05..=1.05).contains(&t) {
                    cand = Some((s.clamp(0.0, 1.0), t.clamp(0.0, 1.0)));
                }
            }
            if cand.is_none() {
                // Near-touch: closest approach of the two chords.
                let opts = [(0.0, lb.closest(la.a)), (1.0, lb.closest(la.b))];
                for (s, (t, q)) in opts {
                    if la.at(s).dist(q) < near {
                        cand = Some((s, t));
                    }
                }
                for (t, p) in [(0.0, lb.a), (1.0, lb.b)] {
                    let (s, q) = la.closest(p);
                    if q.dist(p) < near {
                        cand = Some((s, t));
                    }
                }
            }
            if let Some((s, t)) = cand {
                let u = wa[0].0 + (wa[1].0 - wa[0].0) * s;
                let v = wb[0].0 + (wb[1].0 - wb[0].0) * t;
                seeds.push((map_a(u), map_b(v)));
            }
        }
    }
    let mut out: Vec<(f64, f64)> = Vec::new();
    // Near a tangency every point within a band about √(2·tol·R) wide meets the tolerance;
    // solutions that close together, with parallel tangents, are one touching point.
    let band = 2.0 * (tol.max(size * 1e-12) * size).sqrt();
    for (u, v) in seeds {
        if let Some((u, v, d)) = refine(a, b, u, v, (lo_a, hi_a), (lo_b, hi_b)) {
            if d <= tol.max(size * 1e-12) {
                let p = a.at(u);
                let tangent = a.deriv(u).norm().cross(b.deriv(v).norm()).abs() < 1e-3;
                if out.iter().any(|&(uu, _)| a.at(uu).dist(p) <= tol.max(size * 1e-10)) {
                    continue;
                }
                // Parameters must also be close (across the seam of a closed curve, cyclically).
                let (pa, pb) = (closed_period(a), closed_period(b));
                let band_mate = out.iter_mut().find(|(uu, vv)| {
                    tangent && cyc(u - *uu, pa).abs() < 0.05 && cyc(v - *vv, pb).abs() < 0.05 && a.at(*uu).dist(p) <= band && a.deriv(*uu).norm().cross(b.deriv(*vv).norm()).abs() < 1e-3
                });
                match band_mate {
                    // Keep the midpoint of the touching band.
                    Some(prev) => *prev = (wrap01(prev.0 + 0.5 * cyc(u - prev.0, pa), pa), wrap01(prev.1 + 0.5 * cyc(v - prev.1, pb), pb)),
                    None => out.push((u, v)),
                }
            }
        }
    }
    out
}

fn pair(a: &Piece, b: &Piece, ext_a: bool, ext_b: bool, tol: f64) -> Vec<(f64, f64)> {
    let raw = match (a, b) {
        (Piece::Line(x), Piece::Line(y)) => line_line(x, y, tol),
        (Piece::Line(x), Piece::Arc(y)) => line_arc(x, y, tol),
        (Piece::Arc(x), Piece::Line(y)) => line_arc(y, x, tol).into_iter().map(|(s, t)| (t, s)).collect(),
        (Piece::Arc(x), Piece::Arc(y)) => arc_arc(x, y, tol),
        (Piece::Line(x), Piece::Ellipse(y)) => line_ellipse(x, y, tol),
        (Piece::Ellipse(x), Piece::Line(y)) => line_ellipse(y, x, tol).into_iter().map(|(s, t)| (t, s)).collect(),
        _ => numeric(a, b, ext_a, ext_b, tol),
    };
    let ra = a.range(ext_a);
    let rb = b.range(ext_b);
    let sa = tol / a.len().max(1e-300);
    let sb = tol / b.len().max(1e-300);
    raw.into_iter()
        .map(|(u, v)| (wrap_param(u, a, ext_a), wrap_param(v, b, ext_b)))
        .filter(|&(u, v)| in_range(u, ra, sa) && in_range(v, rb, sb))
        .map(|(u, v)| {
            let cl = |t: f64, r: (f64, f64)| if r.0.is_finite() { t.clamp(r.0, r.1) } else { t };
            (cl(u, ra), cl(v, rb))
        })
        .collect()
}

/// Intersections of two curves within their extents.
pub fn intersect(a: &Curve2, b: &Curve2, tol: f64) -> Vec<Hit> {
    intersect_ext(a, b, false, false, tol)
}

/// Intersections where `ext_a`/`ext_b` extend lines to infinity and arcs/ellipses to full turns.
/// (Extension applies to single lines, arcs and ellipses; polylines and splines are not extended.)
pub fn intersect_ext(a: &Curve2, b: &Curve2, ext_a: bool, ext_b: bool, tol: f64) -> Vec<Hit> {
    let pa = pieces(a);
    let pb = pieces(b);
    let ext_a = ext_a && pa.len() == 1;
    let ext_b = ext_b && pb.len() == 1;
    let mut hits: Vec<Hit> = Vec::new();
    for ma in &pa {
        let ba = if ext_a { Bbox2::EMPTY } else { ma.piece.bbox().expand(tol) };
        for mb in &pb {
            if !ext_a && !ext_b && !ba.overlaps(&mb.piece.bbox().expand(tol)) {
                continue;
            }
            for (u, v) in pair(&ma.piece, &mb.piece, ext_a, ext_b, tol) {
                let p = ma.piece.at(u);
                let h = Hit { p, ta: ma.t0 + u * ma.scale, tb: mb.t0 + v * mb.scale };
                if !hits.iter().any(|q| q.p.dist(p) <= tol.max(1e-12)) {
                    hits.push(h);
                }
            }
        }
    }
    hits.sort_by(|x, y| x.ta.partial_cmp(&y.ta).unwrap());
    hits
}

/// Points where a polyline or spline crosses itself (shared vertices of adjacent segments excluded).
pub fn self_intersect(c: &Curve2, tol: f64) -> Vec<Hit> {
    let ps = pieces(c);
    let mut hits: Vec<Hit> = Vec::new();
    let n = ps.len();
    let closed = c.is_closed();
    for i in 0..n {
        for j in i + 1..n {
            let adjacent = j == i + 1 || (closed && i == 0 && j == n - 1);
            let found = pair(&ps[i].piece, &ps[j].piece, false, false, tol);
            for (u, v) in found {
                let ta = ps[i].t0 + u;
                let tb = ps[j].t0 + v;
                if adjacent {
                    let shared = if j == i + 1 { ps[i].piece.at(1.0) } else { ps[i].piece.at(0.0) };
                    if ps[i].piece.at(u).dist(shared) <= tol * 10.0 {
                        continue;
                    }
                }
                let p = ps[i].piece.at(u);
                if !hits.iter().any(|q| q.p.dist(p) <= tol) {
                    hits.push(Hit { p, ta, tb });
                }
            }
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::polyline::Polyline2;

    fn check_on_both(a: &Curve2, b: &Curve2, hits: &[Hit], tol: f64) {
        for h in hits {
            assert!(a.at(h.ta).dist(h.p) < tol, "ta {h:?}");
            assert!(b.at(h.tb).dist(h.p) < tol, "tb {h:?}");
        }
    }

    #[test]
    fn line_line_cross_and_parallel() {
        let a = Curve2::Line(Line2::new(v2(0.0, 0.0), v2(10.0, 10.0)));
        let b = Curve2::Line(Line2::new(v2(0.0, 10.0), v2(10.0, 0.0)));
        let h = intersect(&a, &b, 1e-9);
        assert_eq!(h.len(), 1);
        assert!(h[0].p.approx_eq(v2(5.0, 5.0), 1e-12));
        let c = Curve2::Line(Line2::new(v2(0.0, 1.0), v2(10.0, 11.0)));
        assert!(intersect(&a, &c, 1e-9).is_empty());
        // Extended: segments that do not touch but whose lines cross.
        let d = Curve2::Line(Line2::new(v2(20.0, 0.0), v2(30.0, -10.0)));
        assert!(intersect(&a, &d, 1e-9).is_empty());
        let e = intersect_ext(&a, &d, true, true, 1e-9);
        assert_eq!(e.len(), 1);
        assert!(e[0].p.approx_eq(v2(10.0, 10.0), 1e-9));
    }

    #[test]
    fn circle_circle_and_tangency() {
        let a = Curve2::Arc(Arc2::circle(v2(0.0, 0.0), 5.0));
        let b = Curve2::Arc(Arc2::circle(v2(8.0, 0.0), 5.0));
        let h = intersect(&a, &b, 1e-9);
        assert_eq!(h.len(), 2);
        for q in &h {
            assert!((q.p.x - 4.0).abs() < 1e-12 && (q.p.y.abs() - 3.0).abs() < 1e-12);
        }
        check_on_both(&a, &b, &h, 1e-12);
        let t = Curve2::Arc(Arc2::circle(v2(10.0, 0.0), 5.0));
        let ht = intersect(&a, &t, 1e-9);
        assert_eq!(ht.len(), 1);
        assert!(ht[0].p.approx_eq(v2(5.0, 0.0), 1e-9));
        let l = Curve2::Line(Line2::new(v2(-10.0, 5.0), v2(10.0, 5.0)));
        let hl = intersect(&a, &l, 1e-9);
        assert_eq!(hl.len(), 1);
        assert!(hl[0].p.approx_eq(v2(0.0, 5.0), 1e-9));
    }

    #[test]
    fn arc_extent_filters() {
        // Upper half of the unit circle meets the x-axis line only at ±1, and y=0.5 twice.
        let a = Curve2::Arc(Arc2::ccw(v2(0.0, 0.0), 1.0, 0.0, std::f64::consts::PI));
        let l = Curve2::Line(Line2::new(v2(-2.0, -0.5), v2(2.0, -0.5)));
        assert!(intersect(&a, &l, 1e-9).is_empty());
        assert_eq!(intersect_ext(&a, &l, true, false, 1e-9).len(), 2);
        let l2 = Curve2::Line(Line2::new(v2(-2.0, 0.5), v2(2.0, 0.5)));
        assert_eq!(intersect(&a, &l2, 1e-9).len(), 2);
    }

    #[test]
    fn line_ellipse_exact() {
        let e = Curve2::Ellipse(Ellipse2::full(v2(1.0, 2.0), v2(4.0, 0.0), 0.5));
        let l = Curve2::Line(Line2::new(v2(1.0, -10.0), v2(1.0, 10.0)));
        let h = intersect(&e, &l, 1e-9);
        assert_eq!(h.len(), 2);
        let ys: Vec<f64> = h.iter().map(|q| q.p.y).collect();
        assert!(ys.iter().any(|y| (y - 4.0).abs() < 1e-12) && ys.iter().any(|y| y.abs() < 1e-12));
        check_on_both(&e, &l, &h, 1e-12);
    }

    #[test]
    fn ellipse_circle_numeric() {
        // Ellipse x²/16 + y²/4 = 1 and circle x² + y² = 9: x² = 20/3, y² = 7/3 → four points.
        let e = Curve2::Ellipse(Ellipse2::full(v2(0.0, 0.0), v2(4.0, 0.0), 0.5));
        let c = Curve2::Arc(Arc2::circle(v2(0.0, 0.0), 3.0));
        let h = intersect(&e, &c, 1e-9);
        assert_eq!(h.len(), 4, "{h:?}");
        for q in &h {
            assert!((q.p.x.abs() - (20.0f64 / 3.0).sqrt()).abs() < 1e-9);
            assert!((q.p.y.abs() - (7.0f64 / 3.0).sqrt()).abs() < 1e-9);
        }
        check_on_both(&e, &c, &h, 1e-9);
    }

    #[test]
    fn ellipse_ellipse_and_tangent() {
        let a = Curve2::Ellipse(Ellipse2::full(v2(0.0, 0.0), v2(4.0, 0.0), 0.5));
        let b = Curve2::Ellipse(Ellipse2::full(v2(0.0, 0.0), v2(0.0, 4.0), 0.5));
        let h = intersect(&a, &b, 1e-9);
        assert_eq!(h.len(), 4);
        // Symmetric points satisfy x² = y² and x²/16 + y²/4 = 1 → x² = 16/5.
        for q in &h {
            assert!((q.p.x.abs() - (16.0f64 / 5.0).sqrt()).abs() < 1e-9);
        }
        // Internally tangent at (±4, 0): circle radius 4.
        let c = Curve2::Arc(Arc2::circle(v2(0.0, 0.0), 4.0));
        let ht = intersect(&a, &c, 1e-7);
        assert_eq!(ht.len(), 2, "{ht:?}");
    }

    #[test]
    fn spline_line_and_polyline() {
        let s = Curve2::Spline(Nurbs2::clamped_uniform(3, vec![v2(0.0, 0.0), v2(2.0, 4.0), v2(4.0, -4.0), v2(6.0, 4.0), v2(8.0, 0.0)]));
        let l = Curve2::Line(Line2::new(v2(-1.0, 0.5), v2(9.0, 0.5)));
        let h = intersect(&s, &l, 1e-9);
        check_on_both(&s, &l, &h, 1e-9);
        // Count sign changes of y-0.5 along a dense sampling to know the truth.
        let mut changes = 0;
        let mut prev = s.at(0.0).y - 0.5;
        for i in 1..=20000 {
            let y = s.at(i as f64 / 20000.0).y - 0.5;
            if y.signum() != prev.signum() {
                changes += 1;
            }
            prev = y;
        }
        assert_eq!(h.len(), changes);
        let mut pl = Polyline2::new(false);
        pl.push(v2(-1.0, -1.0), 0.0);
        pl.push(v2(4.0, 3.0), 0.5);
        pl.push(v2(9.0, -1.0), 0.0);
        let hp = intersect(&s, &Curve2::Poly(pl.clone()), 1e-9);
        assert!(!hp.is_empty());
        check_on_both(&s, &Curve2::Poly(pl), &hp, 1e-9);
    }

    #[test]
    fn random_line_circle_property() {
        let mut rng = Rng::new(99);
        for _ in 0..2000 {
            let c = Curve2::Arc(Arc2::ccw(rng.point2(-5.0, 5.0), rng.range(0.5, 5.0), rng.range(0.0, std::f64::consts::TAU), rng.range(0.0, std::f64::consts::TAU)));
            let l = Curve2::Line(Line2::new(rng.point2(-10.0, 10.0), rng.point2(-10.0, 10.0)));
            let h = intersect(&c, &l, 1e-9);
            check_on_both(&c, &l, &h, 1e-8);
            for q in &h {
                assert!((-1e-9..=1.0 + 1e-9).contains(&q.ta) && (-1e-9..=1.0 + 1e-9).contains(&q.tb));
            }
            // Completeness: compare to a dense sampled count of sign changes of the line's side function.
            let Curve2::Line(ln) = &l else { unreachable!() };
            let Curve2::Arc(ar) = &c else { unreachable!() };
            let n = 4000;
            let mut cnt = 0;
            let mut prev = ln.side_dist(ar.at(0.0));
            for i in 1..=n {
                let p = ar.at(i as f64 / n as f64);
                let s = ln.side_dist(p);
                if s.signum() != prev.signum() {
                    let (t, _) = ln.closest(p);
                    if t > 1e-6 && t < 1.0 - 1e-6 {
                        cnt += 1;
                    }
                }
                prev = s;
            }
            if h.iter().all(|q| q.tb > 1e-3 && q.tb < 1.0 - 1e-3 && q.ta > 1e-3 && q.ta < 1.0 - 1e-3) {
                assert_eq!(h.len(), cnt, "{c:?} {l:?} {h:?}");
            }
        }
    }

    #[test]
    fn polyline_self_intersection() {
        let pl = Polyline2::from_points(&[v2(0.0, 0.0), v2(10.0, 10.0), v2(10.0, 0.0), v2(0.0, 10.0)], false);
        let h = self_intersect(&Curve2::Poly(pl), 1e-9);
        assert_eq!(h.len(), 1);
        assert!(h[0].p.approx_eq(v2(5.0, 5.0), 1e-12));
    }
}
