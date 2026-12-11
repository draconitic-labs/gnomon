//! Exact geometric predicates.
//!
//! The orientation tests first evaluate in plain floating point with a
//! forward error bound (after Shewchuk, "Adaptive Precision Floating-Point
//! Arithmetic and Fast Robust Geometric Predicates", 1997). When the result is
//! too close to zero to trust, they fall back to exact expansion arithmetic,
//! so the sign returned is always the sign of the true determinant of the
//! floating-point inputs.

use super::vec::{Vec2, Vec3};

const EPSILON: f64 = f64::EPSILON * 0.5; // 2^-53
const CCW_BOUND: f64 = (3.0 + 16.0 * EPSILON) * EPSILON;
const O3D_BOUND: f64 = (7.0 + 56.0 * EPSILON) * EPSILON;

#[inline]
fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let x = a + b;
    let bv = x - a;
    let av = x - bv;
    (x, (a - av) + (b - bv))
}

#[inline]
fn two_diff(a: f64, b: f64) -> (f64, f64) {
    let x = a - b;
    let bv = a - x;
    let av = x + bv;
    (x, (a - av) + (bv - b))
}

#[inline]
fn two_product(a: f64, b: f64) -> (f64, f64) {
    let x = a * b;
    (x, a.mul_add(b, -x))
}

/// Sum of two nonoverlapping expansions (components in increasing magnitude), zeros removed.
fn expansion_sum(e: &[f64], f: &[f64]) -> Vec<f64> {
    let mut h: Vec<f64> = e.to_vec();
    for &b in f {
        let mut q = b;
        let mut out = Vec::with_capacity(h.len() + 1);
        for &a in &h {
            let (s, err) = two_sum(q, a);
            if err != 0.0 {
                out.push(err);
            }
            q = s;
        }
        out.push(q);
        h = out;
    }
    h.retain(|&x| x != 0.0);
    h
}

/// An expansion multiplied by a scalar.
fn scale_expansion(e: &[f64], b: f64) -> Vec<f64> {
    let mut h = Vec::with_capacity(2 * e.len());
    if e.is_empty() {
        return h;
    }
    let (mut q, lo) = two_product(e[0], b);
    if lo != 0.0 {
        h.push(lo);
    }
    for &a in &e[1..] {
        let (p1, p0) = two_product(a, b);
        let (s, err) = two_sum(q, p0);
        if err != 0.0 {
            h.push(err);
        }
        let (s2, err2) = two_sum(p1, s);
        if err2 != 0.0 {
            h.push(err2);
        }
        q = s2;
    }
    if q != 0.0 {
        h.push(q);
    }
    h
}

fn expansion_product(e: &[f64], f: &[f64]) -> Vec<f64> {
    let mut acc: Vec<f64> = Vec::new();
    for &b in f {
        acc = expansion_sum(&acc, &scale_expansion(e, b));
    }
    acc
}

fn sign(e: &[f64]) -> f64 {
    // The most significant component carries the sign of a nonoverlapping expansion.
    e.iter().rev().copied().find(|&x| x != 0.0).unwrap_or(0.0)
}

fn diff(a: f64, b: f64) -> Vec<f64> {
    let (x, y) = two_diff(a, b);
    let mut v = Vec::with_capacity(2);
    if y != 0.0 {
        v.push(y);
    }
    if x != 0.0 {
        v.push(x);
    }
    v
}

fn neg(e: &[f64]) -> Vec<f64> {
    e.iter().map(|x| -x).collect()
}

/// Positive when `a`, `b`, `c` turn counter-clockwise, negative when clockwise, zero when collinear.
/// The magnitude is twice the triangle area when the fast path is taken; only the sign is exact.
pub fn orient2d(a: Vec2, b: Vec2, c: Vec2) -> f64 {
    let detleft = (a.x - c.x) * (b.y - c.y);
    let detright = (a.y - c.y) * (b.x - c.x);
    let det = detleft - detright;
    let detsum = if detleft > 0.0 {
        if detright <= 0.0 {
            return det;
        }
        detleft + detright
    } else if detleft < 0.0 {
        if detright >= 0.0 {
            return det;
        }
        -detleft - detright
    } else {
        return det;
    };
    if det.abs() >= CCW_BOUND * detsum {
        return det;
    }
    orient2d_exact(a, b, c)
}

fn orient2d_exact(a: Vec2, b: Vec2, c: Vec2) -> f64 {
    let acx = diff(a.x, c.x);
    let bcy = diff(b.y, c.y);
    let acy = diff(a.y, c.y);
    let bcx = diff(b.x, c.x);
    let l = expansion_product(&acx, &bcy);
    let r = expansion_product(&acy, &bcx);
    sign(&expansion_sum(&l, &neg(&r)))
}

/// Positive when `d` lies below the plane through `a`, `b`, `c` (seen with
/// `a`, `b`, `c` counter-clockwise from above), negative above, zero when coplanar.
pub fn orient3d(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> f64 {
    let (adx, ady, adz) = (a.x - d.x, a.y - d.y, a.z - d.z);
    let (bdx, bdy, bdz) = (b.x - d.x, b.y - d.y, b.z - d.z);
    let (cdx, cdy, cdz) = (c.x - d.x, c.y - d.y, c.z - d.z);
    let bdxcdy = bdx * cdy;
    let cdxbdy = cdx * bdy;
    let cdxady = cdx * ady;
    let adxcdy = adx * cdy;
    let adxbdy = adx * bdy;
    let bdxady = bdx * ady;
    let det = adz * (bdxcdy - cdxbdy) + bdz * (cdxady - adxcdy) + cdz * (adxbdy - bdxady);
    let permanent = (bdxcdy.abs() + cdxbdy.abs()) * adz.abs() + (cdxady.abs() + adxcdy.abs()) * bdz.abs() + (adxbdy.abs() + bdxady.abs()) * cdz.abs();
    if det.abs() > O3D_BOUND * permanent {
        return det;
    }
    let ad = [diff(a.x, d.x), diff(a.y, d.y), diff(a.z, d.z)];
    let bd = [diff(b.x, d.x), diff(b.y, d.y), diff(b.z, d.z)];
    let cd = [diff(c.x, d.x), diff(c.y, d.y), diff(c.z, d.z)];
    let minor = |p: &[Vec<f64>; 3], q: &[Vec<f64>; 3]| expansion_sum(&expansion_product(&p[0], &q[1]), &neg(&expansion_product(&p[1], &q[0])));
    let t1 = expansion_product(&ad[2], &minor(&bd, &cd));
    let t2 = expansion_product(&bd[2], &minor(&cd, &ad));
    let t3 = expansion_product(&cd[2], &minor(&ad, &bd));
    sign(&expansion_sum(&expansion_sum(&t1, &t2), &t3))
}

/// Positive when `d` lies inside the circle through counter-clockwise `a`, `b`, `c`.
/// Exact in sign (expansion fallback when the floating-point value is uncertain).
pub fn incircle(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> f64 {
    let (adx, ady) = (a.x - d.x, a.y - d.y);
    let (bdx, bdy) = (b.x - d.x, b.y - d.y);
    let (cdx, cdy) = (c.x - d.x, c.y - d.y);
    let alift = adx * adx + ady * ady;
    let blift = bdx * bdx + bdy * bdy;
    let clift = cdx * cdx + cdy * cdy;
    let det = alift * (bdx * cdy - cdx * bdy) + blift * (cdx * ady - adx * cdy) + clift * (adx * bdy - bdx * ady);
    let permanent = alift * ((bdx * cdy).abs() + (cdx * bdy).abs()) + blift * ((cdx * ady).abs() + (adx * cdy).abs()) + clift * ((adx * bdy).abs() + (bdx * ady).abs());
    if det.abs() > (10.0 + 96.0 * EPSILON) * EPSILON * permanent {
        return det;
    }
    let ad = [diff(a.x, d.x), diff(a.y, d.y)];
    let bd = [diff(b.x, d.x), diff(b.y, d.y)];
    let cd = [diff(c.x, d.x), diff(c.y, d.y)];
    let lift = |p: &[Vec<f64>; 2]| expansion_sum(&expansion_product(&p[0], &p[0]), &expansion_product(&p[1], &p[1]));
    let minor = |p: &[Vec<f64>; 2], q: &[Vec<f64>; 2]| expansion_sum(&expansion_product(&p[0], &q[1]), &neg(&expansion_product(&p[1], &q[0])));
    let t1 = expansion_product(&lift(&ad), &minor(&bd, &cd));
    let t2 = expansion_product(&lift(&bd), &minor(&cd, &ad));
    let t3 = expansion_product(&lift(&cd), &minor(&ad, &bd));
    sign(&expansion_sum(&expansion_sum(&t1, &t2), &t3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{v2, v3};

    #[test]
    fn orient2d_basic() {
        assert!(orient2d(v2(0.0, 0.0), v2(1.0, 0.0), v2(0.0, 1.0)) > 0.0);
        assert!(orient2d(v2(0.0, 0.0), v2(0.0, 1.0), v2(1.0, 0.0)) < 0.0);
        assert_eq!(orient2d(v2(0.0, 0.0), v2(1.0, 1.0), v2(2.0, 2.0)), 0.0);
    }

    /// The classic failure of naive floating point: points nearly on the line
    /// y = x, perturbed by single ulps. The exact predicate must be consistent:
    /// swapping two points flips the sign, and cyclic rotation keeps it.
    #[test]
    fn orient2d_near_degenerate_is_consistent() {
        let a = v2(0.5, 0.5);
        let b = v2(12.0, 12.0);
        let c = v2(24.0, 24.0);
        let mut nonzero = 0;
        for i in 0..64 {
            for j in 0..64 {
                let p = v2(0.5 + (i as f64) * f64::EPSILON, 0.5 + (j as f64) * f64::EPSILON);
                let sgn = |x: f64| {
                    if x > 0.0 {
                        1
                    } else if x < 0.0 {
                        -1
                    } else {
                        0
                    }
                };
                let o1 = sgn(orient2d(p, b, c));
                let o2 = sgn(orient2d(b, c, p));
                let o3 = sgn(orient2d(c, p, b));
                let o4 = sgn(orient2d(b, p, c));
                assert_eq!(o1, o2);
                assert_eq!(o2, o3);
                assert_eq!(o1, -o4);
                // The truth: p is left of the line y=x when y > x.
                let want = sgn(p.y - p.x);
                if p.y == p.x {
                    assert_eq!(orient2d(p, b, c), 0.0);
                } else {
                    assert_eq!(o1, want, "i={i} j={j}");
                    nonzero += 1;
                }
            }
        }
        assert!(nonzero > 4000);
        let _ = a;
    }

    #[test]
    fn orient3d_exact_coplanar() {
        // Points on the plane x + y + z = 1, scaled to stress rounding.
        let s = 1.0 / 3.0;
        let a = v3(s, s, s);
        let b = v3(1.0, 0.0, 0.0);
        let c = v3(0.0, 1.0, 0.0);
        let d = v3(0.1, 0.2, 0.7);
        let o = orient3d(b, c, v3(0.0, 0.0, 1.0), d);
        // d is (in floating point) very nearly on the plane; result must agree with reversing order.
        assert_eq!(o.signum(), -orient3d(c, b, v3(0.0, 0.0, 1.0), d).signum());
        assert!(orient3d(b, c, v3(0.0, 0.0, 1.0), v3(0.0, 0.0, 0.0)) != 0.0);
        let _ = a;
    }

    #[test]
    fn incircle_basic() {
        let (a, b, c) = (v2(0.0, 0.0), v2(1.0, 0.0), v2(0.0, 1.0));
        assert!(incircle(a, b, c, v2(0.5, 0.5)) > 0.0);
        assert!(incircle(a, b, c, v2(2.0, 2.0)) < 0.0);
        assert_eq!(incircle(a, b, c, v2(1.0, 1.0)), 0.0);
    }
}
