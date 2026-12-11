//! Mass properties of solids (AutoCAD's MASSPROP), exact for the polyhedron.
//!
//! By the divergence theorem every volume integral of a polynomial becomes a
//! sum over the boundary. Each face loop is fanned into triangles from its
//! first vertex; each triangle with the reference point spans a tetrahedron
//! whose signed integrals of 1, x and x·y have closed forms. The fan of a
//! planar loop covers every point of the face with the loop's winding number,
//! so the signed tetrahedra sum to the solid exactly, for concave faces and
//! faces with holes alike. Integrals are taken about the bounding box centre
//! (to limit cancellation) and shifted to the origin and the centroid with the
//! parallel axis theorem. Density is 1, so mass equals volume.

use super::Solid;
use crate::math::{Bbox3, Vec3, v3};

/// Volume properties of a solid, laid out as MASSPROP reports them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MassProps {
    /// Volume, and mass at unit density.
    pub volume: f64,
    pub area: f64,
    pub bbox: Bbox3,
    pub centroid: Vec3,
    /// Moments of inertia about the world axes: (∫y²+z², ∫z²+x², ∫x²+y²).
    pub moments: Vec3,
    /// Products of inertia about the world axes: (∫xy, ∫yz, ∫zx).
    pub products: Vec3,
    /// Radii of gyration about the world axes: √(moment / volume).
    pub gyration: Vec3,
    /// Moments of inertia about axes through the centroid parallel to the world axes.
    pub moments_c: Vec3,
    /// Products of inertia about the centroid: (∫xy, ∫yz, ∫zx) in centroid coordinates.
    pub products_c: Vec3,
    /// Inertia tensor about the origin, [[Ixx, −Ixy, −Ixz], …].
    pub inertia: [[f64; 3]; 3],
    /// Inertia tensor about the centroid.
    pub inertia_c: [[f64; 3]; 3],
    /// Principal moments about the centroid, ascending.
    pub principal_moments: [f64; 3],
    /// Unit principal axes matching `principal_moments` (a right-handed frame).
    pub principal_axes: [Vec3; 3],
}

/// Raw integrals over a solid about a reference point: ∫1, ∫x, and ∫x_i x_j.
#[derive(Clone, Copy, Debug, Default)]
struct Integrals {
    v: f64,
    first: Vec3,
    second: [[f64; 3]; 3],
}

fn integrals(s: &Solid, o: Vec3) -> Integrals {
    let mut r = Integrals::default();
    for f in &s.faces {
        for l in &f.loops {
            if l.len() < 3 {
                continue;
            }
            let a = s.verts[l[0]] - o;
            for i in 1..l.len() - 1 {
                let b = s.verts[l[i]] - o;
                let c = s.verts[l[i + 1]] - o;
                add_tet(&mut r, a, b, c);
            }
        }
    }
    r
}

/// Add the tetrahedron (0, a, b, c): V = det/6, ∫x = V·Σ/4,
/// ∫x_i x_j = V/20 · (Σ_k p_ki p_kj + S_i S_j) with S = a + b + c.
fn add_tet(r: &mut Integrals, a: Vec3, b: Vec3, c: Vec3) {
    let v = a.dot(b.cross(c)) / 6.0;
    let s = a + b + c;
    r.v += v;
    r.first += s * (v / 4.0);
    let p = [a, b, c];
    for i in 0..3 {
        for j in i..3 {
            let mut t = s[i] * s[j];
            for q in &p {
                t += q[i] * q[j];
            }
            r.second[i][j] += v / 20.0 * t;
        }
    }
}

/// The inertia tensor from second moments S_ij = ∫x_i x_j.
fn tensor(sm: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let (xx, yy, zz) = (sm[0][0], sm[1][1], sm[2][2]);
    let (xy, yz, zx) = (sm[0][1], sm[1][2], sm[0][2]);
    [[yy + zz, -xy, -zx], [-xy, zz + xx, -yz], [-zx, -yz, xx + yy]]
}

impl Solid {
    /// Volume, area, centroid, inertia and principal axes (MASSPROP).
    pub fn mass_props(&self) -> MassProps {
        let bbox = self.bbox();
        let o = if bbox.is_empty() { Vec3::ZERO } else { bbox.center() };
        let r = integrals(self, o);
        let mut m = MassProps { volume: r.v, area: self.area(), bbox, ..Default::default() };
        if r.v == 0.0 {
            return m;
        }
        let cl = r.first / r.v; // centroid relative to o
        m.centroid = o + cl;
        // Second moments about the origin: ∫(o+y)_i(o+y)_j.
        let mut so = [[0.0; 3]; 3];
        let mut sc = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in i..3 {
                let s_ij = r.second[i][j];
                so[i][j] = s_ij + o[i] * r.first[j] + o[j] * r.first[i] + o[i] * o[j] * r.v;
                sc[i][j] = s_ij - r.v * cl[i] * cl[j];
                so[j][i] = so[i][j];
                sc[j][i] = sc[i][j];
            }
        }
        m.inertia = tensor(&so);
        m.inertia_c = tensor(&sc);
        m.moments = v3(m.inertia[0][0], m.inertia[1][1], m.inertia[2][2]);
        m.products = v3(so[0][1], so[1][2], so[0][2]);
        m.moments_c = v3(m.inertia_c[0][0], m.inertia_c[1][1], m.inertia_c[2][2]);
        m.products_c = v3(sc[0][1], sc[1][2], sc[0][2]);
        let g = |i: f64| (i / r.v).abs().sqrt();
        m.gyration = v3(g(m.moments.x), g(m.moments.y), g(m.moments.z));
        let (vals, vecs) = eigen_sym3(m.inertia_c);
        m.principal_moments = vals;
        m.principal_axes = vecs;
        m
    }
}

/// Eigenvalues (ascending) and unit eigenvectors of a symmetric 3×3 matrix by cyclic Jacobi rotations.
pub fn eigen_sym3(mut a: [[f64; 3]; 3]) -> ([f64; 3], [Vec3; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..64 {
        let off = a[0][1].abs() + a[0][2].abs() + a[1][2].abs();
        let diag = a[0][0].abs() + a[1][1].abs() + a[2][2].abs();
        if off <= 1e-30 * diag.max(1e-300) {
            break;
        }
        for (p, q) in [(0usize, 1usize), (0, 2), (1, 2)] {
            if a[p][q] == 0.0 {
                continue;
            }
            // Rotation angle that zeroes a[p][q] (Numerical Recipes form).
            let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
            let t = if theta == 0.0 { 1.0 } else { t };
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            for k in 0..3 {
                let (akp, akq) = (a[k][p], a[k][q]);
                a[k][p] = c * akp - s * akq;
                a[k][q] = s * akp + c * akq;
            }
            for k in 0..3 {
                let (apk, aqk) = (a[p][k], a[q][k]);
                a[p][k] = c * apk - s * aqk;
                a[q][k] = s * apk + c * aqk;
            }
            for row in &mut v {
                let (vp, vq) = (row[p], row[q]);
                row[p] = c * vp - s * vq;
                row[q] = s * vp + c * vq;
            }
        }
    }
    let mut idx = [0usize, 1, 2];
    idx.sort_by(|&i, &j| a[i][i].total_cmp(&a[j][j]));
    let vals = [a[idx[0]][idx[0]], a[idx[1]][idx[1]], a[idx[2]][idx[2]]];
    let col = |k: usize| v3(v[0][k], v[1][k], v[2][k]).norm();
    let e0 = col(idx[0]);
    let e1 = col(idx[1]);
    // Make the frame right-handed.
    let e2 = e0.cross(e1).norm();
    (vals, [e0, e1, e2])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Rng, Xform3, approx};
    use std::f64::consts::{PI, TAU};

    #[test]
    fn box_closed_form() {
        let (a, b, c) = (2.0, 3.0, 5.0);
        let p0 = v3(1.0, -2.0, 0.5);
        let s = Solid::box_(p0, p0 + v3(a, b, c)).unwrap();
        let m = s.mass_props();
        let v = a * b * c;
        assert!(approx(m.volume, v, 1e-15));
        assert!(approx(m.area, 2.0 * (a * b + b * c + c * a), 1e-15));
        let cen = p0 + v3(a, b, c) * 0.5;
        assert!(m.centroid.approx_eq(cen, 1e-14));
        let ic = v3(v * (b * b + c * c) / 12.0, v * (a * a + c * c) / 12.0, v * (a * a + b * b) / 12.0);
        assert!(m.moments_c.approx_eq(ic, 1e-12), "{:?} vs {ic:?}", m.moments_c);
        assert!(m.products_c.len() < 1e-12);
        // Parallel axis: I_o = I_c + V (|c|² − c_i²); products ∫xy = V c_x c_y.
        let io = v3(ic.x + v * (cen.y * cen.y + cen.z * cen.z), ic.y + v * (cen.x * cen.x + cen.z * cen.z), ic.z + v * (cen.x * cen.x + cen.y * cen.y));
        assert!(m.moments.approx_eq(io, 1e-11));
        assert!(m.products.approx_eq(v3(v * cen.x * cen.y, v * cen.y * cen.z, v * cen.z * cen.x), 1e-11));
        let pm = [ic.z, ic.y, ic.x];
        let mut want = pm;
        want.sort_by(f64::total_cmp);
        for k in 0..3 {
            assert!(approx(m.principal_moments[k], want[k], 1e-12));
        }
        assert!(approx(m.gyration.x, (io.x / v).sqrt(), 1e-14));
    }

    #[test]
    fn cylinder_inertia_matches_polygon_formula() {
        // For a regular n-gon prism about its axis: Iz = V·r²/12·(2 + cos(2π/n)) ... use the n-gon polar moment.
        let (r, h, n) = (1.5, 4.0, 48usize);
        let s = Solid::cylinder(Vec3::ZERO, r, h, n).unwrap();
        let m = s.mass_props();
        // Polar second moment of a regular n-gon with circumradius r: J = n r⁴ sin(2π/n)(2 + cos(2π/n)) / 12.
        let tn = TAU / n as f64;
        let area = 0.5 * n as f64 * r * r * tn.sin();
        let j = n as f64 * r.powi(4) * tn.sin() * (2.0 + tn.cos()) / 12.0;
        assert!(approx(m.moments_c.z, j * h, 1e-13), "{} vs {}", m.moments_c.z, j * h);
        assert!(approx(m.moments_c.x, j / 2.0 * h + area * h * h * h / 12.0, 1e-13));
        // And against the round cylinder for many segments.
        let s = Solid::cylinder(Vec3::ZERO, r, h, 2048).unwrap();
        let m = s.mass_props();
        let v = PI * r * r * h;
        assert!(approx(m.moments_c.z, v * r * r / 2.0, 1e-5));
        assert!(approx(m.moments_c.x, v * (3.0 * r * r + h * h) / 12.0, 1e-5));
    }

    #[test]
    fn rotated_box_principal_axes() {
        let s = Solid::box_(v3(0.0, 0.0, 0.0), v3(1.0, 2.0, 4.0)).unwrap();
        let x = Xform3::rotate(v3(1.0, 2.0, 3.0), 0.7) * Xform3::translate(v3(3.0, 1.0, -2.0));
        let m0 = s.mass_props();
        let m1 = s.transform(&x).mass_props();
        for k in 0..3 {
            assert!(approx(m0.principal_moments[k], m1.principal_moments[k], 1e-12));
        }
        // The smallest moment is about the long (z) edge direction, rotated.
        let axis = x.apply_vec(Vec3::Z).norm();
        assert!(m1.principal_axes[0].dot(axis).abs() > 1.0 - 1e-12);
        assert!(approx(m1.principal_axes[0].cross(m1.principal_axes[1]).dot(m1.principal_axes[2]), 1.0, 1e-12));
    }

    #[test]
    fn eigen_random_matrices() {
        let mut rng = Rng::new(11);
        for _ in 0..100 {
            let mut a = [[0.0; 3]; 3];
            for i in 0..3 {
                for j in i..3 {
                    a[i][j] = rng.range(-5.0, 5.0);
                    a[j][i] = a[i][j];
                }
            }
            let (vals, vecs) = eigen_sym3(a);
            for k in 0..3 {
                let e = vecs[k];
                let ae = v3(
                    a[0][0] * e.x + a[0][1] * e.y + a[0][2] * e.z,
                    a[1][0] * e.x + a[1][1] * e.y + a[1][2] * e.z,
                    a[2][0] * e.x + a[2][1] * e.y + a[2][2] * e.z,
                );
                assert!(ae.approx_eq(e * vals[k], 1e-10));
            }
            assert!(vals[0] <= vals[1] && vals[1] <= vals[2]);
        }
    }
}
