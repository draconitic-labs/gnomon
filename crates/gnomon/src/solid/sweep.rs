//! Solids from profiles: EXTRUDE, REVOLVE, SWEEP and LOFT.
//!
//! Profiles are [`Region`]s in the XY plane; arcs are flattened within the
//! chord tolerance `tol` and loops keep the region's orientation (outer
//! counter-clockwise, holes clockwise), so the material lies to the left of
//! every loop. That one rule fixes the orientation of all side faces: for a
//! loop edge `i → i+1` between two successive rings of the sweep, the face
//! `(r_k[i], r_k[i+1], r_{k+1}[i+1], r_{k+1}[i])` faces outward when ring
//! `k+1` lies further along the sweep direction.
//!
//! Every side face is exactly planar: extrusion and sweep faces are spanned by
//! two parallel lines, tapered extrusion offsets edges parallel to themselves,
//! and revolution faces are trapezoids between parallel chords.

use super::primitives::orient_outward;
use super::topo;
use super::{Face, Result, Solid, SolidError, newell};
use crate::geom::region::Region;
use crate::math::{Vec2, Vec3, Xform3, ocs_axes, polygon_area, v3};
use std::f64::consts::TAU;

/// The region's loops flattened to points, without repeated or collinear points.
fn profile_loops(region: &Region, tol: f64) -> Result<Vec<Vec<Vec2>>> {
    let tol = if tol > 0.0 { tol } else { 1e-3 * region.bbox().diag().max(1e-12) };
    let mut out = Vec::new();
    for l in &region.loops {
        let mut p = l.flatten(tol);
        let eps = 1e-12 * region.bbox().diag().max(1e-300);
        p.dedup_by(|a, b| a.approx_eq(*b, eps));
        while p.len() > 1 && p[0].approx_eq(*p.last().unwrap(), eps) {
            p.pop();
        }
        remove_collinear_2d(&mut p, eps);
        if p.len() >= 3 && polygon_area(&p).abs() > 0.0 {
            out.push(p);
        }
    }
    if out.is_empty() {
        return Err(SolidError::InvalidInput("profile has no closed loop with area".into()));
    }
    Ok(out)
}

fn remove_collinear_2d(p: &mut Vec<Vec2>, eps: f64) {
    let mut i = 0;
    while p.len() > 3 && i < p.len() {
        let n = p.len();
        let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        let d = c - a;
        let l = d.len();
        if l > 0.0 && (d.cross(b - a) / l).abs() <= eps && (b - a).dot(d) > 0.0 && (c - b).dot(d) > 0.0 {
            p.remove(i);
        } else {
            i += 1;
        }
    }
}

/// Each counter-clockwise loop with the clockwise loops directly inside it: (outer, holes).
fn group_loops(loops: &[Vec<Vec2>]) -> Vec<(usize, Vec<usize>)> {
    let areas: Vec<f64> = loops.iter().map(|l| polygon_area(l)).collect();
    let mut groups: Vec<(usize, Vec<usize>)> = (0..loops.len()).filter(|&i| areas[i] > 0.0).map(|i| (i, Vec::new())).collect();
    for h in (0..loops.len()).filter(|&i| areas[i] < 0.0) {
        let probe = loops[h][0];
        let mut best: Option<(usize, f64)> = None;
        for (g, &(o, _)) in groups.iter().enumerate() {
            if topo::winding(&loops[o], probe) != 0 && best.is_none_or(|(_, a)| areas[o] < a) {
                best = Some((g, areas[o]));
            }
        }
        if let Some((g, _)) = best {
            groups[g].1.push(h);
        }
    }
    groups
}

/// Builds a solid from rings of a swept profile.
struct Builder {
    verts: Vec<Vec3>,
    faces: Vec<Face>,
}

impl Builder {
    fn add(&mut self, p: Vec3) -> usize {
        self.verts.push(p);
        self.verts.len() - 1
    }
    /// Cap faces for one ring of every loop, reversed for the start cap.
    fn caps(&mut self, loops: &[Vec<Vec2>], ring: &[Vec<usize>], reverse: bool) {
        for (o, holes) in group_loops(loops) {
            let mut lps = vec![ring[o].clone()];
            lps.extend(holes.iter().map(|&h| ring[h].clone()));
            if reverse {
                for l in &mut lps {
                    l.reverse();
                }
            }
            self.faces.push(Face { loops: lps });
        }
    }
    /// The side face between ring `a` and ring `b` for edge `i → j`, dropping repeated (axis) vertices.
    fn side(&mut self, a: &[usize], b: &[usize], i: usize, j: usize) {
        let mut l = vec![a[i], a[j], b[j], b[i]];
        l.dedup();
        if l.len() > 1 && l[0] == *l.last().unwrap() {
            l.pop();
        }
        if l.len() >= 3 {
            self.faces.push(Face::new(l));
        }
    }
    fn finish(self) -> Solid {
        let mut s = Solid::new(self.verts, self.faces);
        orient_outward(&mut s);
        s
    }
}

/// Offset a closed loop by `d` to its left with mitred corners; `None` if an edge flips.
fn offset_loop(p: &[Vec2], d: f64) -> Option<Vec<Vec2>> {
    let n = p.len();
    let mut q = Vec::with_capacity(n);
    for i in 0..n {
        let e1 = (p[i] - p[(i + n - 1) % n]).norm();
        let e2 = (p[(i + 1) % n] - p[i]).norm();
        let (n1, n2) = (e1.perp(), e2.perp());
        let k = 1.0 + n1.dot(n2);
        if k < 1e-6 {
            return None;
        }
        q.push(p[i] + (n1 + n2) * (d / k));
    }
    for i in 0..n {
        let j = (i + 1) % n;
        if (q[j] - q[i]).dot(p[j] - p[i]) <= 0.0 {
            return None;
        }
    }
    Some(q)
}

/// EXTRUDE: the region (in the XY plane) extruded along z by `height`
/// (negative goes down). A positive `taper` angle (radians) slopes the sides
/// inward, as AutoCAD's taper angle does: every loop is offset towards the
/// material by |height|·tan(taper) at the top, with mitred corners.
pub fn extrude(region: &Region, height: f64, taper: f64, tol: f64) -> Result<Solid> {
    if !(height.abs() > 0.0) || !height.is_finite() {
        return Err(SolidError::InvalidInput(format!("extrusion height {height}")));
    }
    if !(taper.abs() < std::f64::consts::FRAC_PI_2) {
        return Err(SolidError::InvalidInput(format!("taper angle {taper}")));
    }
    let loops = profile_loops(region, tol)?;
    let d = height.abs() * taper.tan();
    let mut tops = Vec::with_capacity(loops.len());
    for l in &loops {
        let t = if d == 0.0 { Some(l.clone()) } else { offset_loop(l, d) };
        match t {
            Some(t) if polygon_area(&t).signum() == polygon_area(l).signum() => tops.push(t),
            _ => return Err(SolidError::InvalidInput("taper angle too large for the profile".into())),
        }
    }
    let mut b = Builder { verts: Vec::new(), faces: Vec::new() };
    let bottom: Vec<Vec<usize>> = loops.iter().map(|l| l.iter().map(|p| b.add(p.to3(0.0))).collect()).collect();
    let top: Vec<Vec<usize>> = tops.iter().map(|l| l.iter().map(|p| b.add(p.to3(height))).collect()).collect();
    b.caps(&loops, &bottom, true);
    b.caps(&loops, &top, false);
    for (bl, tl) in bottom.iter().zip(&top) {
        let n = bl.len();
        for i in 0..n {
            b.side(bl, tl, i, (i + 1) % n);
        }
    }
    Ok(b.finish())
}

/// REVOLVE: the region (in the XY plane) turned about the axis through
/// `axis_point` along `axis_dir` (both in the XY plane) by `angle` radians
/// (right-hand rule about `axis_dir`; |angle| ≥ 2π closes the solid), in
/// `segments` steps. The profile may touch the axis (those vertices are shared
/// by every step, and edges on the axis produce no faces) but not cross it.
pub fn revolve(region: &Region, axis_point: Vec2, axis_dir: Vec2, angle: f64, segments: usize, tol: f64) -> Result<Solid> {
    let dir = axis_dir.norm();
    if dir.len2() == 0.0 || !angle.is_finite() || angle == 0.0 {
        return Err(SolidError::InvalidInput("revolve needs an axis direction and a nonzero angle".into()));
    }
    let full = angle.abs() >= TAU - 1e-12;
    let n = segments.max(if full { 3 } else { 1 });
    let loops = profile_loops(region, tol)?;
    let size = region.bbox().diag().max(1e-300);
    let eps = 1e-12 * size;
    let side_of = |p: Vec2| dir.cross(p - axis_point);
    let (mut pos, mut neg) = (false, false);
    for p in loops.iter().flatten() {
        let s = side_of(*p);
        pos |= s > eps;
        neg |= s < -eps;
    }
    if pos && neg {
        return Err(SolidError::InvalidInput("profile crosses the revolution axis".into()));
    }
    let a3 = axis_point.to3(0.0);
    let d3 = dir.to3(0.0);
    let angle = if full { TAU * angle.signum() } else { angle };
    let steps = if full { n } else { n + 1 };
    let mut b = Builder { verts: Vec::new(), faces: Vec::new() };
    // rings[k][loop][i]: vertex of point i of loop at step k; axis points shared.
    let mut axis_ids: Vec<Vec<Option<usize>>> = Vec::new();
    for l in &loops {
        axis_ids.push(l.iter().map(|&p| if side_of(p).abs() <= eps { Some(b.add(axis_foot(p, axis_point, dir).to3(0.0))) } else { None }).collect());
    }
    let mut rings: Vec<Vec<Vec<usize>>> = Vec::with_capacity(steps);
    for k in 0..steps {
        let x = Xform3::rotate_about(a3, d3, angle * k as f64 / n as f64);
        let ring: Vec<Vec<usize>> = loops.iter().enumerate().map(|(li, l)| l.iter().enumerate().map(|(i, &p)| axis_ids[li][i].unwrap_or_else(|| b.add(x.apply(p.to3(0.0))))).collect()).collect();
        rings.push(ring);
    }
    if !full {
        b.caps(&loops, &rings[0], true);
        b.caps(&loops, &rings[n], false);
    }
    for k in 0..n {
        let (r0, r1) = (&rings[k], &rings[(k + 1) % steps]);
        for li in 0..loops.len() {
            let m = loops[li].len();
            for i in 0..m {
                let j = (i + 1) % m;
                if axis_ids[li][i].is_some() && axis_ids[li][j].is_some() {
                    continue;
                }
                b.side(&r0[li], &r1[li], i, j);
            }
        }
    }
    let s = b.finish();
    // A profile touching the axis at a lone vertex makes a pinch point; give each cone its own vertex.
    let s = if s.validate().nonmanifold_vertices > 0 { topo::split_nonmanifold(&s) } else { s };
    Ok(s)
}

fn axis_foot(p: Vec2, a: Vec2, d: Vec2) -> Vec2 {
    a + d * (p - a).dot(d)
}

/// SWEEP: the region swept along an open 3D polyline `path`. The profile's
/// XY plane is set perpendicular to the first path segment with its origin
/// at the path start, oriented by the arbitrary axis algorithm; the frame is
/// carried along by rotation-minimizing (parallel) transport, which for a
/// polyline is the smallest rotation at each corner. At corners the section is
/// cut by the bisecting (mitre) plane, so each straight run is a prism.
pub fn sweep(region: &Region, path: &[Vec3], tol: f64) -> Result<Solid> {
    let loops = profile_loops(region, tol)?;
    let eps = 1e-12 * crate::math::Bbox3::from_points(path.iter().copied()).diag().max(1e-300);
    let mut pts: Vec<Vec3> = Vec::new();
    for &p in path {
        if !p.is_finite() {
            return Err(SolidError::InvalidInput("non-finite path point".into()));
        }
        if pts.last().is_none_or(|q: &Vec3| !q.approx_eq(p, eps)) {
            pts.push(p);
        }
    }
    if pts.len() < 2 {
        return Err(SolidError::InvalidInput("sweep path needs two distinct points".into()));
    }
    let dirs: Vec<Vec3> = pts.windows(2).map(|w| (w[1] - w[0]).norm()).collect();
    // Frames per segment by parallel transport.
    let (u0, v0, _) = ocs_axes(dirs[0]);
    let mut frames = vec![(u0, v0)];
    for i in 1..dirs.len() {
        let (d0, d1) = (dirs[i - 1], dirs[i]);
        let c = d0.dot(d1);
        if c <= -1.0 + 1e-9 {
            return Err(SolidError::InvalidInput("sweep path turns back on itself".into()));
        }
        let k = d0.cross(d1);
        let (u, v) = frames[i - 1];
        let (u, v) = if k.len() > 1e-15 {
            let x = Xform3::rotate(k, k.len().atan2(c));
            (x.apply_vec(u).norm(), x.apply_vec(v).norm())
        } else {
            (u, v)
        };
        frames.push((u, v));
    }
    let mut b = Builder { verts: Vec::new(), faces: Vec::new() };
    let nseg = dirs.len();
    let mut rings: Vec<Vec<Vec<usize>>> = Vec::with_capacity(pts.len());
    for j in 0..pts.len() {
        let ring = loops
            .iter()
            .map(|l| {
                l.iter()
                    .map(|q| {
                        let p = if j == 0 || j == nseg {
                            let (u, v) = frames[j.min(nseg - 1)];
                            pts[j] + u * q.x + v * q.y
                        } else {
                            // Line of this profile point along segment j−1, cut by the mitre plane at pts[j].
                            let (u, v) = frames[j - 1];
                            let d = dirs[j - 1];
                            let m = (d + dirs[j]).norm();
                            let o = pts[j - 1] + u * q.x + v * q.y;
                            o + d * ((pts[j] - o).dot(m) / d.dot(m))
                        };
                        b.add(p)
                    })
                    .collect()
            })
            .collect();
        rings.push(ring);
    }
    b.caps(&loops, &rings[0], true);
    b.caps(&loops, &rings[nseg], false);
    for j in 0..nseg {
        for li in 0..loops.len() {
            let m = loops[li].len();
            for i in 0..m {
                b.side(&rings[j][li], &rings[j + 1][li], i, (i + 1) % m);
            }
        }
    }
    Ok(b.finish())
}

/// LOFT: a solid through two or more planar cross sections, each a closed
/// polygon in space (the first or last may be a single point, an apex).
/// Sections with fewer vertices than the largest get extra vertices on their
/// longest edges (existing corners are kept), windings are made to agree with
/// the loft direction, and each section is rotated to start at the vertex
/// closest to the previous section's start. Side quads that are planar stay
/// quads; others are split along their shorter diagonal.
pub fn loft(sections: &[Vec<Vec3>]) -> Result<Solid> {
    if sections.len() < 2 {
        return Err(SolidError::InvalidInput("loft needs at least two sections".into()));
    }
    let last = sections.len() - 1;
    for (i, s) in sections.iter().enumerate() {
        if s.iter().any(|p| !p.is_finite()) {
            return Err(SolidError::InvalidInput("non-finite section point".into()));
        }
        let apex = s.len() == 1 && (i == 0 || i == last);
        if !apex && s.len() < 3 {
            return Err(SolidError::InvalidInput(format!("section {i} needs at least 3 points")));
        }
    }
    let size = crate::math::Bbox3::from_points(sections.iter().flatten().copied()).diag().max(1e-300);
    let tol = 1e-9 * size;
    let nmax = sections.iter().map(|s| s.len()).max().unwrap();
    let centroid = |s: &[Vec3]| s.iter().fold(Vec3::ZERO, |a, &p| a + p) / s.len() as f64;
    let mut secs: Vec<Vec<Vec3>> = Vec::with_capacity(sections.len());
    for (i, s) in sections.iter().enumerate() {
        if s.len() == 1 {
            secs.push(s.clone());
            continue;
        }
        let n = newell(s.iter().copied());
        if n.len() <= 0.0 {
            return Err(SolidError::InvalidInput(format!("section {i} has no area")));
        }
        let nn = n.norm();
        let c = centroid(s);
        if s.iter().any(|&p| (p - c).dot(nn).abs() > 1e-6 * size) {
            return Err(SolidError::InvalidInput(format!("section {i} is not planar")));
        }
        secs.push(resample(s, nmax));
    }
    // Winding: every section's normal along the local loft direction.
    let cents: Vec<Vec3> = secs.iter().map(|s| centroid(s)).collect();
    for i in 0..secs.len() {
        if secs[i].len() == 1 {
            continue;
        }
        let dir = if i < last { cents[i + 1] - cents[i] } else { cents[i] - cents[i - 1] };
        let n = newell(secs[i].iter().copied());
        let flip = if dir.len() > tol {
            n.dot(dir) < 0.0
        } else if i > 0 && secs[i - 1].len() > 1 {
            n.dot(newell(secs[i - 1].iter().copied())) < 0.0
        } else {
            false
        };
        if flip {
            secs[i].reverse();
        }
    }
    // Start alignment.
    for i in 1..secs.len() {
        if secs[i].len() == 1 || secs[i - 1].len() == 1 {
            continue;
        }
        let (ca, cb) = (cents[i - 1], cents[i]);
        let n = secs[i].len();
        let best = (0..n)
            .min_by(|&r, &q| {
                let cost = |r: usize| (0..n).map(|k| ((secs[i - 1][k] - ca) - (secs[i][(k + r) % n] - cb)).len2()).sum::<f64>();
                cost(r).total_cmp(&cost(q))
            })
            .unwrap();
        secs[i].rotate_left(best);
    }
    let mut b = Builder { verts: Vec::new(), faces: Vec::new() };
    let rings: Vec<Vec<usize>> = secs.iter().map(|s| s.iter().map(|&p| b.add(p)).collect()).collect();
    if rings[0].len() > 1 {
        b.faces.push(Face::new(rings[0].iter().rev().copied().collect()));
    }
    if rings[last].len() > 1 {
        b.faces.push(Face::new(rings[last].clone()));
    }
    for k in 0..last {
        let (ra, rb) = (&rings[k], &rings[k + 1]);
        let n = ra.len().max(rb.len());
        for i in 0..n {
            let j = (i + 1) % n;
            let at = |r: &Vec<usize>, i: usize| if r.len() == 1 { r[0] } else { r[i] };
            let q = [at(ra, i), at(ra, j), at(rb, j), at(rb, i)];
            let mut l = q.to_vec();
            l.dedup();
            if l.len() == 3 || is_planar(&b.verts, &l, tol) {
                b.faces.push(Face::new(l));
            } else {
                let p = |i: usize| b.verts[q[i]];
                if p(0).dist(p(2)) <= p(1).dist(p(3)) {
                    b.faces.push(Face::new(vec![q[0], q[1], q[2]]));
                    b.faces.push(Face::new(vec![q[0], q[2], q[3]]));
                } else {
                    b.faces.push(Face::new(vec![q[0], q[1], q[3]]));
                    b.faces.push(Face::new(vec![q[1], q[2], q[3]]));
                }
            }
        }
    }
    Ok(b.finish())
}

fn is_planar(verts: &[Vec3], l: &[usize], tol: f64) -> bool {
    let n = newell(l.iter().map(|&i| verts[i]));
    if n.len() == 0.0 {
        return false;
    }
    let n = n.norm();
    let d = n.dot(verts[l[0]]);
    l.iter().all(|&i| (n.dot(verts[i]) - d).abs() <= tol)
}

/// Insert points on the longest edges until the polygon has `n` vertices.
fn resample(s: &[Vec3], n: usize) -> Vec<Vec3> {
    let m = s.len();
    if m >= n {
        return s.to_vec();
    }
    // Distribute the extra points over the edges in proportion to length (largest remainder).
    let lens: Vec<f64> = (0..m).map(|i| s[i].dist(s[(i + 1) % m])).collect();
    let total: f64 = lens.iter().sum();
    let extra = n - m;
    let mut cnt: Vec<usize> = lens.iter().map(|l| ((l / total) * extra as f64).floor() as usize).collect();
    let mut left = extra - cnt.iter().sum::<usize>();
    while left > 0 {
        let i = (0..m).max_by(|&a, &b| (lens[a] / (cnt[a] + 1) as f64).total_cmp(&(lens[b] / (cnt[b] + 1) as f64))).unwrap();
        cnt[i] += 1;
        left -= 1;
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..m {
        let (a, b) = (s[i], s[(i + 1) % m]);
        out.push(a);
        for k in 1..=cnt[i] {
            out.push(a.lerp(b, k as f64 / (cnt[i] + 1) as f64));
        }
    }
    out
}

/// A closed polygon (in the XY plane) as a loft section placed by a map.
pub fn section_points(poly: &[Vec2], x: &Xform3) -> Vec<Vec3> {
    poly.iter().map(|p| x.apply(v3(p.x, p.y, 0.0))).collect()
}

/// The 2D points of a regular polygon, handy for loft sections and tests.
pub fn regular_polygon(c: Vec2, r: f64, n: usize, start_angle: f64) -> Vec<Vec2> {
    (0..n).map(|i| c + Vec2::from_angle(start_angle + TAU * i as f64 / n as f64) * r).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::polyline::Polyline2;
    use crate::math::{approx, v2};
    use std::f64::consts::PI;

    fn check(s: &Solid) -> f64 {
        let r = s.validate();
        assert!(r.is_valid(), "{r}");
        r.volume
    }

    fn ngon_area(n: usize, r: f64) -> f64 {
        0.5 * n as f64 * r * r * (TAU / n as f64).sin()
    }

    fn square_with_hole() -> Region {
        Region::from_loops(vec![Polyline2::rect(v2(0.0, 0.0), v2(4.0, 3.0)), Polyline2::rect(v2(1.0, 1.0), v2(2.0, 2.0))])
    }

    #[test]
    fn extrude_region_with_hole() {
        let r = square_with_hole();
        let s = extrude(&r, 2.5, 0.0, 1e-3).unwrap();
        assert!(approx(check(&s), 11.0 * 2.5, 1e-14));
        assert_eq!(s.validate().genus, 1);
        assert_eq!(s.faces.len(), 2 + 8);
        let s = extrude(&r, -2.5, 0.0, 1e-3).unwrap();
        assert!(approx(check(&s), 11.0 * 2.5, 1e-14));
        assert!(s.bbox().min.z < -2.0);
    }

    #[test]
    fn extrude_circle_with_arcs() {
        let r = Region::circle(v2(1.0, 1.0), 2.0);
        let s = extrude(&r, 1.0, 0.0, 1e-4).unwrap();
        let v = check(&s);
        assert!((v - PI * 4.0).abs() / (PI * 4.0) < 1e-4);
    }

    #[test]
    fn tapered_extrusion_is_a_frustum() {
        // Square 2x2 tapered so the top is 1x1: a square frustum.
        let r = Region::rect(v2(-1.0, -1.0), v2(1.0, 1.0));
        let h = 2.0;
        let taper = (0.5f64 / h).atan();
        let s = extrude(&r, h, taper, 1e-3).unwrap();
        let v = check(&s);
        assert!(approx(v, h / 3.0 * (4.0 + 1.0 + 2.0), 1e-13), "{v}");
        // A hole grows under an inward taper.
        let s = extrude(&square_with_hole(), 1.0, 0.2, 1e-3).unwrap();
        check(&s);
        assert!(extrude(&r, h, 1.2, 1e-3).is_err());
    }

    #[test]
    fn revolve_rectangle_exact() {
        // Rectangle [r1, r2] × [0, h] about the y axis: polygonal annular cylinder.
        let (r1, r2, h) = (1.0, 2.5, 3.0);
        let r = Region::rect(v2(r1, 0.0), v2(r2, h));
        for &n in &[3usize, 8, 64] {
            let s = revolve(&r, v2(0.0, 0.0), v2(0.0, 1.0), TAU, n, 1e-3).unwrap();
            let v = check(&s);
            let want = 0.5 * n as f64 * (TAU / n as f64).sin() * (r2 * r2 - r1 * r1) * h;
            assert!(approx(v, want, 1e-13), "{n}: {v} vs {want}");
            assert_eq!(s.validate().genus, 1);
        }
    }

    #[test]
    fn revolve_touching_axis_and_partial() {
        // Rectangle on the axis: a cylinder (no degenerate faces at the axis).
        let r = Region::rect(v2(0.0, 0.0), v2(1.0, 2.0));
        let n = 32;
        let s = revolve(&r, v2(0.0, 0.0), v2(0.0, 1.0), TAU, n, 1e-3).unwrap();
        assert!(approx(check(&s), ngon_area(n, 1.0) * 2.0, 1e-13));
        assert_eq!(s.validate().genus, 0);
        // Quarter turn of the same: Pappus with the polygonal factor n·sin(Δθ)·A·x̄.
        let s = revolve(&r, v2(0.0, 0.0), v2(0.0, 1.0), PI / 2.0, 8, 1e-3).unwrap();
        let want = 8.0 * (PI / 16.0).sin() * 2.0 * 0.5;
        assert!(approx(check(&s), want, 1e-13));
        // Negative angle and profile on the other side.
        let r2 = Region::rect(v2(-3.0, 0.0), v2(-1.0, 1.0));
        let s = revolve(&r2, v2(0.0, 0.0), v2(0.0, 1.0), -2.0, 10, 1e-3).unwrap();
        let want = 10.0 * (0.2f64).sin() * 2.0 * 2.0;
        assert!(approx(check(&s), want, 1e-13));
        // Triangle touching the axis at one vertex: pinch point split.
        let tri = Region::from_loops(vec![Polyline2::from_points(&[v2(0.0, 0.0), v2(1.0, -1.0), v2(1.0, 1.0)], true)]);
        let s = revolve(&tri, v2(0.0, 0.0), v2(0.0, 1.0), TAU, 24, 1e-3).unwrap();
        check(&s);
        // Crossing the axis is refused.
        let bad = Region::rect(v2(-1.0, 0.0), v2(1.0, 1.0));
        assert!(revolve(&bad, v2(0.0, 0.0), v2(0.0, 1.0), TAU, 8, 1e-3).is_err());
    }

    #[test]
    fn revolve_circle_pappus() {
        let (rr, r) = (3.0, 1.0);
        let reg = Region::circle(v2(rr, 0.0), r);
        let s = revolve(&reg, v2(0.0, 0.0), v2(0.0, 1.0), TAU, 512, 1e-5).unwrap();
        let v = check(&s);
        let pappus = TAU * rr * PI * r * r;
        assert!(((v - pappus) / pappus).abs() < 1e-4, "{v} vs {pappus}");
    }

    #[test]
    fn sweep_straight_and_bent() {
        let r = Region::rect(v2(-0.5, -0.5), v2(0.5, 0.5));
        let s = sweep(&r, &[v3(0.0, 0.0, 0.0), v3(0.0, 0.0, 3.0)], 1e-3).unwrap();
        assert!(approx(check(&s), 3.0, 1e-14));
        // L-shaped path: two mitred prisms; volume = area × centreline length.
        let path = [v3(0.0, 0.0, 0.0), v3(4.0, 0.0, 0.0), v3(4.0, 5.0, 0.0)];
        let s = sweep(&r, &path, 1e-3).unwrap();
        assert!(approx(check(&s), 9.0, 1e-13), "{}", s.volume());
        // A helix-like 3D path: valid, volume ≈ area × length for a small profile.
        let mut path = Vec::new();
        for i in 0..=40 {
            let t = i as f64 * 0.15;
            path.push(v3(5.0 * t.cos(), 5.0 * t.sin(), 0.8 * t));
        }
        let small = Region::circle(v2(0.0, 0.0), 0.3);
        let s = sweep(&small, &path, 1e-3).unwrap();
        let v = check(&s);
        let len: f64 = path.windows(2).map(|w| w[0].dist(w[1])).sum();
        let area = crate::math::polygon_area(&small.loops[0].flatten(1e-3));
        assert!(((v - area * len) / (area * len)).abs() < 2e-3, "{v} vs {}", area * len);
    }

    #[test]
    fn loft_frustum_and_resampling() {
        let sq = |s: f64, z: f64| vec![v3(-s, -s, z), v3(s, -s, z), v3(s, s, z), v3(-s, s, z)];
        let s = loft(&[sq(1.0, 0.0), sq(0.5, 2.0)]).unwrap();
        assert!(approx(check(&s), 2.0 / 3.0 * (4.0 + 1.0 + 2.0), 1e-13));
        assert_eq!(s.faces.len(), 6);
        // Square to octagon to point.
        let oct: Vec<Vec3> = regular_polygon(v2(0.0, 0.0), 1.0, 8, 0.0).iter().map(|p| p.to3(1.0)).collect();
        let s = loft(&[sq(1.0, 0.0), oct, vec![v3(0.0, 0.0, 3.0)]]).unwrap();
        check(&s);
        // Opposite windings are fixed.
        let mut top = sq(1.0, 1.0);
        top.reverse();
        let s = loft(&[sq(1.0, 0.0), top]).unwrap();
        assert!(approx(check(&s), 4.0, 1e-13));
    }
}
