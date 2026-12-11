//! Primitive solids, as AutoCAD's BOX, WEDGE, CYLINDER, CONE, SPHERE, TORUS and PYRAMID make them.
//!
//! Curved surfaces are faceted with a given number of segments; the facets
//! are exactly planar (vertical cylinder walls share x and y between rings,
//! sphere and torus quads are isosceles trapezoids between two parallel
//! circles), so every facet is a single planar face and the polyhedral volume
//! has a closed form, which the tests check. [`segments_for_tolerance`] picks a
//! segment count from a chord (sagitta) tolerance instead.

use super::{Face, Result, Solid, SolidError};
use crate::math::{Vec3, v3};
use std::f64::consts::{PI, TAU};

/// Segments needed for a full circle of radius `r` so the chord sagitta stays within `tol` (at least 3).
pub fn segments_for_tolerance(r: f64, tol: f64) -> usize {
    segments_for_sweep(r, TAU, tol).max(3)
}

/// Segments needed for an arc of radius `r` and `sweep` radians within sagitta `tol` (at least 1).
pub fn segments_for_sweep(r: f64, sweep: f64, tol: f64) -> usize {
    let sweep = sweep.abs();
    if !(r > 0.0) || !(tol > 0.0) || !sweep.is_finite() {
        return 1;
    }
    if tol >= r {
        return ((sweep / (PI / 2.0)).ceil() as usize).max(1);
    }
    // Sagitta of a chord spanning angle a: r(1 − cos(a/2)).
    let a = 2.0 * (1.0 - tol / r).acos();
    ((sweep / a).ceil() as usize).clamp(1, 1 << 16)
}

/// Reverse every face if the solid came out inside out.
pub(crate) fn orient_outward(s: &mut Solid) {
    if s.volume() < 0.0 {
        *s = s.reversed();
    }
}

fn positive(name: &str, x: f64) -> Result<()> {
    if x > 0.0 && x.is_finite() { Ok(()) } else { Err(SolidError::InvalidInput(format!("{name} must be positive and finite, got {x}"))) }
}

fn finite(p: Vec3) -> Result<()> {
    if p.is_finite() { Ok(()) } else { Err(SolidError::InvalidInput("non-finite point".into())) }
}

/// A ring of `n` points of radius `r` about the z axis through `c`, starting on +x.
fn ring(c: Vec3, r: f64, n: usize) -> Vec<Vec3> {
    (0..n).map(|i| {
        let a = TAU * i as f64 / n as f64;
        c + v3(r * a.cos(), r * a.sin(), 0.0)
    }).collect()
}

impl Solid {
    /// The axis-aligned box with opposite corners `p0` and `p1` (BOX).
    pub fn box_(p0: Vec3, p1: Vec3) -> Result<Solid> {
        finite(p0)?;
        finite(p1)?;
        let (lo, hi) = (p0.min(p1), p0.max(p1));
        let d = hi - lo;
        positive("box length", d.x)?;
        positive("box width", d.y)?;
        positive("box height", d.z)?;
        let verts = vec![
            v3(lo.x, lo.y, lo.z),
            v3(hi.x, lo.y, lo.z),
            v3(hi.x, hi.y, lo.z),
            v3(lo.x, hi.y, lo.z),
            v3(lo.x, lo.y, hi.z),
            v3(hi.x, lo.y, hi.z),
            v3(hi.x, hi.y, hi.z),
            v3(lo.x, hi.y, hi.z),
        ];
        let faces = vec![
            Face::new(vec![0, 3, 2, 1]),
            Face::new(vec![4, 5, 6, 7]),
            Face::new(vec![0, 1, 5, 4]),
            Face::new(vec![1, 2, 6, 5]),
            Face::new(vec![2, 3, 7, 6]),
            Face::new(vec![3, 0, 4, 7]),
        ];
        Ok(Solid::new(verts, faces))
    }

    /// The box centred at `c` with edge lengths `size`.
    pub fn box_centered(c: Vec3, size: Vec3) -> Result<Solid> {
        Solid::box_(c - size * 0.5, c + size * 0.5)
    }

    /// A wedge (WEDGE): the box between `p0` and `p1` cut by the plane
    /// through its top edge at `x = p0.x` and its bottom edge at `x = p1.x`.
    /// The tall vertical face stands at the first corner; the height runs
    /// from `p0.z` to `p1.z`.
    pub fn wedge(p0: Vec3, p1: Vec3) -> Result<Solid> {
        finite(p0)?;
        finite(p1)?;
        positive("wedge length", (p1.x - p0.x).abs())?;
        positive("wedge width", (p1.y - p0.y).abs())?;
        positive("wedge height", (p1.z - p0.z).abs())?;
        let (x0, x1, z0, z1) = (p0.x, p1.x, p0.z, p1.z);
        let (y0, y1) = (p0.y, p1.y);
        // Profile triangle in the xz plane at y0 and y1.
        let verts = vec![v3(x0, y0, z0), v3(x1, y0, z0), v3(x0, y0, z1), v3(x0, y1, z0), v3(x1, y1, z0), v3(x0, y1, z1)];
        let faces = vec![
            Face::new(vec![0, 2, 1]),
            Face::new(vec![3, 4, 5]),
            Face::new(vec![0, 1, 4, 3]),
            Face::new(vec![0, 3, 5, 2]),
            Face::new(vec![1, 2, 5, 4]),
        ];
        let mut s = Solid::new(verts, faces);
        orient_outward(&mut s);
        Ok(s)
    }

    /// A cylinder (CYLINDER) with base centre `base`, radius `r`, height `h`
    /// along +z (negative `h` goes down), faceted with `n` sides.
    pub fn cylinder(base: Vec3, r: f64, h: f64, n: usize) -> Result<Solid> {
        Solid::cone(base, r, r, h, n)
    }

    /// A cone or frustum (CONE): base radius `r0` at `base`, top radius `r1`
    /// at height `h` along +z, `n` sides. Either radius may be zero (a point
    /// apex), not both.
    pub fn cone(base: Vec3, r0: f64, r1: f64, h: f64, n: usize) -> Result<Solid> {
        finite(base)?;
        if !(r0 >= 0.0 && r1 >= 0.0 && r0.is_finite() && r1.is_finite()) || (r0 == 0.0 && r1 == 0.0) {
            return Err(SolidError::InvalidInput(format!("cone radii {r0}, {r1}")));
        }
        positive("height", h.abs())?;
        if n < 3 {
            return Err(SolidError::InvalidInput(format!("need at least 3 segments, got {n}")));
        }
        let top = base + v3(0.0, 0.0, h);
        let mut verts = Vec::new();
        let mut faces = Vec::new();
        let bottom: Vec<usize> = if r0 > 0.0 {
            verts.extend(ring(base, r0, n));
            (0..n).collect()
        } else {
            verts.push(base);
            vec![0]
        };
        let o = verts.len();
        let upper: Vec<usize> = if r1 > 0.0 {
            verts.extend(ring(top, r1, n));
            (o..o + n).collect()
        } else {
            verts.push(top);
            vec![o]
        };
        if bottom.len() > 1 {
            faces.push(Face::new(bottom.iter().rev().copied().collect()));
        }
        if upper.len() > 1 {
            faces.push(Face::new(upper.clone()));
        }
        for i in 0..n {
            let j = (i + 1) % n;
            let mut l = Vec::with_capacity(4);
            if bottom.len() > 1 {
                l.push(bottom[i]);
                l.push(bottom[j]);
            } else {
                l.push(bottom[0]);
            }
            if upper.len() > 1 {
                l.push(upper[j]);
                l.push(upper[i]);
            } else {
                l.push(upper[0]);
            }
            faces.push(Face::new(l));
        }
        let mut s = Solid::new(verts, faces);
        orient_outward(&mut s);
        Ok(s)
    }

    /// A regular pyramid or pyramid frustum (PYRAMID) with `sides` sides: base
    /// circumradius `r0`, top circumradius `r1` (0 for a point), height `h`.
    /// The first base vertex lies on +x from the axis.
    pub fn pyramid(base: Vec3, r0: f64, r1: f64, h: f64, sides: usize) -> Result<Solid> {
        Solid::cone(base, r0, r1, h, sides)
    }

    /// A UV sphere (SPHERE) with `n_lon` segments around the z axis and
    /// `n_lat` bands from pole to pole; the poles are single vertices.
    pub fn sphere(center: Vec3, r: f64, n_lon: usize, n_lat: usize) -> Result<Solid> {
        finite(center)?;
        positive("radius", r)?;
        if n_lon < 3 || n_lat < 2 {
            return Err(SolidError::InvalidInput(format!("sphere needs n_lon >= 3 and n_lat >= 2, got {n_lon}, {n_lat}")));
        }
        let mut verts = vec![center + v3(0.0, 0.0, r)];
        for k in 1..n_lat {
            let phi = PI / 2.0 - PI * k as f64 / n_lat as f64;
            let (z, rho) = (r * phi.sin(), r * phi.cos());
            verts.extend(ring(center + v3(0.0, 0.0, z), rho, n_lon));
        }
        let south = verts.len();
        verts.push(center - v3(0.0, 0.0, r));
        let at = |k: usize, j: usize| 1 + (k - 1) * n_lon + j % n_lon;
        let mut faces = Vec::new();
        for j in 0..n_lon {
            faces.push(Face::new(vec![0, at(1, j), at(1, j + 1)]));
        }
        for k in 1..n_lat - 1 {
            for j in 0..n_lon {
                faces.push(Face::new(vec![at(k, j), at(k + 1, j), at(k + 1, j + 1), at(k, j + 1)]));
            }
        }
        for j in 0..n_lon {
            faces.push(Face::new(vec![south, at(n_lat - 1, j + 1), at(n_lat - 1, j)]));
        }
        Ok(Solid::new(verts, faces))
    }

    /// A torus (TORUS) about the z axis through `center`: major radius `r_major`
    /// (centre of the tube), minor radius `r_minor` (tube), with `n_major`
    /// segments around the axis and `n_minor` around the tube.
    pub fn torus(center: Vec3, r_major: f64, r_minor: f64, n_major: usize, n_minor: usize) -> Result<Solid> {
        finite(center)?;
        positive("minor radius", r_minor)?;
        if !(r_major > r_minor) || !r_major.is_finite() {
            return Err(SolidError::InvalidInput(format!("torus needs major radius > minor radius, got {r_major}, {r_minor}")));
        }
        if n_major < 3 || n_minor < 3 {
            return Err(SolidError::InvalidInput("torus needs at least 3 segments each way".into()));
        }
        let mut verts = Vec::with_capacity(n_major * n_minor);
        for j in 0..n_major {
            let t = TAU * j as f64 / n_major as f64;
            let (st, ct) = t.sin_cos();
            for k in 0..n_minor {
                let p = TAU * k as f64 / n_minor as f64;
                let rho = r_major + r_minor * p.cos();
                verts.push(center + v3(rho * ct, rho * st, r_minor * p.sin()));
            }
        }
        let at = |j: usize, k: usize| (j % n_major) * n_minor + k % n_minor;
        let mut faces = Vec::with_capacity(n_major * n_minor);
        for j in 0..n_major {
            for k in 0..n_minor {
                faces.push(Face::new(vec![at(j, k), at(j + 1, k), at(j + 1, k + 1), at(j, k + 1)]));
            }
        }
        let mut s = Solid::new(verts, faces);
        orient_outward(&mut s);
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Xform3, approx};

    fn ngon_area(n: usize, r: f64) -> f64 {
        0.5 * n as f64 * r * r * (TAU / n as f64).sin()
    }

    fn check(s: &Solid) -> f64 {
        let r = s.validate();
        assert!(r.is_valid(), "{r}");
        r.volume
    }

    #[test]
    fn box_and_wedge() {
        let b = Solid::box_(v3(1.0, 2.0, 3.0), v3(-1.0, 5.0, 4.5)).unwrap();
        assert!(approx(check(&b), 2.0 * 3.0 * 1.5, 1e-15));
        assert_eq!(b.validate().genus, 0);
        let w = Solid::wedge(v3(0.0, 0.0, 0.0), v3(4.0, 3.0, 2.0)).unwrap();
        assert!(approx(check(&w), 12.0, 1e-15));
        // Negative extents mirror the wedge; it stays valid.
        let w = Solid::wedge(v3(0.0, 0.0, 0.0), v3(-4.0, 3.0, -2.0)).unwrap();
        assert!(approx(check(&w), 12.0, 1e-15));
        assert!(Solid::box_(v3(0.0, 0.0, 0.0), v3(1.0, 0.0, 1.0)).is_err());
    }

    #[test]
    fn cylinder_volume_exact_and_converges() {
        for &n in &[3usize, 4, 7, 16, 64, 333] {
            let (r, h) = (1.7, 2.3);
            let c = Solid::cylinder(v3(0.5, -1.0, 2.0), r, h, n).unwrap();
            let v = check(&c);
            let want = ngon_area(n, r) * h;
            assert!(((v - want) / want).abs() < 1e-13, "n={n}: {v} vs {want}");
            assert_eq!(c.faces.len(), n + 2);
        }
        let c = Solid::cylinder(Vec3::ZERO, 1.0, -2.0, 4096).unwrap();
        assert!(((check(&c) - PI * 2.0) / (PI * 2.0)).abs() < 1e-6);
    }

    #[test]
    fn cones_and_frusta() {
        let n = 24;
        let (r0, r1, h) = (2.0, 0.75, 3.0);
        let a0 = ngon_area(n, r0);
        let a1 = ngon_area(n, r1);
        let c = Solid::cone(Vec3::ZERO, r0, 0.0, h, n).unwrap();
        assert!(approx(check(&c), a0 * h / 3.0, 1e-13));
        let f = Solid::cone(Vec3::ZERO, r0, r1, h, n).unwrap();
        assert!(approx(check(&f), h / 3.0 * (a0 + a1 + (a0 * a1).sqrt()), 1e-13));
        let inv = Solid::cone(Vec3::ZERO, 0.0, r1, h, n).unwrap();
        assert!(approx(check(&inv), a1 * h / 3.0, 1e-13));
        let p = Solid::pyramid(Vec3::ZERO, 1.0, 0.0, 1.0, 4).unwrap();
        assert!(approx(check(&p), 2.0 / 3.0, 1e-14));
        assert_eq!(p.faces.len(), 5);
    }

    #[test]
    fn sphere_volume_exact_and_converges() {
        for &(nl, nb) in &[(3usize, 2usize), (8, 4), (32, 16), (61, 33)] {
            let r = 1.3;
            let s = Solid::sphere(v3(1.0, 2.0, 3.0), r, nl, nb).unwrap();
            let v = check(&s);
            // Each band is a frustum of a regular pyramid; the caps are pyramids.
            let mut want = 0.0;
            for k in 0..nb {
                let p0 = PI / 2.0 - PI * k as f64 / nb as f64;
                let p1 = PI / 2.0 - PI * (k + 1) as f64 / nb as f64;
                let (a0, a1) = (ngon_area(nl, r * p0.cos()), ngon_area(nl, r * p1.cos()));
                let h = r * (p0.sin() - p1.sin());
                want += h / 3.0 * (a0 + a1 + (a0 * a1).sqrt());
            }
            assert!(((v - want) / want).abs() < 1e-13, "{nl}x{nb}: {v} vs {want}");
        }
        let s = Solid::sphere(Vec3::ZERO, 1.0, 1024, 512).unwrap();
        assert!(((s.volume() - 4.0 / 3.0 * PI) / (4.0 / 3.0 * PI)).abs() < 1e-4);
    }

    #[test]
    fn torus_volume_exact_and_pappus() {
        let (rr, r) = (3.0, 1.0);
        for &(n, m) in &[(3usize, 3usize), (12, 8), (48, 24)] {
            let t = Solid::torus(Vec3::ZERO, rr, r, n, m).unwrap();
            let v = check(&t);
            assert_eq!(t.validate().genus, 1);
            // Each wedge sweeps the m-gon section through a chord: sin(2π/n) · area · centroid radius.
            let want = n as f64 * (TAU / n as f64).sin() * ngon_area(m, r) * rr;
            assert!(((v - want) / want).abs() < 1e-13, "{n}x{m}: {v} vs {want}");
        }
        let t = Solid::torus(Vec3::ZERO, rr, r, 2000, 1000).unwrap();
        let pappus = TAU * rr * PI * r * r;
        assert!(((t.volume() - pappus) / pappus).abs() < 1e-5);
    }

    #[test]
    fn transforms_preserve_volume() {
        let c = Solid::cone(Vec3::ZERO, 1.0, 0.4, 2.0, 20).unwrap();
        let v = c.volume();
        let x = Xform3::rotate_about(v3(1.0, 2.0, 0.5), v3(0.3, -1.0, 0.7), 0.83) * Xform3::translate(v3(5.0, -3.0, 2.0));
        assert!(approx(check(&c.transform(&x)), v, 1e-13));
        let m = Xform3::mirror_plane(v3(0.2, 0.1, 0.0), v3(1.0, 1.0, 0.3));
        assert!(approx(check(&c.transform(&m)), v, 1e-13));
        let s = Xform3::scale(v3(2.0, 3.0, -0.5));
        assert!(approx(check(&c.transform(&s)), v * 3.0, 1e-13));
    }

    #[test]
    fn tolerance_segments() {
        assert_eq!(segments_for_tolerance(1.0, 2.0), 4);
        let n = segments_for_tolerance(10.0, 0.01);
        let sag = 10.0 * (1.0 - (PI / n as f64).cos());
        assert!(sag <= 0.01 && 10.0 * (1.0 - (PI / (n - 1) as f64).cos()) > 0.01);
    }
}
