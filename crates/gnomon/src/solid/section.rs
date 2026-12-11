//! Plane sections (SECTION) and slicing (SLICE).
//!
//! A section is traced topologically. Every vertex is put on one side of the
//! plane (vertices within the tolerance count as on the positive side: a
//! consistent symbolic perturbation, the plane moved infinitesimally down, that
//! leaves no vertex on the plane), so the plane crosses edges transversally. Each crossed edge yields one point,
//! shared by both faces of the edge. Within a face the crossings along the
//! direction `normal × face normal` alternate entry, exit, so consecutive
//! pairs are the face's section segments, already oriented with the material
//! on their left as seen from the positive side. Segments chain into loops
//! through their shared edge points, with no distance tolerance involved.

use super::{Result, Solid, SolidError};
use crate::math::{Vec2, Vec3, Xform3, ocs_axes, v2, v3};
use std::collections::HashMap;

/// The map from plane coordinates (x, y, height above the plane) to world
/// coordinates for the plane through `origin` with `normal`: the axes follow
/// AutoCAD's arbitrary axis algorithm.
pub fn section_frame(origin: Vec3, normal: Vec3) -> Xform3 {
    let (u, v, n) = ocs_axes(normal);
    Xform3::from_frame(origin, u, v, n)
}

/// The cross section of `s` by the plane through `origin` with `normal`, as
/// polygons in the plane's frame ([`section_frame`]): outer loops
/// counter-clockwise seen from the side the normal points to, holes clockwise.
/// A face lying in the plane belongs to the section when the solid is on the
/// plane's negative side.
pub fn section(s: &Solid, origin: Vec3, normal: Vec3) -> Vec<Vec<Vec2>> {
    let (u, v, n) = ocs_axes(normal);
    let scale = s.scale();
    let tol = 1e-12 * scale;
    let dist: Vec<f64> = s.verts.iter().map(|&p| (p - origin).dot(n)).collect();
    let above = |i: usize| dist[i] >= -tol;
    let on = |i: usize| dist[i].abs() <= tol;
    // Segments keyed by the edges they start and end on.
    let mut next: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
    let mut points: HashMap<(usize, usize), Vec3> = HashMap::new();
    for (fi, f) in s.faces.iter().enumerate() {
        let fnrm = s.face_normal(fi);
        let dir = n.cross(fnrm);
        if dir.len2() == 0.0 {
            continue;
        }
        // Crossings ordered along dir. Every crossing next to a vertex on the
        // plane is that vertex itself; the perturbation (the plane moved
        // infinitesimally below such vertices) orders them by the rate at
        // which the perturbed crossing moves along dir.
        let mut xs: Vec<(f64, f64, (usize, usize))> = Vec::new();
        for (a, b) in f.edges() {
            if above(a) == above(b) {
                continue;
            }
            let (lo, hi) = if above(a) { (b, a) } else { (a, b) };
            let (p, slope) = if on(hi) {
                (s.verts[hi], (s.verts[lo] - s.verts[hi]).dot(dir) / -dist[lo])
            } else {
                let t = dist[lo] / (dist[lo] - dist[hi]);
                (s.verts[lo].lerp(s.verts[hi], t), 0.0)
            };
            let key = (a.min(b), a.max(b));
            points.insert(key, p);
            xs.push((p.dot(dir), slope, key));
        }
        xs.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.total_cmp(&q.1)));
        for pair in xs.chunks_exact(2) {
            next.insert(pair[0].2, pair[1].2);
        }
    }
    let mut loops = Vec::new();
    let mut keys: Vec<(usize, usize)> = next.keys().copied().collect();
    keys.sort_unstable();
    let mut used: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
    for k0 in keys {
        if used.contains(&k0) {
            continue;
        }
        let mut lp = Vec::new();
        let mut k = k0;
        while used.insert(k) {
            let p = points[&k] - origin;
            lp.push(v2(p.dot(u), p.dot(v)));
            match next.get(&k) {
                Some(&nk) => k = nk,
                None => break,
            }
        }
        remove_collinear(&mut lp, 1e-12 * scale);
        if lp.len() >= 3 {
            loops.push(lp);
        }
    }
    loops
}

fn remove_collinear(p: &mut Vec<Vec2>, eps: f64) {
    let mut i = 0;
    while p.len() > 3 && i < p.len() {
        let n = p.len();
        let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        let d = c - a;
        let l = d.len();
        if a.approx_eq(b, eps) || (l > 0.0 && (d.cross(b - a) / l).abs() <= eps && (b - a).dot(d) >= 0.0 && (c - b).dot(d) >= 0.0) {
            p.remove(i);
        } else {
            i += 1;
        }
    }
}

/// SLICE: cut a solid by the plane through `origin` with `normal` into the
/// part on the side the normal points to and the part on the other side.
/// Either part may be empty. The cut is a boolean with a half-space box, so
/// faces already lying in the plane are handled like any coplanar case.
pub fn slice(s: &Solid, origin: Vec3, normal: Vec3) -> Result<(Solid, Solid)> {
    if normal.len2() == 0.0 || !normal.is_finite() || !origin.is_finite() {
        return Err(SolidError::InvalidInput("slice needs a finite plane with a normal".into()));
    }
    if s.is_empty() {
        return Ok((Solid::default(), Solid::default()));
    }
    let bb = s.bbox();
    let l = 2.0 * (bb.diag() + bb.center().dist(origin)) + 1.0;
    let half = Solid::box_(v3(-l, -l, 0.0), v3(l, l, l))?.transform(&section_frame(origin, normal));
    Ok((s.intersect(&half)?, s.subtract(&half)?))
}

impl Solid {
    /// See [`section`].
    pub fn section(&self, origin: Vec3, normal: Vec3) -> Vec<Vec<Vec2>> {
        section(self, origin, normal)
    }
    /// See [`slice`](fn@slice).
    pub fn slice(&self, origin: Vec3, normal: Vec3) -> Result<(Solid, Solid)> {
        slice(self, origin, normal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::polyline::Polyline2;
    use crate::geom::region::Region;
    use crate::math::{approx, polygon_area};
    use std::f64::consts::TAU;

    fn total_area(loops: &[Vec<Vec2>]) -> f64 {
        loops.iter().map(|l| polygon_area(l)).sum()
    }

    #[test]
    fn box_sections() {
        let b = Solid::box_(v3(0.0, 0.0, 0.0), v3(2.0, 3.0, 4.0)).unwrap();
        let s = section(&b, v3(0.0, 0.0, 1.0), Vec3::Z);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].len(), 4);
        assert!(approx(total_area(&s), 6.0, 1e-14));
        // Oblique plane through the centre.
        let s = section(&b, v3(1.0, 1.5, 2.0), v3(1.0, 1.0, 1.0));
        assert_eq!(s.len(), 1);
        assert!(total_area(&s) > 0.0);
        // Exactly at the top face (solid below the plane): the whole face.
        let s = section(&b, v3(0.0, 0.0, 4.0), Vec3::Z);
        assert!(approx(total_area(&s), 6.0, 1e-14));
        // Outside: nothing.
        assert!(section(&b, v3(0.0, 0.0, 5.0), Vec3::Z).is_empty());
    }

    #[test]
    fn section_with_hole_is_oriented() {
        let r = Region::from_loops(vec![Polyline2::rect(v2(0.0, 0.0), v2(4.0, 4.0)), Polyline2::rect(v2(1.0, 1.0), v2(3.0, 3.0))]);
        let s = super::super::extrude(&r, 2.0, 0.0, 1e-3).unwrap();
        let sec = section(&s, v3(0.0, 0.0, 1.0), Vec3::Z);
        assert_eq!(sec.len(), 2);
        let areas: Vec<f64> = sec.iter().map(|l| polygon_area(l)).collect();
        assert!(areas.iter().any(|&a| approx(a, 16.0, 1e-13)));
        assert!(areas.iter().any(|&a| approx(a, -4.0, 1e-13)));
        // Section across the hole (vertical plane through the middle): two rectangles.
        let sec = section(&s, v3(2.0, 2.0, 0.0), Vec3::X);
        assert_eq!(sec.len(), 2);
        assert!(approx(total_area(&sec), 4.0, 1e-13));
    }

    #[test]
    fn planes_through_vertices() {
        // Through the apex and two base vertices of a cone.
        let c = Solid::cone(Vec3::ZERO, 1.0, 0.0, 2.0, 32).unwrap();
        assert!(approx(total_area(&section(&c, Vec3::ZERO, Vec3::X)), 2.0, 1e-12));
        assert!(approx(total_area(&section(&c, Vec3::ZERO, Vec3::Y)), 2.0, 1e-12));
        let p = Solid::pyramid(Vec3::ZERO, 1.0, 0.0, 1.5, 6).unwrap();
        assert!(approx(total_area(&section(&p, Vec3::ZERO, Vec3::X)), 3f64.sqrt() * 0.75, 1e-12));
        // Through the axis (the y axis) of a revolved cylinder: every axis vertex lies on the plane.
        let r = super::super::revolve(&Region::rect(v2(0.0, 0.0), v2(1.0, 2.0)), v2(0.0, 0.0), v2(0.0, 1.0), TAU, 40, 1e-3).unwrap();
        for n in [Vec3::X, Vec3::Z, v3(1.0, 0.0, 1.0)] {
            let sec = section(&r, v3(0.0, 1.0, 0.0), n);
            assert_eq!(sec.len(), 1);
            assert!(approx(total_area(&sec), 4.0, 1e-12), "{n:?}");
        }
        // Through the equator vertices of a sphere and a void.
        let h = Solid::sphere(Vec3::ZERO, 2.0, 32, 16).unwrap().subtract(&Solid::sphere(Vec3::ZERO, 1.5, 24, 12).unwrap()).unwrap();
        let sec = section(&h, Vec3::ZERO, Vec3::X);
        assert_eq!(sec.len(), 2);
        assert!(total_area(&sec) > 5.0 && total_area(&sec) < 5.5);
    }

    #[test]
    fn sphere_section_area() {
        let n = 64;
        let s = Solid::sphere(Vec3::ZERO, 1.0, n, 32).unwrap();
        let sec = section(&s, Vec3::ZERO, Vec3::Z);
        // The equator ring is a regular n-gon of radius 1.
        assert!(approx(total_area(&sec), 0.5 * n as f64 * (TAU / n as f64).sin(), 1e-13));
    }

    #[test]
    fn slices_add_up() {
        let s = Solid::sphere(v3(1.0, 1.0, 1.0), 1.0, 24, 12).unwrap();
        for (o, n) in [(v3(1.0, 1.0, 1.2), v3(0.0, 0.0, 1.0)), (v3(0.7, 1.0, 1.0), v3(1.0, 0.4, -0.2)), (v3(1.0, 1.0, 1.0), v3(0.0, 1.0, 0.0))] {
            let (p, q) = slice(&s, o, n).unwrap();
            let (rp, rq) = (p.validate(), q.validate());
            assert!(rp.is_valid() && rq.is_valid(), "{rp}\n{rq}");
            assert!(approx(rp.volume + rq.volume, s.volume(), 1e-12));
            assert!(p.mass_props().centroid.dot(n) > q.mass_props().centroid.dot(n));
        }
        let b = Solid::box_(v3(0.0, 0.0, 0.0), v3(1.0, 1.0, 1.0)).unwrap();
        let (p, q) = slice(&b, v3(0.0, 0.0, 1.0), Vec3::Z).unwrap();
        assert!(p.is_empty());
        assert!(approx(q.volume(), 1.0, 1e-12));
        let (p, q) = slice(&b, v3(0.0, 0.0, 0.25), Vec3::Z).unwrap();
        assert!(approx(p.volume(), 0.75, 1e-12) && approx(q.volume(), 0.25, 1e-12));
        assert_eq!(p.faces.len(), 6);
    }
}
