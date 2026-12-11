//! The common curve type used by the editing operations.

use super::nurbs::Nurbs2;
use super::polyline::{Polyline2, Seg};
use super::prim::{Arc2, Ellipse2, Line2};
use crate::math::*;

/// Any plane curve the kernel works with. Lines, arcs and ellipses are
/// parametrized on [0, 1]; polylines on [0, number of segments]; splines on [0, 1].
#[derive(Clone, Debug, PartialEq)]
pub enum Curve2 {
    Line(Line2),
    Arc(Arc2),
    Ellipse(Ellipse2),
    Poly(Polyline2),
    Spline(Nurbs2),
}

impl Curve2 {
    pub fn t_max(&self) -> f64 {
        match self {
            Curve2::Poly(p) => p.n_segs() as f64,
            _ => 1.0,
        }
    }
    pub fn at(&self, t: f64) -> Vec2 {
        match self {
            Curve2::Line(l) => l.at(t),
            Curve2::Arc(a) => a.at(t),
            Curve2::Ellipse(e) => e.at(t),
            Curve2::Poly(p) => p.at(t),
            Curve2::Spline(s) => s.at(t),
        }
    }
    pub fn deriv(&self, t: f64) -> Vec2 {
        match self {
            Curve2::Line(l) => l.dir(),
            Curve2::Arc(a) => a.deriv(t),
            Curve2::Ellipse(e) => e.deriv(t),
            Curve2::Poly(p) => p.deriv(t),
            Curve2::Spline(s) => s.deriv(t),
        }
    }
    pub fn start(&self) -> Vec2 {
        self.at(0.0)
    }
    pub fn end(&self) -> Vec2 {
        self.at(self.t_max())
    }
    pub fn len(&self) -> f64 {
        match self {
            Curve2::Line(l) => l.len(),
            Curve2::Arc(a) => a.len(),
            Curve2::Ellipse(e) => e.len(),
            Curve2::Poly(p) => p.len(),
            Curve2::Spline(s) => s.len(),
        }
    }
    pub fn is_closed(&self) -> bool {
        match self {
            Curve2::Line(_) => false,
            Curve2::Arc(a) => a.is_full(),
            Curve2::Ellipse(e) => e.is_full(),
            Curve2::Poly(p) => p.closed,
            Curve2::Spline(s) => s.is_closed(),
        }
    }
    pub fn bbox(&self) -> Bbox2 {
        match self {
            Curve2::Line(l) => Bbox2::new(l.a, l.b),
            Curve2::Arc(a) => a.bbox(),
            Curve2::Ellipse(e) => e.bbox(),
            Curve2::Poly(p) => p.bbox(),
            Curve2::Spline(s) => s.bbox(),
        }
    }
    /// Parameter and point on the curve closest to `p`.
    pub fn closest(&self, p: Vec2) -> (f64, Vec2) {
        match self {
            Curve2::Line(l) => l.closest(p),
            Curve2::Arc(a) => a.closest(p),
            Curve2::Ellipse(e) => e.closest(p),
            Curve2::Poly(pl) => pl.closest(p),
            Curve2::Spline(s) => s.closest(p),
        }
    }
    pub fn dist(&self, p: Vec2) -> f64 {
        self.closest(p).1.dist(p)
    }
    /// Arc length from the start to parameter `t`.
    pub fn len_to(&self, t: f64) -> f64 {
        match self {
            Curve2::Line(l) => l.len() * t,
            Curve2::Arc(a) => a.len() * t,
            Curve2::Ellipse(e) => super::quad::integrate(|s| e.deriv(s).len(), 0.0, t, 1e-12),
            Curve2::Poly(p) => {
                let n = t.floor() as usize;
                let mut s: f64 = (0..n.min(p.n_segs())).map(|i| p.seg(i).len()).sum();
                if n < p.n_segs() {
                    s += p.seg(n).sub(0.0, t - n as f64).len();
                }
                s
            }
            Curve2::Spline(sp) => super::quad::integrate(|s| sp.deriv(s).len(), 0.0, t, 1e-12),
        }
    }
    /// Parameter at arc length `s` from the start (by bisection on `len_to` for curved types).
    pub fn param_at_len(&self, s: f64) -> f64 {
        match self {
            Curve2::Line(l) => s / l.len().max(1e-300),
            Curve2::Arc(a) => s / a.len().max(1e-300),
            _ => {
                let total = self.len();
                if s <= 0.0 {
                    return 0.0;
                }
                if s >= total {
                    return self.t_max();
                }
                let (mut lo, mut hi) = (0.0, self.t_max());
                for _ in 0..60 {
                    let mid = 0.5 * (lo + hi);
                    if self.len_to(mid) < s {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                0.5 * (lo + hi)
            }
        }
    }
    pub fn reversed(&self) -> Curve2 {
        match self {
            Curve2::Line(l) => Curve2::Line(l.reversed()),
            Curve2::Arc(a) => Curve2::Arc(a.reversed()),
            Curve2::Ellipse(e) => Curve2::Ellipse(e.reversed()),
            Curve2::Poly(p) => Curve2::Poly(p.reversed()),
            Curve2::Spline(s) => Curve2::Spline(s.reversed()),
        }
    }
    /// The piece between parameters `t0 < t1`.
    pub fn sub(&self, t0: f64, t1: f64) -> Curve2 {
        match self {
            Curve2::Line(l) => Curve2::Line(Line2::new(l.at(t0), l.at(t1))),
            Curve2::Arc(a) => Curve2::Arc(a.sub(t0, t1)),
            Curve2::Ellipse(e) => Curve2::Ellipse(e.sub(t0, t1)),
            Curve2::Poly(p) => Curve2::Poly(p.sub(t0, t1)),
            Curve2::Spline(s) => Curve2::Spline(s.sub(t0 / self.t_max(), t1 / self.t_max())),
        }
    }
    /// The piece of a closed curve from `t0` forward to `t1`, wrapping past the seam if `t1 < t0`.
    pub fn sub_wrapping(&self, t0: f64, t1: f64) -> Curve2 {
        if t1 > t0 || !self.is_closed() {
            return self.sub(t0, t1);
        }
        match self {
            Curve2::Arc(a) => Curve2::Arc(Arc2 { c: a.c, r: a.r, a0: a.angle_at(t0), sweep: a.sweep * (1.0 - t0 + t1) }),
            Curve2::Ellipse(e) => Curve2::Ellipse(Ellipse2 { e0: e.param_at(t0), sweep: e.sweep * (1.0 - t0 + t1), ..*e }),
            Curve2::Poly(p) => {
                let a = p.sub(t0, p.n_segs() as f64);
                let b = p.sub(0.0, t1);
                let mut segs: Vec<Seg> = a.segs().collect();
                segs.extend(b.segs());
                Curve2::Poly(Polyline2::from_segs(&segs, false))
            }
            Curve2::Spline(s) => {
                // Join the two pieces as one spline through re-interpolation of dense samples.
                let a = s.sub(t0, 1.0);
                let b = s.sub(0.0, t1);
                let mut pts = a.flatten(1e-6);
                pts.extend(b.flatten(1e-6).into_iter().skip(1));
                Curve2::Poly(Polyline2::from_points(&pts, false))
            }
            Curve2::Line(_) => unreachable!(),
        }
    }
    /// Image under an affine map. Circles and arcs become ellipses under non-uniform scale,
    /// and polylines with arcs become exact rational splines.
    pub fn transform(&self, x: &Xform2) -> Curve2 {
        match self {
            Curve2::Line(l) => Curve2::Line(l.transform(x)),
            Curve2::Arc(a) => match a.transform(x) {
                Some(b) => Curve2::Arc(b),
                None => Curve2::Ellipse(arc_as_ellipse(a).transform(x)),
            },
            Curve2::Ellipse(e) => Curve2::Ellipse(e.transform(x)),
            Curve2::Poly(p) => match p.transform(x) {
                Some(q) => Curve2::Poly(q),
                None => Curve2::Spline(polyline_to_nurbs(p).transform(x)),
            },
            Curve2::Spline(s) => Curve2::Spline(s.transform(x)),
        }
    }
    /// Points within chord tolerance `tol`, with their parameters.
    pub fn flatten_params(&self, tol: f64) -> Vec<(f64, Vec2)> {
        match self {
            Curve2::Line(l) => vec![(0.0, l.a), (1.0, l.b)],
            Curve2::Arc(a) => {
                let n = super::polyline::arc_segments(a.r, a.sweep.abs(), tol);
                (0..=n).map(|i| (i as f64 / n as f64, a.at(i as f64 / n as f64))).collect()
            }
            Curve2::Ellipse(e) => {
                // With uniform parameter steps h the sagitta is a·h²/8 at the major vertices
                // (speed b, curvature a/b²) and b·h²/8 at the minor ones: size steps like a circle of radius a.
                let n = super::polyline::arc_segments(e.a().max(1e-12), e.sweep.abs(), tol).max(8);
                (0..=n).map(|i| (i as f64 / n as f64, e.at(i as f64 / n as f64))).collect()
            }
            Curve2::Poly(p) => {
                let mut out: Vec<(f64, Vec2)> = Vec::new();
                for (i, s) in p.segs().enumerate() {
                    let n = match s {
                        Seg::Line(_) => 1,
                        Seg::Arc(a) => super::polyline::arc_segments(a.r, a.sweep.abs(), tol),
                    };
                    let k0 = if i == 0 { 0 } else { 1 };
                    for k in k0..=n {
                        let u = k as f64 / n as f64;
                        out.push((i as f64 + u, s.at(u)));
                    }
                }
                if out.is_empty() {
                    out.extend(p.verts.iter().map(|v| (0.0, v.p)));
                }
                out
            }
            Curve2::Spline(s) => s.flatten_params(tol),
        }
    }
    pub fn flatten(&self, tol: f64) -> Vec<Vec2> {
        self.flatten_params(tol).into_iter().map(|x| x.1).collect()
    }
    /// Points at which the curve has a "natural" vertex: ends, polyline vertices, spline fit points.
    pub fn endpoints(&self) -> Vec<Vec2> {
        match self {
            Curve2::Poly(p) => p.verts.iter().map(|v| v.p).collect(),
            c if c.is_closed() => vec![],
            c => vec![c.start(), c.end()],
        }
    }
    pub fn midpoints(&self) -> Vec<Vec2> {
        match self {
            Curve2::Poly(p) => p.segs().map(|s| s.at(0.5)).collect(),
            Curve2::Line(l) => vec![l.at(0.5)],
            Curve2::Arc(a) if !a.is_full() => vec![a.mid()],
            Curve2::Ellipse(e) if !e.is_full() => vec![e.at(0.5)],
            Curve2::Spline(s) if !s.is_closed() => vec![self.at(self.param_at_len(0.5 * s.len()))],
            _ => vec![],
        }
    }
    /// Signed enclosed area for closed curves (positive counter-clockwise).
    pub fn area(&self) -> f64 {
        match self {
            Curve2::Line(_) => 0.0,
            Curve2::Arc(a) => {
                if a.is_full() {
                    std::f64::consts::PI * a.r * a.r * a.sweep.signum()
                } else {
                    a.segment_area()
                }
            }
            Curve2::Ellipse(e) => {
                if e.is_full() {
                    std::f64::consts::PI * e.a() * e.b() * e.sweep.signum()
                } else {
                    // Sector minus triangle, in the unit-circle frame scaled by det.
                    let th = e.sweep;
                    0.5 * e.a() * e.b() * (th - th.sin())
                }
            }
            Curve2::Poly(p) => p.area(),
            Curve2::Spline(s) => {
                // Green's theorem by quadrature: ½∮ x dy − y dx.
                let tot: f64 = s
                    .breakpoints()
                    .windows(2)
                    .map(|w| {
                        super::quad::integrate(
                            |u| {
                                let d = s.derivs(u, 1);
                                0.5 * d[0].cross(d[1])
                            },
                            w[0],
                            w[1],
                            1e-12,
                        )
                    })
                    .sum();
                tot + 0.5 * s.at(1.0).cross(s.at(0.0))
            }
        }
    }
    /// A closed curve as a polyline loop (arcs kept exact; ellipses and splines flattened).
    pub fn to_polyline(&self, tol: f64) -> Polyline2 {
        match self {
            Curve2::Line(l) => Polyline2::from_points(&[l.a, l.b], false),
            Curve2::Arc(a) => {
                if a.is_full() {
                    let mut p = Polyline2::new(true);
                    let s = a.sweep.signum();
                    p.push(a.at(0.0), s);
                    p.push(a.at(0.5), s);
                    p
                } else {
                    Polyline2::from_segs(&[Seg::Arc(*a)], false)
                }
            }
            Curve2::Poly(p) => p.clone(),
            c => {
                let mut pts = c.flatten(tol);
                let closed = c.is_closed();
                if closed && pts.len() > 1 && pts[0].approx_eq(*pts.last().unwrap(), 1e-9) {
                    pts.pop();
                }
                Polyline2::from_points(&pts, closed)
            }
        }
    }
}

/// A circular arc as an elliptical arc with ratio 1.
pub fn arc_as_ellipse(a: &Arc2) -> Ellipse2 {
    Ellipse2 { c: a.c, major: v2(a.r, 0.0), ratio: 1.0, e0: a.a0, sweep: a.sweep }
}

/// Rational quadratic Bézier pieces (≤ 90° each) for an arc: (p0, p1, p2, middle weight).
pub fn arc_beziers(a: &Arc2) -> Vec<(Vec2, Vec2, Vec2, f64)> {
    let n = (a.sweep.abs() / std::f64::consts::FRAC_PI_2 - 1e-9).ceil().max(1.0) as usize;
    let step = a.sweep / n as f64;
    let w = (step / 2.0).cos();
    (0..n)
        .map(|i| {
            let a0 = a.a0 + step * i as f64;
            let a1 = a0 + step;
            let p0 = Vec2::polar(a.c, a.r, a0);
            let p2 = Vec2::polar(a.c, a.r, a1);
            let p1 = Vec2::polar(a.c, a.r / w, 0.5 * (a0 + a1));
            (p0, p1, p2, w)
        })
        .collect()
}

/// An exact degree-2 rational spline for a polyline with arcs.
pub fn polyline_to_nurbs(p: &Polyline2) -> Nurbs2 {
    let mut ctrl = vec![p.start()];
    let mut weights = vec![1.0];
    let mut knots = vec![0.0, 0.0, 0.0];
    let mut k: f64 = 0.0;
    for s in p.segs() {
        let pieces: Vec<(Vec2, Vec2, Vec2, f64)> = match s {
            Seg::Line(l) => vec![(l.a, l.a.mid(l.b), l.b, 1.0)],
            Seg::Arc(a) => arc_beziers(&a),
        };
        for (_, p1, p2, w) in pieces {
            ctrl.push(p1);
            weights.push(w);
            ctrl.push(p2);
            weights.push(1.0);
            k += 1.0;
            knots.push(k);
            knots.push(k);
        }
    }
    // Last knot value gets multiplicity 3: replace the final double with a triple.
    knots.pop();
    knots.pop();
    knots.extend([k, k, k]);
    for v in knots.iter_mut() {
        *v /= k.max(1.0);
    }
    Nurbs2::new(2, knots, ctrl, weights)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn non_uniform_scale_turns_circle_into_ellipse() {
        let c = Curve2::Arc(Arc2::circle(v2(1.0, 1.0), 2.0));
        let x = Xform2::scale(3.0, 1.0);
        let e = c.transform(&x);
        let Curve2::Ellipse(el) = e else { panic!("{e:?}") };
        assert!((el.a() - 6.0).abs() < 1e-12 && (el.b() - 2.0).abs() < 1e-12);
        for i in 0..20 {
            let t = i as f64 / 20.0;
            // Every image point satisfies the implicit equation of the scaled circle.
            let p = el.at(t);
            let q = v2(p.x / 3.0, p.y);
            assert!((q.dist(v2(1.0, 1.0)) - 2.0).abs() < 1e-12);
        }
        assert!((e.area() - PI * 12.0).abs() < 1e-9);
    }

    #[test]
    fn ellipse_transform_matches_pointwise() {
        let mut rng = Rng::new(11);
        for _ in 0..200 {
            let e = Ellipse2 {
                c: rng.point2(-5.0, 5.0),
                major: Vec2::from_angle(rng.range(0.0, std::f64::consts::TAU)) * rng.range(0.5, 4.0),
                ratio: rng.range(0.1, 1.0),
                e0: rng.range(0.0, std::f64::consts::TAU),
                sweep: rng.range(-6.0, 6.0),
            };
            let x = Xform2 { a: rng.range(-2.0, 2.0), b: rng.range(-2.0, 2.0), c: rng.range(-2.0, 2.0), d: rng.range(-2.0, 2.0), e: 1.0, f: -2.0 };
            if x.det().abs() < 0.1 {
                continue;
            }
            let t_e = e.transform(&x);
            assert!(t_e.ratio <= 1.0 + 1e-12);
            for i in 0..=10 {
                let t = i as f64 / 10.0;
                assert!(t_e.at(t).approx_eq(x.apply(e.at(t)), 1e-9), "{e:?} {x:?} t={t}");
            }
        }
    }

    #[test]
    fn polyline_nurbs_is_exact() {
        let mut p = Polyline2::new(true);
        p.push(v2(0.0, 0.0), 0.0);
        p.push(v2(4.0, 0.0), 0.7);
        p.push(v2(4.0, 3.0), -0.3);
        p.push(v2(0.0, 3.0), 0.0);
        let n = polyline_to_nurbs(&p);
        assert!(n.is_valid());
        let samples = n.flatten(1e-7);
        for q in samples {
            let (_, c) = p.closest(q);
            assert!(c.dist(q) < 1e-9);
        }
        assert!((n.len() - p.len()).abs() < 1e-9);
        let x = Xform2::scale(2.0, 0.5);
        let t = Curve2::Poly(p.clone()).transform(&x);
        assert!(matches!(t, Curve2::Spline(_)));
        assert!((t.area() - p.area()).abs() < 1e-9);
    }
}
