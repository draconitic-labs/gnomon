//! Primitive plane curves: line segments, circular arcs and elliptical arcs.
//!
//! Every primitive is parametrized on `t ∈ [0, 1]` from its start to its end.

use crate::math::*;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// A line segment from `a` to `b`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line2 {
    pub a: Vec2,
    pub b: Vec2,
}

impl Line2 {
    pub fn new(a: Vec2, b: Vec2) -> Line2 {
        Line2 { a, b }
    }
    pub fn dir(&self) -> Vec2 {
        self.b - self.a
    }
    pub fn len(&self) -> f64 {
        self.a.dist(self.b)
    }
    pub fn at(&self, t: f64) -> Vec2 {
        self.a.lerp(self.b, t)
    }
    /// Parameter of the projection of `p` onto the infinite line.
    pub fn project(&self, p: Vec2) -> f64 {
        let d = self.dir();
        let l2 = d.len2();
        if l2 == 0.0 { 0.0 } else { (p - self.a).dot(d) / l2 }
    }
    pub fn closest(&self, p: Vec2) -> (f64, Vec2) {
        let t = self.project(p).clamp(0.0, 1.0);
        (t, self.at(t))
    }
    /// Signed distance from the infinite line (positive on the left).
    pub fn side_dist(&self, p: Vec2) -> f64 {
        let d = self.dir();
        let l = d.len();
        if l == 0.0 { p.dist(self.a) } else { d.cross(p - self.a) / l }
    }
    pub fn offset(&self, d: f64) -> Line2 {
        let n = self.dir().norm().perp() * d;
        Line2::new(self.a + n, self.b + n)
    }
    pub fn reversed(&self) -> Line2 {
        Line2::new(self.b, self.a)
    }
    pub fn transform(&self, x: &Xform2) -> Line2 {
        Line2::new(x.apply(self.a), x.apply(self.b))
    }
}

/// A circular arc: centre `c`, radius `r`, starting at angle `a0` and sweeping
/// `sweep` radians (positive counter-clockwise, negative clockwise). A sweep of
/// ±2π is a full circle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arc2 {
    pub c: Vec2,
    pub r: f64,
    pub a0: f64,
    pub sweep: f64,
}

impl Arc2 {
    pub fn circle(c: Vec2, r: f64) -> Arc2 {
        Arc2 { c, r, a0: 0.0, sweep: TAU }
    }
    /// A counter-clockwise arc from angle `start` to angle `end` (the DXF convention).
    pub fn ccw(c: Vec2, r: f64, start: f64, end: f64) -> Arc2 {
        Arc2 { c, r, a0: norm_angle(start), sweep: ccw_sweep(start, end) }
    }
    /// The arc through three points, if they are not collinear.
    pub fn through(p1: Vec2, p2: Vec2, p3: Vec2) -> Option<Arc2> {
        let c = circumcenter(p1, p2, p3)?;
        let r = c.dist(p1);
        let a1 = (p1 - c).angle();
        let a3 = (p3 - c).angle();
        let ccw = orient2d(p1, p2, p3) > 0.0;
        let sweep = if ccw { ccw_sweep(a1, a3) } else { -ccw_sweep(a3, a1) };
        Some(Arc2 { c, r, a0: a1, sweep })
    }
    /// The arc from `p0` to `p1` with polyline bulge `b` (tan of a quarter of the included angle).
    pub fn from_bulge(p0: Vec2, p1: Vec2, b: f64) -> Arc2 {
        let theta = 4.0 * b.atan();
        let chord = p1 - p0;
        let l = chord.len();
        let r = l / (2.0 * (theta / 2.0).sin()).abs();
        // Centre lies on the chord's perpendicular bisector.
        let h = r * (theta / 2.0).cos(); // signed distance from chord midpoint (sign follows theta)
        let n = chord.norm().perp();
        let s = if theta > 0.0 { 1.0 } else { -1.0 };
        let c = p0.mid(p1) + n * (h * s);
        let a0 = (p0 - c).angle();
        Arc2 { c, r, a0, sweep: theta }
    }
    /// The polyline bulge describing this arc.
    pub fn bulge(&self) -> f64 {
        (self.sweep / 4.0).tan()
    }
    pub fn is_full(&self) -> bool {
        self.sweep.abs() >= TAU - ANG_EPS
    }
    pub fn a1(&self) -> f64 {
        self.a0 + self.sweep
    }
    pub fn angle_at(&self, t: f64) -> f64 {
        self.a0 + self.sweep * t
    }
    pub fn at(&self, t: f64) -> Vec2 {
        Vec2::polar(self.c, self.r, self.angle_at(t))
    }
    pub fn start(&self) -> Vec2 {
        self.at(0.0)
    }
    pub fn end(&self) -> Vec2 {
        self.at(1.0)
    }
    pub fn mid(&self) -> Vec2 {
        self.at(0.5)
    }
    pub fn deriv(&self, t: f64) -> Vec2 {
        let a = self.angle_at(t);
        v2(-a.sin(), a.cos()) * (self.r * self.sweep)
    }
    pub fn len(&self) -> f64 {
        self.r * self.sweep.abs()
    }
    pub fn is_ccw(&self) -> bool {
        self.sweep > 0.0
    }
    /// Parameter of the point at angle `a` measured along the sweep, unclamped: values in
    /// [0, 1] are on the arc; values outside are on the extension of the circle.
    pub fn param_of_angle(&self, a: f64) -> f64 {
        if self.sweep > 0.0 {
            norm_angle(a - self.a0) / self.sweep
        } else {
            norm_angle(self.a0 - a) / -self.sweep
        }
    }
    /// Like [`Arc2::param_of_angle`], but choosing the representative closest to [0, 1].
    pub fn param_near(&self, a: f64) -> f64 {
        let t = self.param_of_angle(a);
        let period = TAU / self.sweep.abs();
        // t ∈ [0, period); values just below `period` are slightly before the start.
        if t > 1.0 && (t - period).abs() < (t - 1.0) { t - period } else { t }
    }
    pub fn contains_angle(&self, a: f64, tol: f64) -> bool {
        if self.is_full() {
            return true;
        }
        let t = self.param_near(a);
        let tt = tol / self.len().max(1e-300);
        t >= -tt && t <= 1.0 + tt
    }
    pub fn closest(&self, p: Vec2) -> (f64, Vec2) {
        let a = (p - self.c).angle();
        if self.contains_angle(a, 0.0) {
            let t = self.param_near(a).clamp(0.0, 1.0);
            return (t, self.at(t));
        }
        let (s, e) = (self.start(), self.end());
        if p.dist2(s) <= p.dist2(e) { (0.0, s) } else { (1.0, e) }
    }
    pub fn reversed(&self) -> Arc2 {
        Arc2 { c: self.c, r: self.r, a0: self.a0 + self.sweep, sweep: -self.sweep }
    }
    pub fn sub(&self, t0: f64, t1: f64) -> Arc2 {
        Arc2 { c: self.c, r: self.r, a0: self.angle_at(t0), sweep: self.sweep * (t1 - t0) }
    }
    /// The same arc normalized to run counter-clockwise (DXF ARC convention).
    pub fn to_ccw(&self) -> Arc2 {
        if self.sweep >= 0.0 { *self } else { self.reversed() }
    }
    /// Start and end angles of the counter-clockwise form, normalized to [0, 2π).
    pub fn ccw_angles(&self) -> (f64, f64) {
        let a = self.to_ccw();
        (norm_angle(a.a0), norm_angle(a.a0 + a.sweep))
    }
    pub fn bbox(&self) -> Bbox2 {
        let mut b = Bbox2::from_points([self.start(), self.end()]);
        for k in 0..4 {
            let a = k as f64 * FRAC_PI_2;
            if self.contains_angle(a, 0.0) {
                b.add(Vec2::polar(self.c, self.r, a));
            }
        }
        b
    }
    /// Offset by `d` to the left of the direction of travel.
    pub fn offset(&self, d: f64) -> Option<Arc2> {
        // Left of a CCW arc is towards the centre.
        let r = if self.sweep > 0.0 { self.r - d } else { self.r + d };
        if r <= EPS { None } else { Some(Arc2 { r, ..*self }) }
    }
    /// Signed area between the arc and its chord (positive for CCW arcs).
    pub fn segment_area(&self) -> f64 {
        let th = self.sweep;
        0.5 * self.r * self.r * (th - th.sin())
    }
    /// The image under a similarity transform; `None` if the map is not a similarity.
    pub fn transform(&self, x: &Xform2) -> Option<Arc2> {
        if !x.is_similarity(1e-9) {
            return None;
        }
        let c = x.apply(self.c);
        let r = self.r * x.scale_factor();
        let p0 = x.apply(self.start());
        let a0 = (p0 - c).angle();
        let sweep = if x.is_mirroring() { -self.sweep } else { self.sweep };
        Some(Arc2 { c, r, a0, sweep })
    }
}

/// Centre of the circle through three points.
pub fn circumcenter(a: Vec2, b: Vec2, c: Vec2) -> Option<Vec2> {
    let d = 2.0 * ((b - a).cross(c - a));
    if d.abs() < 1e-14 * (b - a).len2().max((c - a).len2()) {
        return None;
    }
    let (ba, ca) = (b - a, c - a);
    let (bl, cl) = (ba.len2(), ca.len2());
    Some(a + v2(ca.y * bl - ba.y * cl, ba.x * cl - ca.x * bl) / d)
}

/// An elliptical arc: centre `c`, `major` the vector from the centre to the
/// end of the major axis, `ratio` minor/major (0 < ratio ≤ 1), and eccentric
/// parameters from `e0` sweeping `sweep` (positive counter-clockwise).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ellipse2 {
    pub c: Vec2,
    pub major: Vec2,
    pub ratio: f64,
    pub e0: f64,
    pub sweep: f64,
}

impl Ellipse2 {
    pub fn full(c: Vec2, major: Vec2, ratio: f64) -> Ellipse2 {
        Ellipse2 { c, major, ratio, e0: 0.0, sweep: TAU }
    }
    pub fn a(&self) -> f64 {
        self.major.len()
    }
    pub fn b(&self) -> f64 {
        self.major.len() * self.ratio
    }
    pub fn minor(&self) -> Vec2 {
        self.major.perp() * self.ratio
    }
    pub fn rotation(&self) -> f64 {
        self.major.angle()
    }
    pub fn is_full(&self) -> bool {
        self.sweep.abs() >= TAU - ANG_EPS
    }
    pub fn param_at(&self, t: f64) -> f64 {
        self.e0 + self.sweep * t
    }
    pub fn point_at_param(&self, e: f64) -> Vec2 {
        self.c + self.major * e.cos() + self.minor() * e.sin()
    }
    pub fn at(&self, t: f64) -> Vec2 {
        self.point_at_param(self.param_at(t))
    }
    pub fn deriv(&self, t: f64) -> Vec2 {
        let e = self.param_at(t);
        (self.minor() * e.cos() - self.major * e.sin()) * self.sweep
    }
    pub fn second_deriv(&self, t: f64) -> Vec2 {
        let e = self.param_at(t);
        -(self.major * e.cos() + self.minor() * e.sin()) * (self.sweep * self.sweep)
    }
    /// Map from the unit circle onto this ellipse.
    pub fn frame(&self) -> Xform2 {
        let m = self.major;
        let n = self.minor();
        Xform2 { a: m.x, b: m.y, c: n.x, d: n.y, e: self.c.x, f: self.c.y }
    }
    /// Eccentric parameter of the point of the ellipse in the direction of `p` in the unit-circle frame.
    pub fn param_of_point(&self, p: Vec2) -> f64 {
        let q = self.frame().inverse().map(|f| f.apply(p)).unwrap_or(Vec2::ZERO);
        q.angle()
    }
    pub fn param_near(&self, e: f64) -> f64 {
        let t = if self.sweep > 0.0 { norm_angle(e - self.e0) / self.sweep } else { norm_angle(self.e0 - e) / -self.sweep };
        let period = TAU / self.sweep.abs();
        if t > 1.0 && (t - period).abs() < (t - 1.0) { t - period } else { t }
    }
    /// Arc length by adaptive Gauss–Legendre quadrature.
    pub fn len(&self) -> f64 {
        crate::geom::quad::integrate(|t| self.deriv(t).len(), 0.0, 1.0, 1e-12)
    }
    pub fn closest(&self, p: Vec2) -> (f64, Vec2) {
        // Coarse sampling, then Newton on d/dt |E(t) - p|² = 0.
        let n = 64;
        let mut best = (0.0, f64::INFINITY);
        for i in 0..=n {
            let t = i as f64 / n as f64;
            let d = self.at(t).dist2(p);
            if d < best.1 {
                best = (t, d);
            }
        }
        let mut t = best.0;
        for _ in 0..30 {
            let q = self.at(t) - p;
            let d1 = self.deriv(t);
            let d2 = self.second_deriv(t);
            let f = q.dot(d1);
            let fp = d1.dot(d1) + q.dot(d2);
            if fp.abs() < 1e-300 {
                break;
            }
            let nt = (t - f / fp).clamp(0.0, 1.0);
            if (nt - t).abs() < 1e-15 {
                t = nt;
                break;
            }
            t = nt;
        }
        (t, self.at(t))
    }
    pub fn reversed(&self) -> Ellipse2 {
        Ellipse2 { e0: self.e0 + self.sweep, sweep: -self.sweep, ..*self }
    }
    pub fn sub(&self, t0: f64, t1: f64) -> Ellipse2 {
        Ellipse2 { e0: self.param_at(t0), sweep: self.sweep * (t1 - t0), ..*self }
    }
    pub fn bbox(&self) -> Bbox2 {
        let m = self.major;
        let n = self.minor();
        let mut b = Bbox2::from_points([self.at(0.0), self.at(1.0)]);
        // Extremes in x: d/de (c.x + m.x cos e + n.x sin e) = 0 → tan e = n.x/m.x.
        for (u, w) in [(m.x, n.x), (m.y, n.y)] {
            let e = w.atan2(u);
            for ee in [e, e + PI] {
                let t = self.param_near(ee);
                if self.is_full() || (-1e-12..=1.0 + 1e-12).contains(&t) {
                    b.add(self.point_at_param(ee));
                }
            }
        }
        b
    }
    /// Image under any affine map (ellipses stay ellipses).
    pub fn transform(&self, x: &Xform2) -> Ellipse2 {
        // The image of the unit circle under x∘frame is an ellipse; recover its axes from
        // the singular value decomposition of the 2×2 linear part.
        let f = *x * self.frame();
        let (a, b, c, d) = (f.a, f.b, f.c, f.d);
        // Columns u=(a,b), v=(c,d). Points: center + u cos e + v sin e.
        // Principal direction: maximize |u cos e + v sin e|²; tan 2e = 2 u·v / (|u|²-|v|²).
        let uu = a * a + b * b;
        let vv = c * c + d * d;
        let uv = a * c + b * d;
        let axis = |s: f64| v2(a, b) * s.cos() + v2(c, d) * s.sin();
        let mut shift = 0.5 * (2.0 * uv).atan2(uu - vv);
        if axis(shift + FRAC_PI_2).len() > axis(shift).len() {
            shift += FRAC_PI_2;
        }
        // With e = e' + shift: P = centre + major cos e' + minor sin e'.
        let major = axis(shift);
        let minor = axis(shift + FRAC_PI_2);
        let ratio = (minor.len() / major.len().max(1e-300)).min(1.0);
        // Our form needs minor = major.perp()·ratio; when the map flips orientation the
        // parameter runs backwards instead.
        let flip = major.cross(minor) < 0.0;
        let center = f.apply(Vec2::ZERO);
        let (e0, sweep) = if flip { (shift - self.e0, -self.sweep) } else { (self.e0 - shift, self.sweep) };
        Ellipse2 { c: center, major, ratio, e0, sweep }
    }
    /// Polyline approximation of the offset curve at distance `d` (left of travel), sampled densely.
    pub fn offset_points(&self, d: f64, tol: f64) -> Vec<Vec2> {
        let n = ((self.len() / tol.max(1e-6)).sqrt() * 4.0).clamp(32.0, 4096.0) as usize;
        (0..=n)
            .map(|i| {
                let t = i as f64 / n as f64;
                let tan = self.deriv(t).norm();
                self.at(t) + tan.perp() * d
            })
            .collect()
    }
}
