//! Polyhedral solids: closed, oriented 2-manifold boundary representations.
//!
//! A [`Solid`] is a shared vertex list and a list of planar polygonal faces.
//! Each [`Face`] has one outer loop, counter-clockwise when seen from outside
//! the material (so the right-hand rule gives the outward normal), and any
//! number of hole loops, clockwise from the same side. Loops index into the
//! vertex list. Edges are implicit: two consecutive loop vertices. A valid
//! solid uses every directed edge exactly once and its reverse exactly once
//! (see [`Solid::validate`]).
//!
//! The submodules build solids ([`primitives`], [`sweep`](mod@sweep)), combine them
//! ([`csg`]), measure them ([`massprops`]), cut them ([`section`](mod@section)) and draw them
//! ([`hlr`]). [`topo`] holds the cleanup passes the operations share.

pub mod csg;
pub mod hlr;
pub mod massprops;
pub mod primitives;
pub mod section;
pub(crate) mod spatial;
pub mod sweep;
pub mod topo;
pub mod triangulate;

pub use csg::BoolOp3;
pub use hlr::{HiddenLines, View, project_hidden_lines};
pub use massprops::MassProps;
pub use section::{section, slice};
pub use sweep::{extrude, loft, revolve, sweep};

use crate::math::predicates::orient3d;
use crate::math::{Bbox3, Rng, Vec2, Vec3, Xform3, orient2d, v2, v3};
use std::collections::HashMap;
use std::fmt;

/// A planar face: `loops[0]` is the outer boundary, the rest are holes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Face {
    pub loops: Vec<Vec<usize>>,
}

impl Face {
    /// A face without holes.
    pub fn new(outer: Vec<usize>) -> Face {
        Face { loops: vec![outer] }
    }
    pub fn with_holes(outer: Vec<usize>, holes: Vec<Vec<usize>>) -> Face {
        let mut loops = vec![outer];
        loops.extend(holes);
        Face { loops }
    }
    pub fn outer(&self) -> &[usize] {
        &self.loops[0]
    }
    pub fn holes(&self) -> &[Vec<usize>] {
        &self.loops[1..]
    }
    /// The directed edges of all loops.
    pub fn edges(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.loops.iter().flat_map(|l| (0..l.len()).map(move |i| (l[i], l[(i + 1) % l.len()])))
    }
    fn reverse(&mut self) {
        for l in &mut self.loops {
            l.reverse();
        }
    }
}

/// A closed polyhedral solid.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Solid {
    pub verts: Vec<Vec3>,
    pub faces: Vec<Face>,
}

/// Why a solid operation could not produce a result.
#[derive(Clone, Debug, PartialEq)]
pub enum SolidError {
    /// The arguments describe no solid (zero size, too few points, a profile crossing the axis…).
    InvalidInput(String),
    /// The operation ran but its result failed validation.
    InvalidResult(String),
    /// A file could not be read.
    Parse(String),
}

impl fmt::Display for SolidError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SolidError::InvalidInput(s) => write!(f, "invalid input: {s}"),
            SolidError::InvalidResult(s) => write!(f, "invalid result: {s}"),
            SolidError::Parse(s) => write!(f, "parse error: {s}"),
        }
    }
}

impl std::error::Error for SolidError {}

pub type Result<T> = std::result::Result<T, SolidError>;

/// Newell's vector of a closed loop: twice its vector area. Exact for planar
/// loops of any shape and the least-squares normal direction for slightly
/// non-planar ones.
pub fn newell(pts: impl IntoIterator<Item = Vec3>) -> Vec3 {
    let pts: Vec<Vec3> = pts.into_iter().collect();
    let n = pts.len();
    let mut s = Vec3::ZERO;
    if n < 3 {
        return s;
    }
    // Relative to the first point to limit cancellation far from the origin.
    let o = pts[0];
    for i in 1..n - 1 {
        s += (pts[i] - o).cross(pts[i + 1] - o);
    }
    s
}

/// An orthonormal frame `(u, v)` spanning the plane with unit normal `n`, with `u × v = n`.
pub fn plane_frame(n: Vec3) -> (Vec3, Vec3) {
    let u = n.any_perp();
    (u, n.cross(u))
}

/// Winding number of the closed triangle surface `tris` (indices into `pos`)
/// around `p`, counted by signed crossings of random rays. Every crossing is
/// decided by the exact [`orient3d`] predicate; a ray that meets a triangle
/// edge or vertex is replaced by another. `None` when `p` lies on the surface.
pub(crate) fn ray_winding(pos: &[Vec3], tris: &[[usize; 3]], p: Vec3, rng: &mut Rng) -> Option<i32> {
    let bb = Bbox3::from_points(tris.iter().flatten().map(|&i| pos[i]));
    let far = 2.0 * bb.diag() + p.dist(bb.center()) + 1.0;
    'ray: for _ in 0..32 {
        let dir = loop {
            let d = v3(rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(-1.0, 1.0));
            let l = d.len();
            if l > 0.1 && l <= 1.0 {
                break d / l;
            }
        };
        let q = p + dir * far;
        let mut w = 0;
        for t in tris {
            let (a, b, c) = (pos[t[0]], pos[t[1]], pos[t[2]]);
            let s1 = orient3d(a, b, c, p);
            if s1 == 0.0 {
                // The segment starts in this triangle's plane: it only meets the triangle at p.
                if !degenerate_triangle(a, b, c) && coplanar_point_in_triangle(a, b, c, p) {
                    return None;
                }
                continue;
            }
            let s2 = orient3d(a, b, c, q);
            if s2 == 0.0 {
                continue 'ray;
            }
            if (s1 > 0.0) == (s2 > 0.0) {
                continue;
            }
            let o1 = orient3d(p, q, a, b);
            let o2 = orient3d(p, q, b, c);
            let o3 = orient3d(p, q, c, a);
            if o1 == 0.0 || o2 == 0.0 || o3 == 0.0 {
                if (o1 >= 0.0 && o2 >= 0.0 && o3 >= 0.0) || (o1 <= 0.0 && o2 <= 0.0 && o3 <= 0.0) {
                    continue 'ray;
                }
                continue;
            }
            if (o1 > 0.0) == (o2 > 0.0) && (o2 > 0.0) == (o3 > 0.0) {
                // orient3d > 0: p is behind the outward face, so the ray leaves through it.
                w += if s1 > 0.0 { 1 } else { -1 };
            }
        }
        return Some(w);
    }
    None
}

/// True when the three points are exactly collinear.
fn degenerate_triangle(a: Vec3, b: Vec3, c: Vec3) -> bool {
    orient2d(v2(a.x, a.y), v2(b.x, b.y), v2(c.x, c.y)) == 0.0
        && orient2d(v2(a.y, a.z), v2(b.y, b.z), v2(c.y, c.z)) == 0.0
        && orient2d(v2(a.z, a.x), v2(b.z, b.x), v2(c.z, c.x)) == 0.0
}

/// For `p` in the plane of triangle `abc`: true when it lies inside or on the triangle.
fn coplanar_point_in_triangle(a: Vec3, b: Vec3, c: Vec3, p: Vec3) -> bool {
    let n = (b - a).cross(c - a);
    let (ax, ay, az) = (n.x.abs(), n.y.abs(), n.z.abs());
    let proj = |q: Vec3| {
        if az >= ax && az >= ay {
            v2(q.x, q.y)
        } else if ax >= ay {
            v2(q.y, q.z)
        } else {
            v2(q.z, q.x)
        }
    };
    let (a2, b2, c2, p2) = (proj(a), proj(b), proj(c), proj(p));
    let s = orient2d(a2, b2, c2);
    let (o1, o2, o3) = (orient2d(a2, b2, p2), orient2d(b2, c2, p2), orient2d(c2, a2, p2));
    if s > 0.0 {
        o1 >= 0.0 && o2 >= 0.0 && o3 >= 0.0
    } else {
        o1 <= 0.0 && o2 <= 0.0 && o3 <= 0.0
    }
}

/// Report from [`Solid::validate`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Validation {
    /// Every directed edge has a reverse partner.
    pub closed: bool,
    /// Every undirected edge is used by exactly two loops and every vertex has a single fan of faces.
    pub manifold: bool,
    /// No directed edge is used twice (neighbouring faces agree on orientation).
    pub oriented: bool,
    pub boundary_edges: usize,
    pub nonmanifold_edges: usize,
    pub nonmanifold_vertices: usize,
    pub misoriented_edges: usize,
    /// Loops with fewer than three vertices, a repeated consecutive vertex, or (near) zero area.
    pub degenerate_faces: usize,
    /// Faces whose vertices stray from the face plane by more than the tolerance.
    pub nonplanar_faces: usize,
    /// Vertex indices out of range.
    pub bad_indices: usize,
    pub vertices: usize,
    pub edges: usize,
    pub faces: usize,
    pub loops: usize,
    /// Edge-connected components of faces.
    pub shells: usize,
    /// V − E + F − (L − F), which equals 2(shells − genus) for a valid solid.
    pub euler: i64,
    /// Total genus (number of through holes) over all shells.
    pub genus: i64,
    pub volume: f64,
}

impl Validation {
    /// Closed, manifold, oriented, without degenerate or non-planar faces, with positive volume.
    pub fn is_valid(&self) -> bool {
        self.closed
            && self.manifold
            && self.oriented
            && self.degenerate_faces == 0
            && self.nonplanar_faces == 0
            && self.bad_indices == 0
            && self.faces > 0
            && self.volume > 0.0
    }
}

impl fmt::Display for Validation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "V={} E={} F={} L={} shells={} euler={} genus={} volume={:.6e}; boundary={} nonmanifold edges={} vertices={} misoriented={} degenerate={} nonplanar={} bad={}",
            self.vertices,
            self.edges,
            self.faces,
            self.loops,
            self.shells,
            self.euler,
            self.genus,
            self.volume,
            self.boundary_edges,
            self.nonmanifold_edges,
            self.nonmanifold_vertices,
            self.misoriented_edges,
            self.degenerate_faces,
            self.nonplanar_faces,
            self.bad_indices
        )
    }
}

impl Solid {
    pub fn new(verts: Vec<Vec3>, faces: Vec<Face>) -> Solid {
        Solid { verts, faces }
    }

    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    pub fn bbox(&self) -> Bbox3 {
        Bbox3::from_points(self.faces.iter().flat_map(|f| f.loops.iter().flatten()).map(|&i| self.verts[i]))
    }

    /// Size of the solid used to scale tolerances (bounding box diagonal, at least 1e-300).
    pub fn scale(&self) -> f64 {
        self.bbox().diag().max(1e-300)
    }

    /// The points of loop `l` of face `f`.
    pub fn loop_points(&self, f: usize, l: usize) -> Vec<Vec3> {
        self.faces[f].loops[l].iter().map(|&i| self.verts[i]).collect()
    }

    /// Twice the vector area of a face (outer loop minus holes); its direction is the outward normal.
    pub fn face_newell(&self, f: usize) -> Vec3 {
        let mut s = Vec3::ZERO;
        for l in &self.faces[f].loops {
            s += newell(l.iter().map(|&i| self.verts[i]));
        }
        s
    }

    /// Unit outward normal of a face.
    pub fn face_normal(&self, f: usize) -> Vec3 {
        let n = self.face_newell(f);
        let n = if n.len2() > 0.0 { n } else { newell(self.faces[f].loops[0].iter().map(|&i| self.verts[i])) };
        n.norm()
    }

    pub fn face_area(&self, f: usize) -> f64 {
        0.5 * self.face_newell(f).len()
    }

    /// The plane of a face as (unit normal, offset) with `n·p = d` on the plane. The
    /// offset is the mean over the outer loop, so every vertex is as close as possible.
    pub fn face_plane(&self, f: usize) -> (Vec3, f64) {
        let n = self.face_normal(f);
        let l = &self.faces[f].loops[0];
        let d = l.iter().map(|&i| n.dot(self.verts[i])).sum::<f64>() / l.len().max(1) as f64;
        (n, d)
    }

    /// Undirected edges, each once, as (smaller index, larger index).
    pub fn edges(&self) -> Vec<(usize, usize)> {
        let mut e: Vec<(usize, usize)> = self.faces.iter().flat_map(|f| f.edges()).map(|(a, b)| (a.min(b), a.max(b))).collect();
        e.sort_unstable();
        e.dedup();
        e
    }

    /// The solid moved by an affine map. Mirroring maps reverse every loop so faces stay outward.
    pub fn transform(&self, x: &Xform3) -> Solid {
        let mut s = Solid { verts: self.verts.iter().map(|&p| x.apply(p)).collect(), faces: self.faces.clone() };
        if x.det() < 0.0 {
            for f in &mut s.faces {
                f.reverse();
            }
        }
        s
    }

    /// The same solid with every face turned inside out (negative volume).
    pub fn reversed(&self) -> Solid {
        let mut s = self.clone();
        for f in &mut s.faces {
            f.reverse();
        }
        s
    }

    /// Several solids as one (their vertex lists concatenated); no boolean is performed.
    pub fn merge_disjoint(parts: &[Solid]) -> Solid {
        let mut out = Solid::default();
        for p in parts {
            let o = out.verts.len();
            out.verts.extend_from_slice(&p.verts);
            out.faces.extend(p.faces.iter().map(|f| Face { loops: f.loops.iter().map(|l| l.iter().map(|&i| i + o).collect()).collect() }));
        }
        out
    }

    /// Volume by the divergence theorem (positive for an outward-oriented closed solid).
    pub fn volume(&self) -> f64 {
        let o = self.bbox().center();
        let o = if o.is_finite() { o } else { Vec3::ZERO };
        let mut v = 0.0;
        for f in &self.faces {
            for l in &f.loops {
                if l.len() < 3 {
                    continue;
                }
                let a = self.verts[l[0]] - o;
                for i in 1..l.len() - 1 {
                    let b = self.verts[l[i]] - o;
                    let c = self.verts[l[i + 1]] - o;
                    v += a.dot(b.cross(c));
                }
            }
        }
        v / 6.0
    }

    /// Total surface area.
    pub fn area(&self) -> f64 {
        (0..self.faces.len()).map(|f| self.face_area(f)).sum()
    }

    /// A face projected into its own plane: the 2D loops in the frame of [`plane_frame`].
    pub fn face_2d(&self, f: usize) -> (Vec3, Vec3, Vec3, Vec<Vec<Vec2>>) {
        let n = self.face_normal(f);
        let (u, v) = plane_frame(n);
        let o = self.verts[self.faces[f].loops[0][0]];
        let loops = self.faces[f].loops.iter().map(|l| l.iter().map(|&i| self.verts[i] - o).map(|p| v2(p.dot(u), p.dot(v))).collect()).collect();
        (n, u, v, loops)
    }

    /// Triangles covering every face (vertex index triples, counter-clockwise from outside).
    pub fn triangles(&self) -> Vec<[usize; 3]> {
        let mut out = Vec::new();
        for f in 0..self.faces.len() {
            out.extend(self.face_triangles(f));
        }
        out
    }

    /// Triangles covering one face.
    pub fn face_triangles(&self, f: usize) -> Vec<[usize; 3]> {
        let face = &self.faces[f];
        if face.loops.len() == 1 && face.loops[0].len() == 3 {
            let l = &face.loops[0];
            return vec![[l[0], l[1], l[2]]];
        }
        let (_, _, _, loops) = self.face_2d(f);
        let ids: Vec<usize> = face.loops.iter().flatten().copied().collect();
        triangulate::triangulate(&loops).into_iter().map(|t| [ids[t[0]], ids[t[1]], ids[t[2]]]).collect()
    }

    /// Winding number of the solid around `p`: 1 inside, 0 outside (more where
    /// shells overlap); `None` when `p` lies on the boundary.
    pub fn winding_number(&self, p: Vec3) -> Option<i32> {
        let tris = self.triangles();
        ray_winding(&self.verts, &tris, p, &mut Rng::new(0x9e37_79b9))
    }

    /// True when `p` lies strictly inside the solid.
    pub fn contains(&self, p: Vec3) -> bool {
        self.winding_number(p).is_some_and(|w| w != 0)
    }

    /// Check the solid's topology and geometry. Tolerances scale with the bounding box.
    pub fn validate(&self) -> Validation {
        let mut r = Validation { vertices: 0, faces: self.faces.len(), ..Default::default() };
        let nv = self.verts.len();
        for f in &self.faces {
            for l in &f.loops {
                r.bad_indices += l.iter().filter(|&&i| i >= nv).count();
            }
        }
        if r.bad_indices > 0 {
            return r;
        }
        let scale = self.scale();
        let tol = 1e-9 * scale;
        let mut used = vec![false; nv];
        let mut directed: HashMap<(usize, usize), usize> = HashMap::new();
        for f in &self.faces {
            r.loops += f.loops.len();
            for (a, b) in f.edges() {
                *directed.entry((a, b)).or_insert(0) += 1;
                used[a] = true;
            }
        }
        r.vertices = used.iter().filter(|&&u| u).count();
        let mut undirected: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
        for (&(a, b), &c) in &directed {
            if c > 1 {
                r.misoriented_edges += 1;
            }
            if !directed.contains_key(&(b, a)) {
                r.boundary_edges += 1;
            }
            let e = undirected.entry((a.min(b), a.max(b))).or_insert((0, 0));
            if a < b {
                e.0 += c;
            } else {
                e.1 += c;
            }
        }
        r.edges = undirected.len();
        r.nonmanifold_edges = undirected.values().filter(|&&(p, q)| p + q != 2).count();
        r.nonmanifold_vertices = self.count_nonmanifold_vertices(&directed);
        for fi in 0..self.faces.len() {
            if self.face_is_degenerate(fi, scale) {
                r.degenerate_faces += 1;
            } else if self.face_flatness(fi) > tol {
                r.nonplanar_faces += 1;
            }
        }
        r.closed = r.boundary_edges == 0;
        r.oriented = r.misoriented_edges == 0;
        r.manifold = r.nonmanifold_edges == 0 && r.nonmanifold_vertices == 0;
        r.shells = self.shells().len();
        r.euler = r.vertices as i64 - r.edges as i64 + r.faces as i64 - (r.loops as i64 - r.faces as i64);
        r.genus = r.shells as i64 - r.euler.div_euclid(2);
        r.volume = self.volume();
        r
    }

    /// Faces grouped into edge-connected shells.
    pub fn shells(&self) -> Vec<Vec<usize>> {
        let mut uf = topo::UnionFind::new(self.faces.len());
        let mut first: HashMap<(usize, usize), usize> = HashMap::new();
        for (fi, f) in self.faces.iter().enumerate() {
            for (a, b) in f.edges() {
                let k = (a.min(b), a.max(b));
                match first.get(&k) {
                    Some(&g) => uf.union(fi, g),
                    None => {
                        first.insert(k, fi);
                    }
                }
            }
        }
        let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
        for fi in 0..self.faces.len() {
            groups.entry(uf.find(fi)).or_default().push(fi);
        }
        let mut v: Vec<Vec<usize>> = groups.into_values().collect();
        v.sort_by_key(|g| g[0]);
        v
    }

    fn face_is_degenerate(&self, fi: usize, scale: f64) -> bool {
        let min_area = (1e-10 * scale) * (1e-10 * scale);
        for l in &self.faces[fi].loops {
            if l.len() < 3 {
                return true;
            }
            if (0..l.len()).any(|i| l[i] == l[(i + 1) % l.len()]) {
                return true;
            }
            if 0.5 * newell(l.iter().map(|&i| self.verts[i])).len() <= min_area {
                return true;
            }
        }
        0.5 * self.face_newell(fi).len() <= min_area
    }

    /// Largest distance of a face vertex from the face plane.
    pub fn face_flatness(&self, fi: usize) -> f64 {
        let (n, d) = self.face_plane(fi);
        self.faces[fi].loops.iter().flatten().map(|&i| (n.dot(self.verts[i]) - d).abs()).fold(0.0, f64::max)
    }

    /// Vertices around which the faces do not form one closed fan (needs manifold edges to be meaningful).
    fn count_nonmanifold_vertices(&self, directed: &HashMap<(usize, usize), usize>) -> usize {
        // Corner c of vertex v: incoming edge (p, v), outgoing (v, q). Rotating
        // about v, the next corner is the one whose incoming edge is (q, v).
        let mut by_incoming: HashMap<(usize, usize), (usize, usize)> = HashMap::new(); // (p,v) -> (v,q)
        let mut corners_of: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
        for f in &self.faces {
            for l in &f.loops {
                let n = l.len();
                for i in 0..n {
                    let p = l[(i + n - 1) % n];
                    let v = l[i];
                    let q = l[(i + 1) % n];
                    by_incoming.insert((p, v), (v, q));
                    corners_of.entry(v).or_default().push((p, v));
                }
            }
        }
        let mut bad = 0;
        for (_, corners) in corners_of {
            if corners.iter().any(|c| directed.get(c).copied().unwrap_or(0) != 1) {
                continue; // reported as an edge problem
            }
            let mut seen = std::collections::HashSet::new();
            let mut cycles = 0;
            for &c in &corners {
                if seen.contains(&c) {
                    continue;
                }
                cycles += 1;
                let mut cur = c;
                loop {
                    if !seen.insert(cur) {
                        break;
                    }
                    let Some(&(v, q)) = by_incoming.get(&cur) else { break };
                    cur = (q, v);
                }
            }
            if cycles > 1 {
                bad += 1;
            }
        }
        bad
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::v3;

    pub(crate) fn unit_cube() -> Solid {
        let verts = vec![
            v3(0.0, 0.0, 0.0),
            v3(1.0, 0.0, 0.0),
            v3(1.0, 1.0, 0.0),
            v3(0.0, 1.0, 0.0),
            v3(0.0, 0.0, 1.0),
            v3(1.0, 0.0, 1.0),
            v3(1.0, 1.0, 1.0),
            v3(0.0, 1.0, 1.0),
        ];
        let faces = vec![
            Face::new(vec![0, 3, 2, 1]),
            Face::new(vec![4, 5, 6, 7]),
            Face::new(vec![0, 1, 5, 4]),
            Face::new(vec![1, 2, 6, 5]),
            Face::new(vec![2, 3, 7, 6]),
            Face::new(vec![3, 0, 4, 7]),
        ];
        Solid::new(verts, faces)
    }

    #[test]
    fn cube_validates() {
        let c = unit_cube();
        let r = c.validate();
        assert!(r.is_valid(), "{r}");
        assert_eq!((r.vertices, r.edges, r.faces, r.euler, r.genus, r.shells), (8, 12, 6, 2, 0, 1));
        assert!((r.volume - 1.0).abs() < 1e-15);
        assert!((c.area() - 6.0).abs() < 1e-15);
    }

    #[test]
    fn broken_cubes_are_reported() {
        let mut c = unit_cube();
        c.faces.pop();
        let r = c.validate();
        assert!(!r.closed && !r.is_valid());
        let mut c = unit_cube();
        c.faces[0].reverse();
        let r = c.validate();
        assert!(!r.oriented && !r.is_valid());
        let r = unit_cube().reversed().validate();
        assert!(r.closed && r.oriented && r.volume < 0.0 && !r.is_valid());
    }

    #[test]
    fn mirror_keeps_volume_positive() {
        let c = unit_cube();
        let m = c.transform(&Xform3::mirror_plane(v3(0.3, 0.0, 0.0), v3(1.0, 0.2, 0.1)));
        let r = m.validate();
        assert!(r.is_valid(), "{r}");
        assert!((r.volume - 1.0).abs() < 1e-14);
    }

    #[test]
    fn face_with_hole_triangulates() {
        // A square frame face: outer CCW, hole CW, in the plane z = 0 seen from +z.
        let verts = vec![
            v3(0.0, 0.0, 0.0),
            v3(4.0, 0.0, 0.0),
            v3(4.0, 4.0, 0.0),
            v3(0.0, 4.0, 0.0),
            v3(1.0, 1.0, 0.0),
            v3(1.0, 3.0, 0.0),
            v3(3.0, 3.0, 0.0),
            v3(3.0, 1.0, 0.0),
        ];
        let s = Solid::new(verts, vec![Face::with_holes(vec![0, 1, 2, 3], vec![vec![4, 5, 6, 7]])]);
        assert!((s.face_area(0) - 12.0).abs() < 1e-12);
        let t = s.face_triangles(0);
        assert_eq!(t.len(), 8);
        let a: f64 = t.iter().map(|t| 0.5 * (s.verts[t[1]] - s.verts[t[0]]).cross(s.verts[t[2]] - s.verts[t[0]]).z).sum();
        assert!((a - 12.0).abs() < 1e-12);
    }
}
