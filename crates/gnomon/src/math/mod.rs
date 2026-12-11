//! Numeric foundations: vectors, transforms, robust predicates, polynomial roots, angles.

pub mod poly;
pub mod predicates;
pub mod rng;
pub mod vec;
pub mod xform;

pub use poly::{solve_cubic, solve_quadratic, solve_quartic};
pub use predicates::{incircle, orient2d};
pub use rng::Rng;
pub use vec::{Bbox2, Bbox3, Vec2, Vec3, v2, v3};
pub use xform::{Xform2, Xform3, ocs_axes, ocs_to_wcs};

use std::f64::consts::{PI, TAU};

/// Default distance tolerance for geometric comparisons in drawing units.
pub const EPS: f64 = 1e-9;
/// Default tolerance for angles in radians.
pub const ANG_EPS: f64 = 1e-12;

/// Normalize an angle into [0, 2π).
pub fn norm_angle(a: f64) -> f64 {
    let r = a.rem_euclid(TAU);
    if r >= TAU { 0.0 } else { r }
}

/// The counter-clockwise sweep from `start` to `end`, in (0, 2π]; equal
/// angles give a full turn.
pub fn ccw_sweep(start: f64, end: f64) -> f64 {
    let s = norm_angle(end - start);
    if s <= ANG_EPS { TAU } else { s }
}

/// True when angle `a` lies on the counter-clockwise arc from `start` to `end` (inclusive, with tolerance).
pub fn angle_in_sweep(a: f64, start: f64, end: f64, tol: f64) -> bool {
    let sweep = ccw_sweep(start, end);
    let d = norm_angle(a - start);
    d <= sweep + tol || d >= TAU - tol
}

pub fn deg(rad: f64) -> f64 {
    rad * 180.0 / PI
}

pub fn rad(deg: f64) -> f64 {
    deg * PI / 180.0
}

/// Compare two floats with an absolute and relative tolerance.
pub fn approx(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * (1.0 + a.abs().max(b.abs()))
}

/// Signed area of a closed polygon (positive when counter-clockwise).
pub fn polygon_area(pts: &[Vec2]) -> f64 {
    let n = pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut s = 0.0;
    for i in 0..n {
        s += pts[i].cross(pts[(i + 1) % n]);
    }
    0.5 * s
}

/// Winding number of a closed polygon around `p`.
pub fn winding_number(pts: &[Vec2], p: Vec2) -> i32 {
    let n = pts.len();
    let mut w = 0;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        if a.y <= p.y {
            if b.y > p.y && orient2d(a, b, p) > 0.0 {
                w += 1;
            }
        } else if b.y <= p.y && orient2d(a, b, p) < 0.0 {
            w -= 1;
        }
    }
    w
}

/// Distance from `p` to the segment `a`–`b`, and the parameter of the closest point.
pub fn point_segment_dist(p: Vec2, a: Vec2, b: Vec2) -> (f64, f64) {
    let d = b - a;
    let l2 = d.len2();
    let t = if l2 > 0.0 { ((p - a).dot(d) / l2).clamp(0.0, 1.0) } else { 0.0 };
    (p.dist(a + d * t), t)
}
