//! Points, vectors and bounding boxes in two and three dimensions.

use std::ops::{Add, AddAssign, Div, Index, Mul, Neg, Sub, SubAssign};

/// A point or vector in the plane.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

/// A point or vector in space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

#[inline]
pub const fn v2(x: f64, y: f64) -> Vec2 {
    Vec2 { x, y }
}

#[inline]
pub const fn v3(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3 { x, y, z }
}

impl Vec2 {
    pub const ZERO: Vec2 = v2(0.0, 0.0);
    pub const X: Vec2 = v2(1.0, 0.0);
    pub const Y: Vec2 = v2(0.0, 1.0);

    #[inline]
    pub fn dot(self, o: Vec2) -> f64 {
        self.x * o.x + self.y * o.y
    }
    /// The z component of the 3D cross product: positive when `o` is
    /// counter-clockwise of `self`.
    #[inline]
    pub fn cross(self, o: Vec2) -> f64 {
        self.x * o.y - self.y * o.x
    }
    #[inline]
    pub fn len(self) -> f64 {
        self.x.hypot(self.y)
    }
    #[inline]
    pub fn len2(self) -> f64 {
        self.x * self.x + self.y * self.y
    }
    #[inline]
    pub fn dist(self, o: Vec2) -> f64 {
        (self - o).len()
    }
    #[inline]
    pub fn dist2(self, o: Vec2) -> f64 {
        (self - o).len2()
    }
    /// Unit vector in the same direction; the zero vector stays zero.
    pub fn norm(self) -> Vec2 {
        let l = self.len();
        if l > 0.0 { self / l } else { self }
    }
    /// Rotated a quarter turn counter-clockwise.
    #[inline]
    pub fn perp(self) -> Vec2 {
        v2(-self.y, self.x)
    }
    /// Angle from the positive x axis, in (-π, π].
    #[inline]
    pub fn angle(self) -> f64 {
        self.y.atan2(self.x)
    }
    #[inline]
    pub fn from_angle(a: f64) -> Vec2 {
        v2(a.cos(), a.sin())
    }
    #[inline]
    pub fn polar(center: Vec2, r: f64, a: f64) -> Vec2 {
        center + Vec2::from_angle(a) * r
    }
    pub fn rotate(self, a: f64) -> Vec2 {
        let (s, c) = a.sin_cos();
        v2(self.x * c - self.y * s, self.x * s + self.y * c)
    }
    pub fn rotate_about(self, center: Vec2, a: f64) -> Vec2 {
        center + (self - center).rotate(a)
    }
    #[inline]
    pub fn lerp(self, o: Vec2, t: f64) -> Vec2 {
        self + (o - self) * t
    }
    #[inline]
    pub fn mid(self, o: Vec2) -> Vec2 {
        v2(0.5 * (self.x + o.x), 0.5 * (self.y + o.y))
    }
    #[inline]
    pub fn min(self, o: Vec2) -> Vec2 {
        v2(self.x.min(o.x), self.y.min(o.y))
    }
    #[inline]
    pub fn max(self, o: Vec2) -> Vec2 {
        v2(self.x.max(o.x), self.y.max(o.y))
    }
    #[inline]
    pub fn to3(self, z: f64) -> Vec3 {
        v3(self.x, self.y, z)
    }
    pub fn approx_eq(self, o: Vec2, tol: f64) -> bool {
        self.dist2(o) <= tol * tol
    }
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

impl Vec3 {
    pub const ZERO: Vec3 = v3(0.0, 0.0, 0.0);
    pub const X: Vec3 = v3(1.0, 0.0, 0.0);
    pub const Y: Vec3 = v3(0.0, 1.0, 0.0);
    pub const Z: Vec3 = v3(0.0, 0.0, 1.0);

    #[inline]
    pub fn dot(self, o: Vec3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    #[inline]
    pub fn cross(self, o: Vec3) -> Vec3 {
        v3(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }
    #[inline]
    pub fn len(self) -> f64 {
        self.len2().sqrt()
    }
    #[inline]
    pub fn len2(self) -> f64 {
        self.dot(self)
    }
    #[inline]
    pub fn dist(self, o: Vec3) -> f64 {
        (self - o).len()
    }
    pub fn norm(self) -> Vec3 {
        let l = self.len();
        if l > 0.0 { self / l } else { self }
    }
    #[inline]
    pub fn xy(self) -> Vec2 {
        v2(self.x, self.y)
    }
    #[inline]
    pub fn lerp(self, o: Vec3, t: f64) -> Vec3 {
        self + (o - self) * t
    }
    #[inline]
    pub fn min(self, o: Vec3) -> Vec3 {
        v3(self.x.min(o.x), self.y.min(o.y), self.z.min(o.z))
    }
    #[inline]
    pub fn max(self, o: Vec3) -> Vec3 {
        v3(self.x.max(o.x), self.y.max(o.y), self.z.max(o.z))
    }
    /// Any unit vector perpendicular to this one.
    pub fn any_perp(self) -> Vec3 {
        let a = if self.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
        self.cross(a).norm()
    }
    pub fn approx_eq(self, o: Vec3, tol: f64) -> bool {
        (self - o).len2() <= tol * tol
    }
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

macro_rules! vec_ops {
    ($t:ident, $($f:ident),+) => {
        impl Add for $t { type Output = $t; #[inline] fn add(self, o: $t) -> $t { $t { $($f: self.$f + o.$f),+ } } }
        impl Sub for $t { type Output = $t; #[inline] fn sub(self, o: $t) -> $t { $t { $($f: self.$f - o.$f),+ } } }
        impl Mul<f64> for $t { type Output = $t; #[inline] fn mul(self, s: f64) -> $t { $t { $($f: self.$f * s),+ } } }
        impl Mul<$t> for f64 { type Output = $t; #[inline] fn mul(self, v: $t) -> $t { $t { $($f: v.$f * self),+ } } }
        impl Div<f64> for $t { type Output = $t; #[inline] fn div(self, s: f64) -> $t { $t { $($f: self.$f / s),+ } } }
        impl Neg for $t { type Output = $t; #[inline] fn neg(self) -> $t { $t { $($f: -self.$f),+ } } }
        impl AddAssign for $t { #[inline] fn add_assign(&mut self, o: $t) { $(self.$f += o.$f;)+ } }
        impl SubAssign for $t { #[inline] fn sub_assign(&mut self, o: $t) { $(self.$f -= o.$f;)+ } }
    };
}
vec_ops!(Vec2, x, y);
vec_ops!(Vec3, x, y, z);

impl Index<usize> for Vec3 {
    type Output = f64;
    fn index(&self, i: usize) -> &f64 {
        match i {
            0 => &self.x,
            1 => &self.y,
            _ => &self.z,
        }
    }
}

/// An axis-aligned rectangle; empty when `min > max`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bbox2 {
    pub min: Vec2,
    pub max: Vec2,
}

impl Default for Bbox2 {
    fn default() -> Self {
        Bbox2::EMPTY
    }
}

impl Bbox2 {
    pub const EMPTY: Bbox2 = Bbox2 { min: v2(f64::INFINITY, f64::INFINITY), max: v2(f64::NEG_INFINITY, f64::NEG_INFINITY) };

    pub fn new(a: Vec2, b: Vec2) -> Bbox2 {
        Bbox2 { min: a.min(b), max: a.max(b) }
    }
    pub fn from_points<I: IntoIterator<Item = Vec2>>(pts: I) -> Bbox2 {
        let mut b = Bbox2::EMPTY;
        for p in pts {
            b.add(p);
        }
        b
    }
    pub fn is_empty(&self) -> bool {
        self.min.x > self.max.x || self.min.y > self.max.y
    }
    pub fn add(&mut self, p: Vec2) {
        self.min = self.min.min(p);
        self.max = self.max.max(p);
    }
    pub fn union(&self, o: &Bbox2) -> Bbox2 {
        Bbox2 { min: self.min.min(o.min), max: self.max.max(o.max) }
    }
    pub fn expand(&self, d: f64) -> Bbox2 {
        Bbox2 { min: self.min - v2(d, d), max: self.max + v2(d, d) }
    }
    pub fn overlaps(&self, o: &Bbox2) -> bool {
        self.min.x <= o.max.x && o.min.x <= self.max.x && self.min.y <= o.max.y && o.min.y <= self.max.y
    }
    pub fn contains(&self, p: Vec2) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }
    pub fn contains_box(&self, o: &Bbox2) -> bool {
        o.min.x >= self.min.x && o.max.x <= self.max.x && o.min.y >= self.min.y && o.max.y <= self.max.y
    }
    pub fn width(&self) -> f64 {
        self.max.x - self.min.x
    }
    pub fn height(&self) -> f64 {
        self.max.y - self.min.y
    }
    pub fn center(&self) -> Vec2 {
        self.min.mid(self.max)
    }
    pub fn diag(&self) -> f64 {
        if self.is_empty() { 0.0 } else { self.min.dist(self.max) }
    }
}

/// An axis-aligned box in space; empty when `min > max`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bbox3 {
    pub min: Vec3,
    pub max: Vec3,
}

impl Default for Bbox3 {
    fn default() -> Self {
        Bbox3::EMPTY
    }
}

impl Bbox3 {
    pub const EMPTY: Bbox3 = Bbox3 {
        min: v3(f64::INFINITY, f64::INFINITY, f64::INFINITY),
        max: v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
    };
    pub fn from_points<I: IntoIterator<Item = Vec3>>(pts: I) -> Bbox3 {
        let mut b = Bbox3::EMPTY;
        for p in pts {
            b.add(p);
        }
        b
    }
    pub fn is_empty(&self) -> bool {
        self.min.x > self.max.x
    }
    pub fn add(&mut self, p: Vec3) {
        self.min = self.min.min(p);
        self.max = self.max.max(p);
    }
    pub fn union(&self, o: &Bbox3) -> Bbox3 {
        Bbox3 { min: self.min.min(o.min), max: self.max.max(o.max) }
    }
    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }
    pub fn diag(&self) -> f64 {
        if self.is_empty() { 0.0 } else { self.min.dist(self.max) }
    }
    pub fn overlaps(&self, o: &Bbox3, tol: f64) -> bool {
        self.min.x <= o.max.x + tol
            && o.min.x <= self.max.x + tol
            && self.min.y <= o.max.y + tol
            && o.min.y <= self.max.y + tol
            && self.min.z <= o.max.z + tol
            && o.min.z <= self.max.z + tol
    }
}
