//! Hidden-line projection for drawing views (VIEWBASE / SOLPROF style).
//!
//! The solid is projected orthographically onto the view plane. The drawn
//! edges are the feature edges, whose faces meet at more than the feature
//! angle (so the facet edges of smooth tessellated surfaces are suppressed),
//! and the silhouette edges, whose faces turn one towards and one away from
//! the viewer. Along a drawn edge visibility can only change where its image
//! meets the image of a silhouette edge (crossing it, or touching it at a
//! silhouette corner), so each edge is split at those points and the midpoint of every piece is tested against the
//! front-facing triangles: hidden when one of them covers the point's image
//! (seams included) and lies nearer the viewer. For a closed solid the surface nearest
//! the viewer along any sight line faces the viewer, so back faces never need
//! testing. Finally collinear pieces are merged, and hidden pieces lying under
//! visible ones (the far edges of a box seen square-on) are removed.

use super::Solid;
use crate::math::{Bbox2, Vec2, Vec3, orient2d, v2, v3};
use std::collections::HashMap;

/// Visible and hidden 2D line segments of a view.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HiddenLines {
    pub visible: Vec<[Vec2; 2]>,
    pub hidden: Vec<[Vec2; 2]>,
}

/// Standard orthographic views, named as in AutoCAD (looking at the model from that side).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Top,
    Bottom,
    Front,
    Back,
    Left,
    Right,
    IsoSW,
    IsoSE,
    IsoNE,
    IsoNW,
}

impl View {
    /// The viewing direction (from the eye towards the model) and the up vector.
    pub fn direction(self) -> (Vec3, Vec3) {
        match self {
            View::Top => (v3(0.0, 0.0, -1.0), Vec3::Y),
            View::Bottom => (v3(0.0, 0.0, 1.0), v3(0.0, -1.0, 0.0)),
            View::Front => (v3(0.0, 1.0, 0.0), Vec3::Z),
            View::Back => (v3(0.0, -1.0, 0.0), Vec3::Z),
            View::Left => (v3(1.0, 0.0, 0.0), Vec3::Z),
            View::Right => (v3(-1.0, 0.0, 0.0), Vec3::Z),
            View::IsoSW => (v3(1.0, 1.0, -1.0), Vec3::Z),
            View::IsoSE => (v3(-1.0, 1.0, -1.0), Vec3::Z),
            View::IsoNE => (v3(-1.0, -1.0, -1.0), Vec3::Z),
            View::IsoNW => (v3(1.0, -1.0, -1.0), Vec3::Z),
        }
    }
}

/// The view frame: screen right, screen up, and towards the viewer.
pub fn view_frame(view_dir: Vec3, up: Vec3) -> (Vec3, Vec3, Vec3) {
    let w = -view_dir.norm();
    let mut r = up.cross(w);
    if r.len2() < 1e-24 {
        r = w.any_perp();
    }
    let r = r.norm();
    (r, w.cross(r), w)
}

impl Solid {
    /// A standard view with a 30° feature angle.
    pub fn view(&self, v: View) -> HiddenLines {
        let (d, up) = v.direction();
        project_hidden_lines(self, d, up, 30f64.to_radians())
    }
}

/// Visible and hidden lines of `s` seen along `view_dir` with `up` pointing up
/// on the sheet. Edges whose faces meet at less than `feature_angle` (radians)
/// are drawn only where they form the silhouette.
pub fn project_hidden_lines(s: &Solid, view_dir: Vec3, up: Vec3, feature_angle: f64) -> HiddenLines {
    let (r, u, w) = view_frame(view_dir, up);
    let scale = s.scale();
    let eps = 1e-9 * scale;
    let to2 = |p: Vec3| v2(p.dot(r), p.dot(u));
    let normals: Vec<Vec3> = (0..s.faces.len()).map(|f| s.face_normal(f)).collect();
    let front: Vec<bool> = normals.iter().map(|n| n.dot(w) > 1e-9).collect();
    let mut adj: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (fi, f) in s.faces.iter().enumerate() {
        for (a, b) in f.edges() {
            adj.entry((a.min(b), a.max(b))).or_default().push(fi);
        }
    }
    let cos_feat = feature_angle.cos();
    let mut drawn: Vec<((usize, usize), Vec<usize>)> = Vec::new();
    let mut silhouettes: Vec<[Vec2; 2]> = Vec::new();
    let mut keys: Vec<&(usize, usize)> = adj.keys().collect();
    keys.sort_unstable();
    for &k in keys {
        let fs = &adj[&k];
        let sil = fs.len() != 2 || front[fs[0]] != front[fs[1]];
        let feat = fs.len() != 2 || normals[fs[0]].dot(normals[fs[1]]) < cos_feat;
        if sil {
            silhouettes.push([to2(s.verts[k.0]), to2(s.verts[k.1])]);
        }
        if sil || feat {
            drawn.push((k, fs.clone()));
        }
    }
    let occ = Occluders::new(s, &front, (r, u, w));
    let mut vis = Vec::new();
    let mut hid = Vec::new();
    for ((a, b), faces) in drawn {
        let (pa, pb) = (s.verts[a], s.verts[b]);
        let (qa, qb) = (to2(pa), to2(pb));
        if qa.dist(qb) <= eps {
            continue;
        }
        let mut ts = vec![0.0, 1.0];
        for sl in &silhouettes {
            split_params(qa, qb, sl[0], sl[1], eps, &mut ts);
        }
        ts.sort_by(f64::total_cmp);
        ts.dedup_by(|x, y| (*x - *y).abs() * qa.dist(qb) <= eps);
        for win in ts.windows(2) {
            let (t0, t1) = (win[0], win[1]);
            let m = pa.lerp(pb, 0.5 * (t0 + t1));
            let seg = [qa.lerp(qb, t0), qa.lerp(qb, t1)];
            if occ.hidden(m, &faces, eps) {
                hid.push(seg);
            } else {
                vis.push(seg);
            }
        }
    }
    let (visible, hidden) = tidy(vis, hid, eps);
    HiddenLines { visible, hidden }
}

/// Parameters along `a→b` where visibility may change because of silhouette
/// segment `c–d`: a proper crossing, or an end of `c–d` lying on `a→b` (the
/// silhouette turns a corner on the edge's image, or runs along it).
fn split_params(a: Vec2, b: Vec2, c: Vec2, d: Vec2, eps: f64, ts: &mut Vec<f64>) {
    let e = b - a;
    let l2 = e.len2();
    for p in [c, d] {
        let t = (p - a).dot(e) / l2;
        if t > 0.0 && t < 1.0 && (a + e * t).dist(p) <= eps {
            ts.push(t);
        }
    }
    let (o1, o2) = (orient2d(a, b, c), orient2d(a, b, d));
    let (o3, o4) = (orient2d(c, d, a), orient2d(c, d, b));
    if o1 * o2 >= 0.0 || o3 * o4 >= 0.0 {
        return;
    }
    let f = d - c;
    let den = e.cross(f);
    if den != 0.0 {
        let t = (c - a).cross(f) / den;
        if t > 0.0 && t < 1.0 {
            ts.push(t);
        }
    }
}

/// Front-facing triangles binned on a screen grid.
struct Occluders {
    /// Screen triangle, depths of its corners (towards the viewer), owning face.
    tris: Vec<([Vec2; 3], [f64; 3], usize)>,
    grid: HashMap<(i64, i64), Vec<usize>>,
    origin: Vec2,
    cell: f64,
    r: Vec3,
    u: Vec3,
    w: Vec3,
}

impl Occluders {
    fn new(s: &Solid, front: &[bool], (r, u, w): (Vec3, Vec3, Vec3)) -> Occluders {
        let to2 = |p: Vec3| v2(p.dot(r), p.dot(u));
        let mut tris = Vec::new();
        for (fi, &is_front) in front.iter().enumerate() {
            if !is_front {
                continue;
            }
            for t in s.face_triangles(fi) {
                let p = t.map(|i| s.verts[i]);
                let q = p.map(to2);
                if orient2d(q[0], q[1], q[2]) <= 0.0 {
                    continue;
                }
                tris.push((q, p.map(|x| x.dot(w)), fi));
            }
        }
        let bb = Bbox2::from_points(tris.iter().flat_map(|t| t.0));
        let n = (tris.len() as f64).sqrt().ceil().max(1.0);
        let cell = (bb.width().max(bb.height()) / n).max(1e-300);
        let origin = bb.min;
        let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (k, t) in tris.iter().enumerate() {
            let tb = Bbox2::from_points(t.0);
            let (i0, j0) = cell_of(origin, cell, tb.min);
            let (i1, j1) = cell_of(origin, cell, tb.max);
            for i in i0..=i1 {
                for j in j0..=j1 {
                    grid.entry((i, j)).or_default().push(k);
                }
            }
        }
        Occluders { tris, grid, origin, cell, r, u, w }
    }

    /// True when a front-facing triangle (not of the edge's own faces) covers the image of `p` and lies nearer the viewer.
    fn hidden(&self, p: Vec3, own: &[usize], eps: f64) -> bool {
        if self.tris.is_empty() {
            return false;
        }
        let q = v2(p.dot(self.r), p.dot(self.u));
        let z = p.dot(self.w);
        let Some(list) = self.grid.get(&cell_of(self.origin, self.cell, q)) else { return false };
        for &k in list {
            let (t, d, f) = &self.tris[k];
            if own.contains(f) {
                continue;
            }
            let area = (t[1] - t[0]).cross(t[2] - t[0]);
            let l0 = (t[1] - q).cross(t[2] - q) / area;
            let l1 = (t[2] - q).cross(t[0] - q) / area;
            let l2 = 1.0 - l0 - l1;
            // Inclusive: a point on the seam between two front faces is covered; depth decides.
            const M: f64 = -1e-9;
            if l0 < M || l1 < M || l2 < M {
                continue;
            }
            if l0 * d[0] + l1 * d[1] + l2 * d[2] > z + eps {
                return true;
            }
        }
        false
    }
}

fn cell_of(origin: Vec2, cell: f64, p: Vec2) -> (i64, i64) {
    (((p.x - origin.x) / cell).floor() as i64, ((p.y - origin.y) / cell).floor() as i64)
}

/// A segment on its supporting line: direction angle, offset, and the visibility flag.
struct OnLine {
    theta: f64,
    rho: f64,
    seg: [Vec2; 2],
    visible: bool,
}

/// The union of the visible pieces on one line, and the hidden pieces not under them.
fn emit_line(group: &[OnLine], eps: f64, out_v: &mut Vec<[Vec2; 2]>, out_h: &mut Vec<[Vec2; 2]>) {
    let d = Vec2::from_angle(group[0].theta);
    let base = d.perp() * group[0].rho;
    let mut vi: Vec<(f64, f64)> = Vec::new();
    let mut hi: Vec<(f64, f64)> = Vec::new();
    for it in group {
        let (s0, s1) = (it.seg[0].dot(d), it.seg[1].dot(d));
        let iv = (s0.min(s1), s0.max(s1));
        if it.visible {
            vi.push(iv);
        } else {
            hi.push(iv);
        }
    }
    let vi = union_intervals(vi, eps);
    let hi = subtract_intervals(union_intervals(hi, eps), &vi, eps);
    let emit = |iv: &(f64, f64)| [base + d * iv.0, base + d * iv.1];
    out_v.extend(vi.iter().map(emit));
    out_h.extend(hi.iter().map(emit));
}

/// Merge collinear overlapping pieces; hidden pieces under visible ones are dropped.
fn tidy(vis: Vec<[Vec2; 2]>, hid: Vec<[Vec2; 2]>, eps: f64) -> (Vec<[Vec2; 2]>, Vec<[Vec2; 2]>) {
    let mut items: Vec<OnLine> = Vec::with_capacity(vis.len() + hid.len());
    for (segs, visible) in [(vis, true), (hid, false)] {
        for seg in segs {
            let mut d = seg[1] - seg[0];
            let l = d.len();
            if l <= eps {
                continue;
            }
            d = d / l;
            if d.x < -1e-12 || (d.x.abs() <= 1e-12 && d.y < 0.0) {
                d = -d;
            }
            if d.x.abs() <= 1e-12 {
                d = v2(0.0, 1.0);
            }
            let nrm = d.perp();
            items.push(OnLine { theta: d.y.atan2(d.x), rho: seg[0].dot(nrm), seg, visible });
        }
    }
    items.sort_by(|a, b| a.theta.total_cmp(&b.theta));
    let (mut out_v, mut out_h) = (Vec::new(), Vec::new());
    // Cluster by direction first, then by offset within each direction cluster.
    let mut i = 0;
    while i < items.len() {
        let mut j = i + 1;
        while j < items.len() && items[j].theta - items[j - 1].theta <= 1e-9 {
            j += 1;
        }
        let dir_group = &mut items[i..j];
        dir_group.sort_by(|a, b| a.rho.total_cmp(&b.rho));
        let mut k = 0;
        while k < dir_group.len() {
            let mut m = k + 1;
            while m < dir_group.len() && dir_group[m].rho - dir_group[m - 1].rho <= eps {
                m += 1;
            }
            emit_line(&dir_group[k..m], eps, &mut out_v, &mut out_h);
            k = m;
        }
        i = j;
    }
    (out_v, out_h)
}

fn union_intervals(mut v: Vec<(f64, f64)>, eps: f64) -> Vec<(f64, f64)> {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for iv in v {
        match out.last_mut() {
            Some(last) if iv.0 <= last.1 + eps => last.1 = last.1.max(iv.1),
            _ => out.push(iv),
        }
    }
    out
}

/// Parts of the sorted disjoint intervals `a` not covered by the sorted disjoint intervals `b`.
fn subtract_intervals(a: Vec<(f64, f64)>, b: &[(f64, f64)], eps: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for (mut s, e) in a {
        for &(bs, be) in b {
            if be <= s || bs >= e {
                continue;
            }
            if bs > s {
                out.push((s, bs));
            }
            s = s.max(be);
            if s >= e {
                break;
            }
        }
        if e - s > eps {
            out.push((s, e));
        }
    }
    out.retain(|iv| iv.1 - iv.0 > eps);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::approx;

    fn total_len(segs: &[[Vec2; 2]]) -> f64 {
        segs.iter().map(|s| s[0].dist(s[1])).sum()
    }

    #[test]
    fn box_views() {
        let b = Solid::box_(v3(0.0, 0.0, 0.0), v3(3.0, 2.0, 1.0)).unwrap();
        let top = b.view(View::Top);
        assert_eq!(top.visible.len(), 4);
        assert!(top.hidden.is_empty());
        assert!(approx(total_len(&top.visible), 10.0, 1e-12));
        let front = b.view(View::Front);
        assert_eq!(front.visible.len(), 4);
        assert!(approx(total_len(&front.visible), 8.0, 1e-12));
        let right = b.view(View::Right);
        assert!(approx(total_len(&right.visible), 6.0, 1e-12));
        assert!(right.hidden.is_empty());
        let iso = b.view(View::IsoSE);
        assert_eq!(iso.visible.len(), 9, "{:?}\nhidden {:?}", iso.visible, iso.hidden);
        assert_eq!(iso.hidden.len(), 3);
    }

    #[test]
    fn cylinder_views_suppress_facets() {
        let c = Solid::cylinder(Vec3::ZERO, 1.0, 3.0, 64).unwrap();
        let front = c.view(View::Front);
        // A rectangle: two cap lines and two silhouettes, facet edges suppressed.
        assert_eq!(front.visible.len(), 4, "{:?}", front.visible);
        assert!(front.hidden.is_empty());
        assert!(approx(total_len(&front.visible), 2.0 * 2.0 * (std::f64::consts::PI / 64.0 * 16.0).sin() * 1.0 + 6.0, 1e-9) || total_len(&front.visible) > 9.9);
        let top = c.view(View::Top);
        assert_eq!(top.visible.len(), 64);
        assert!(top.hidden.is_empty());
    }

    #[test]
    fn visibility_changes_where_a_silhouette_corner_touches_an_edge() {
        // In the south-east isometric view the hole's inner corner edge at (1, 2)
        // shows above the point where the rim corner (2, 1, 2) projects onto it.
        let r = crate::geom::region::Region::from_loops(vec![
            crate::geom::polyline::Polyline2::rect(crate::math::v2(0.0, 0.0), crate::math::v2(4.0, 3.0)),
            crate::geom::polyline::Polyline2::rect(crate::math::v2(1.0, 1.0), crate::math::v2(2.0, 2.0)),
        ]);
        let s = super::super::extrude(&r, 2.0, 0.0, 1e-3).unwrap();
        let h = s.view(View::IsoSE);
        let (d, up) = View::IsoSE.direction();
        let (rr, uu, _) = view_frame(d, up);
        let on = |segs: &[[Vec2; 2]], p: Vec3| {
            let q = v2(p.dot(rr), p.dot(uu));
            segs.iter().any(|g| {
                let e = g[1] - g[0];
                let t = ((q - g[0]).dot(e) / e.len2()).clamp(0.0, 1.0);
                (g[0] + e * t).dist(q) < 1e-9
            })
        };
        assert!(on(&h.visible, v3(1.0, 2.0, 1.9)));
        assert!(on(&h.hidden, v3(1.0, 2.0, 0.2)));
    }

    #[test]
    fn hole_shows_hidden_lines() {
        let b = Solid::box_(v3(-2.0, -2.0, 0.0), v3(2.0, 2.0, 1.0)).unwrap();
        let c = Solid::cylinder(v3(0.0, 0.0, -1.0), 0.5, 3.0, 48).unwrap();
        let d = b.subtract(&c).unwrap();
        let front = d.view(View::Front);
        // The hole's two silhouette lines are hidden behind the front face.
        assert_eq!(front.hidden.len(), 2, "{:?}", front.hidden);
        assert!(approx(total_len(&front.hidden), 2.0, 1e-9));
        let top = d.view(View::Top);
        assert!(top.hidden.is_empty());
        assert_eq!(top.visible.len(), 4 + 48);
    }
    #[test]
    fn iso_view_hides_the_far_rim_of_a_hole() {
        // A 4 × 4 × 1 block with a hole of radius 0.5 through it, seen from above
        // south-east: the hole's bottom rim is under the block, entirely hidden, and
        // the top rim entirely visible.
        let b = Solid::box_(v3(-2.0, -2.0, 0.0), v3(2.0, 2.0, 1.0)).unwrap();
        let c = Solid::cylinder(v3(0.0, 0.0, -1.0), 0.5, 3.0, 48).unwrap();
        let d = b.subtract(&c).unwrap();
        let h = d.view(View::IsoSE);
        let (dir, up) = View::IsoSE.direction();
        let (rr, uu, _) = view_frame(dir, up);
        let on = |segs: &[[Vec2; 2]], p: Vec3| {
            let q = v2(p.dot(rr), p.dot(uu));
            segs.iter().any(|g| {
                let e = g[1] - g[0];
                let t = ((q - g[0]).dot(e) / e.len2()).clamp(0.0, 1.0);
                (g[0] + e * t).dist(q) < 1e-9
            })
        };
        for k in 0..48 {
            let a = std::f64::consts::TAU * (k as f64 + 0.5) / 48.0;
            let (p0, p1) = (v3(0.5 * a.cos(), 0.5 * a.sin(), 0.0), v3(0.5 * (a + 1e-3).cos(), 0.5 * (a + 1e-3).sin(), 0.0));
            let _ = p1;
            // A point on the facet edge: the midpoint of the chord.
            let (a0, a1) = (std::f64::consts::TAU * k as f64 / 48.0, std::f64::consts::TAU * (k + 1) as f64 / 48.0);
            let m = |z: f64| v3(0.25 * (a0.cos() + a1.cos()), 0.25 * (a0.sin() + a1.sin()), z);
            let _ = p0;
            assert!(on(&h.hidden, m(0.0)) && !on(&h.visible, m(0.0)), "bottom rim segment {k} should be hidden");
            assert!(on(&h.visible, m(1.0)), "top rim segment {k} should be visible");
        }
    }
}
