//! Affine transformations in the plane and in space.

use super::vec::{Vec2, Vec3, v2, v3};
use std::ops::Mul;

/// A plane affine map `p ↦ [a c; b d]·p + (e, f)`, the same layout as PDF and SVG matrices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Xform2 {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl Default for Xform2 {
    fn default() -> Self {
        Xform2::IDENTITY
    }
}

impl Xform2 {
    pub const IDENTITY: Xform2 = Xform2 { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };

    pub fn translate(t: Vec2) -> Xform2 {
        Xform2 { e: t.x, f: t.y, ..Xform2::IDENTITY }
    }
    pub fn rotate(angle: f64) -> Xform2 {
        let (s, c) = angle.sin_cos();
        Xform2 { a: c, b: s, c: -s, d: c, e: 0.0, f: 0.0 }
    }
    pub fn rotate_about(center: Vec2, angle: f64) -> Xform2 {
        Xform2::translate(center) * Xform2::rotate(angle) * Xform2::translate(-center)
    }
    pub fn scale(sx: f64, sy: f64) -> Xform2 {
        Xform2 { a: sx, d: sy, ..Xform2::IDENTITY }
    }
    pub fn scale_about(center: Vec2, s: f64) -> Xform2 {
        Xform2::translate(center) * Xform2::scale(s, s) * Xform2::translate(-center)
    }
    /// Reflection across the line through `p1` and `p2`.
    pub fn mirror(p1: Vec2, p2: Vec2) -> Xform2 {
        let u = (p2 - p1).norm();
        let (c2, s2) = (u.x * u.x - u.y * u.y, 2.0 * u.x * u.y);
        Xform2::translate(p1) * Xform2 { a: c2, b: s2, c: s2, d: -c2, e: 0.0, f: 0.0 } * Xform2::translate(-p1)
    }
    /// Block insertion: scale, then rotate, then move the base point to `at`.
    pub fn insert(base: Vec2, at: Vec2, sx: f64, sy: f64, rotation: f64) -> Xform2 {
        Xform2::translate(at) * Xform2::rotate(rotation) * Xform2::scale(sx, sy) * Xform2::translate(-base)
    }
    #[inline]
    pub fn apply(&self, p: Vec2) -> Vec2 {
        v2(self.a * p.x + self.c * p.y + self.e, self.b * p.x + self.d * p.y + self.f)
    }
    /// Apply the linear part only (for direction vectors).
    #[inline]
    pub fn apply_vec(&self, v: Vec2) -> Vec2 {
        v2(self.a * v.x + self.c * v.y, self.b * v.x + self.d * v.y)
    }
    pub fn det(&self) -> f64 {
        self.a * self.d - self.b * self.c
    }
    /// True when the map reverses orientation (a mirror).
    pub fn is_mirroring(&self) -> bool {
        self.det() < 0.0
    }
    /// True when the map preserves angles and scales uniformly (rotation, uniform scale, mirror).
    pub fn is_similarity(&self, tol: f64) -> bool {
        let c1 = v2(self.a, self.b);
        let c2 = v2(self.c, self.d);
        (c1.len() - c2.len()).abs() <= tol * c1.len().max(1.0) && c1.dot(c2).abs() <= tol * c1.len2().max(1.0)
    }
    /// The uniform scale factor of a similarity (geometric mean otherwise).
    pub fn scale_factor(&self) -> f64 {
        self.det().abs().sqrt()
    }
    /// Rotation angle of the x axis under the map.
    pub fn rotation(&self) -> f64 {
        self.b.atan2(self.a)
    }
    pub fn inverse(&self) -> Option<Xform2> {
        let det = self.det();
        if det.abs() < 1e-300 {
            return None;
        }
        let (a, b, c, d) = (self.d / det, -self.b / det, -self.c / det, self.a / det);
        Some(Xform2 { a, b, c, d, e: -(a * self.e + c * self.f), f: -(b * self.e + d * self.f) })
    }
}

impl Mul for Xform2 {
    type Output = Xform2;
    /// `(m * n).apply(p) == m.apply(n.apply(p))`.
    fn mul(self, n: Xform2) -> Xform2 {
        let m = self;
        Xform2 {
            a: m.a * n.a + m.c * n.b,
            b: m.b * n.a + m.d * n.b,
            c: m.a * n.c + m.c * n.d,
            d: m.b * n.c + m.d * n.d,
            e: m.a * n.e + m.c * n.f + m.e,
            f: m.b * n.e + m.d * n.f + m.f,
        }
    }
}

/// A space affine map stored row-major as a 3×4 matrix.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Xform3 {
    pub m: [[f64; 4]; 3],
}

impl Default for Xform3 {
    fn default() -> Self {
        Xform3::IDENTITY
    }
}

impl Xform3 {
    pub const IDENTITY: Xform3 = Xform3 { m: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]] };

    pub fn translate(t: Vec3) -> Xform3 {
        let mut x = Xform3::IDENTITY;
        x.m[0][3] = t.x;
        x.m[1][3] = t.y;
        x.m[2][3] = t.z;
        x
    }
    pub fn scale(s: Vec3) -> Xform3 {
        let mut x = Xform3::IDENTITY;
        x.m[0][0] = s.x;
        x.m[1][1] = s.y;
        x.m[2][2] = s.z;
        x
    }
    /// Rotation by `angle` (right-handed) about the axis through the origin along `axis`.
    pub fn rotate(axis: Vec3, angle: f64) -> Xform3 {
        let u = axis.norm();
        let (s, c) = angle.sin_cos();
        let t = 1.0 - c;
        Xform3 {
            m: [
                [t * u.x * u.x + c, t * u.x * u.y - s * u.z, t * u.x * u.z + s * u.y, 0.0],
                [t * u.x * u.y + s * u.z, t * u.y * u.y + c, t * u.y * u.z - s * u.x, 0.0],
                [t * u.x * u.z - s * u.y, t * u.y * u.z + s * u.x, t * u.z * u.z + c, 0.0],
            ],
        }
    }
    pub fn rotate_about(origin: Vec3, axis: Vec3, angle: f64) -> Xform3 {
        Xform3::translate(origin) * Xform3::rotate(axis, angle) * Xform3::translate(-origin)
    }
    /// The map taking world coordinates to a frame with the given origin and axes (rows).
    pub fn from_frame(origin: Vec3, x: Vec3, y: Vec3, z: Vec3) -> Xform3 {
        // Columns are the frame axes: local → world.
        Xform3 { m: [[x.x, y.x, z.x, origin.x], [x.y, y.y, z.y, origin.y], [x.z, y.z, z.z, origin.z]] }
    }
    /// Mirror across the plane through `p` with normal `n`.
    pub fn mirror_plane(p: Vec3, n: Vec3) -> Xform3 {
        let n = n.norm();
        let mut x = Xform3::IDENTITY;
        for i in 0..3 {
            for j in 0..3 {
                x.m[i][j] -= 2.0 * n[i] * n[j];
            }
        }
        let d = 2.0 * p.dot(n);
        x.m[0][3] = d * n.x;
        x.m[1][3] = d * n.y;
        x.m[2][3] = d * n.z;
        x
    }
    #[inline]
    pub fn apply(&self, p: Vec3) -> Vec3 {
        let m = &self.m;
        v3(
            m[0][0] * p.x + m[0][1] * p.y + m[0][2] * p.z + m[0][3],
            m[1][0] * p.x + m[1][1] * p.y + m[1][2] * p.z + m[1][3],
            m[2][0] * p.x + m[2][1] * p.y + m[2][2] * p.z + m[2][3],
        )
    }
    #[inline]
    pub fn apply_vec(&self, p: Vec3) -> Vec3 {
        let m = &self.m;
        v3(
            m[0][0] * p.x + m[0][1] * p.y + m[0][2] * p.z,
            m[1][0] * p.x + m[1][1] * p.y + m[1][2] * p.z,
            m[2][0] * p.x + m[2][1] * p.y + m[2][2] * p.z,
        )
    }
    pub fn det(&self) -> f64 {
        let m = &self.m;
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    }
    pub fn inverse(&self) -> Option<Xform3> {
        let m = &self.m;
        let det = self.det();
        if det.abs() < 1e-300 {
            return None;
        }
        let inv = 1.0 / det;
        let mut r = [[0.0; 4]; 3];
        r[0][0] = (m[1][1] * m[2][2] - m[1][2] * m[2][1]) * inv;
        r[0][1] = (m[0][2] * m[2][1] - m[0][1] * m[2][2]) * inv;
        r[0][2] = (m[0][1] * m[1][2] - m[0][2] * m[1][1]) * inv;
        r[1][0] = (m[1][2] * m[2][0] - m[1][0] * m[2][2]) * inv;
        r[1][1] = (m[0][0] * m[2][2] - m[0][2] * m[2][0]) * inv;
        r[1][2] = (m[0][2] * m[1][0] - m[0][0] * m[1][2]) * inv;
        r[2][0] = (m[1][0] * m[2][1] - m[1][1] * m[2][0]) * inv;
        r[2][1] = (m[0][1] * m[2][0] - m[0][0] * m[2][1]) * inv;
        r[2][2] = (m[0][0] * m[1][1] - m[0][1] * m[1][0]) * inv;
        for i in 0..3 {
            r[i][3] = -(r[i][0] * m[0][3] + r[i][1] * m[1][3] + r[i][2] * m[2][3]);
        }
        Some(Xform3 { m: r })
    }
    /// The plane map acting on x and y, when this map keeps the xy plane.
    pub fn to_2d(&self) -> Xform2 {
        let m = &self.m;
        Xform2 { a: m[0][0], b: m[1][0], c: m[0][1], d: m[1][1], e: m[0][3], f: m[1][3] }
    }
    pub fn from_2d(x: &Xform2) -> Xform3 {
        Xform3 { m: [[x.a, x.c, 0.0, x.e], [x.b, x.d, 0.0, x.f], [0.0, 0.0, 1.0, 0.0]] }
    }
}

impl Mul for Xform3 {
    type Output = Xform3;
    fn mul(self, n: Xform3) -> Xform3 {
        let mut r = [[0.0; 4]; 3];
        for i in 0..3 {
            for j in 0..4 {
                let mut s = if j == 3 { self.m[i][3] } else { 0.0 };
                for k in 0..3 {
                    s += self.m[i][k] * n.m[k][j];
                }
                r[i][j] = s;
            }
        }
        Xform3 { m: r }
    }
}

/// The AutoCAD/DXF "arbitrary axis algorithm": the object coordinate system
/// (OCS) axes for an extrusion direction `n`.
pub fn ocs_axes(n: Vec3) -> (Vec3, Vec3, Vec3) {
    let n = n.norm();
    let ax = if n.x.abs() < 1.0 / 64.0 && n.y.abs() < 1.0 / 64.0 { Vec3::Y.cross(n) } else { Vec3::Z.cross(n) }.norm();
    let ay = n.cross(ax).norm();
    (ax, ay, n)
}

/// Map from OCS coordinates to world coordinates.
pub fn ocs_to_wcs(n: Vec3) -> Xform3 {
    let (ax, ay, az) = ocs_axes(n);
    Xform3::from_frame(Vec3::ZERO, ax, ay, az)
}
