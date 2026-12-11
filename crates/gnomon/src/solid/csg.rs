//! Boolean operations on polyhedral solids: UNION, SUBTRACT, INTERSECT.
//!
//! The method splits both boundaries along their intersection so that no face
//! of one solid crosses a face of the other, classifies every piece as
//! inside, outside, or coincident with the other solid, keeps the pieces the
//! operation selects and stitches them through a shared vertex pool (after
//! Laidlaw, Trumbore & Hughes, "Constructive solid geometry for polyhedral
//! objects", 1986).
//!
//! Robustness comes from making each geometric decision once and letting
//! every face that depends on it reuse the answer, so neighbouring faces can
//! never disagree about where they were cut:
//!
//! 1. vertices of the two solids closer than the tolerance are welded;
//! 2. a vertex lying on an edge of the other solid splits that edge;
//! 3. two edges passing within the tolerance get one shared crossing vertex;
//! 4. an edge piercing the interior of a face gets a vertex that is also
//!    recorded as an interior ("Steiner") vertex of the face;
//! 5. a vertex lying inside a face of the other solid becomes a Steiner vertex.
//!
//! Each face then owns a vertex set: its split boundary plus its Steiner
//! vertices. The intersection of two faces can only start, end or bend at
//! vertices both faces own, so the cut segments of a face pair are found by
//! sorting the common vertices along the planes' intersection line and keeping
//! the gaps whose midpoints lie in both faces. Coplanar face pairs instead cut
//! each other with their boundary edges, which makes their overlap an identical
//! piece in both solids. Each face is subdivided by its cuts as a planar graph
//! (tracing the region left of every half-edge); pieces in the same plane with
//! the same vertices are matched as "same" or "opposite"; the remaining pieces
//! are classified per connected component (pieces joined by an edge that does
//! not lie on the other solid are on the same side of it) by an exact
//! ray-crossing winding number: [`orient3d`] decides every crossing and a ray
//! that grazes an edge is replaced by another. The result is cleaned up
//! (touching shells separated, coplanar faces merged, needless collinear
//! vertices removed) and must pass [`Solid::validate`]; if it does not, the
//! operation is retried with a coarser and then a finer tolerance.

use super::spatial::{PointGrid, overlapping_pairs};
use super::topo::{self, UnionFind};
use super::{Face, Result, Solid, SolidError, plane_frame};
use crate::math::predicates::orient3d;
use crate::math::{Bbox3, Rng, Vec2, Vec3, orient2d, v2, v3};
use std::collections::{HashMap, HashSet};

/// The three boolean operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoolOp3 {
    Union,
    Intersect,
    /// The first solid minus the second.
    Subtract,
}

impl Solid {
    /// UNION of two solids.
    pub fn union(&self, other: &Solid) -> Result<Solid> {
        boolean(self, other, BoolOp3::Union)
    }
    /// INTERSECT of two solids (empty when they do not overlap).
    pub fn intersect(&self, other: &Solid) -> Result<Solid> {
        boolean(self, other, BoolOp3::Intersect)
    }
    /// SUBTRACT `other` from this solid.
    pub fn subtract(&self, other: &Solid) -> Result<Solid> {
        boolean(self, other, BoolOp3::Subtract)
    }
    pub fn boolean(&self, other: &Solid, op: BoolOp3) -> Result<Solid> {
        boolean(self, other, op)
    }
}

/// A boolean of two solids. An empty result is `Ok` with no faces; a result
/// that fails validation at every tried tolerance is an error.
pub fn boolean(a: &Solid, b: &Solid, op: BoolOp3) -> Result<Solid> {
    if a.is_empty() || b.is_empty() {
        return Ok(match op {
            BoolOp3::Union => {
                if a.is_empty() {
                    b.clone()
                } else {
                    a.clone()
                }
            }
            BoolOp3::Intersect => Solid::default(),
            BoolOp3::Subtract => a.clone(),
        });
    }
    let (ba, bb) = (a.bbox(), b.bbox());
    let scale = ba.union(&bb).diag().max(1e-300);
    if !ba.overlaps(&bb, 1e-9 * scale) {
        return Ok(match op {
            BoolOp3::Union => Solid::merge_disjoint(&[a.clone(), b.clone()]),
            BoolOp3::Intersect => Solid::default(),
            BoolOp3::Subtract => a.clone(),
        });
    }
    let mut last = String::new();
    for (attempt, rel) in [1e-9, 1e-7, 1e-11].into_iter().enumerate() {
        let tol = rel * scale;
        #[cfg(test)]
        if attempt > 0 {
            RETRIES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        let _ = attempt;
        match Arrangement::new(a, b, tol).run(op) {
            Ok(s) => {
                if s.is_empty() {
                    return Ok(s);
                }
                let r = s.validate();
                if r.is_valid() {
                    return Ok(s);
                }
                last = format!("{r}");
            }
            Err(e) => last = e.to_string(),
        }
    }
    Err(SolidError::InvalidResult(format!("boolean {op:?} failed: {last}")))
}

/// Number of booleans that needed a second tolerance (instrumentation for tests).
#[cfg(test)]
pub(crate) static RETRIES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Where a point lies relative to a face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Loc {
    Inside,
    Boundary,
    Outside,
}

/// Classification of a piece relative to the other solid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Unknown,
    Inside,
    Outside,
    Same,
    Opposite,
}

struct FaceData {
    /// Loops of global vertex ids, as in the input.
    loops: Vec<Vec<usize>>,
    n: Vec3,
    d: f64,
    u: Vec3,
    v: Vec3,
    bbox: Bbox3,
}

struct Edge {
    a: usize,
    b: usize,
    /// Split points: parameter from `a` and vertex id.
    splits: Vec<(f64, usize)>,
}

struct Side {
    faces: Vec<FaceData>,
    edges: Vec<Edge>,
    edge_of: HashMap<(usize, usize), usize>,
    verts: Vec<usize>,
    steiner: Vec<Vec<usize>>,
    /// Triangles of the input solid (global ids), for inside/outside tests.
    tris: Vec<[usize; 3]>,
}

struct Piece {
    side: usize,
    face: usize,
    loops: Vec<Vec<usize>>,
    class: Class,
}

struct Arrangement {
    pos: Vec<Vec3>,
    uf: UnionFind,
    tol: f64,
    sides: [Side; 2],
}

fn seg_dist(p: Vec3, a: Vec3, b: Vec3) -> (f64, f64) {
    let d = b - a;
    let l2 = d.len2();
    let t = if l2 > 0.0 { ((p - a).dot(d) / l2).clamp(0.0, 1.0) } else { 0.0 };
    (p.dist(a + d * t), t)
}

/// Closest points of two non-parallel segments: (s, t, distance) with both parameters in [0, 1].
fn seg_seg(a0: Vec3, a1: Vec3, b0: Vec3, b1: Vec3) -> Option<(f64, f64, f64)> {
    let (da, db, r) = (a1 - a0, b1 - b0, a0 - b0);
    let (aa, bb, ab, ar, br) = (da.dot(da), db.dot(db), da.dot(db), da.dot(r), db.dot(r));
    let den = aa * bb - ab * ab;
    if den <= 1e-20 * aa * bb {
        return None;
    }
    let s = (ab * br - bb * ar) / den;
    let t = (aa * br - ab * ar) / den;
    if !(0.0..=1.0).contains(&s) || !(0.0..=1.0).contains(&t) {
        return None;
    }
    Some((s, t, (a0 + da * s).dist(b0 + db * t)))
}

fn make_side(s: &Solid, offset: usize) -> Side {
    let mut faces = Vec::with_capacity(s.faces.len());
    let mut edges = Vec::new();
    let mut edge_of = HashMap::new();
    for (fi, f) in s.faces.iter().enumerate() {
        let (n, d) = s.face_plane(fi);
        let (u, v) = plane_frame(n);
        let loops: Vec<Vec<usize>> = f.loops.iter().map(|l| l.iter().map(|&i| i + offset).collect()).collect();
        let bbox = Bbox3::from_points(f.loops.iter().flatten().map(|&i| s.verts[i]));
        for l in &loops {
            for i in 0..l.len() {
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                let k = (a.min(b), a.max(b));
                edge_of.entry(k).or_insert_with(|| {
                    edges.push(Edge { a: k.0, b: k.1, splits: Vec::new() });
                    edges.len() - 1
                });
            }
        }
        faces.push(FaceData { loops, n, d, u, v, bbox });
    }
    let mut used: Vec<usize> = s.faces.iter().flat_map(|f| f.loops.iter().flatten()).map(|&i| i + offset).collect();
    used.sort_unstable();
    used.dedup();
    let nf = faces.len();
    let tris = s.triangles().into_iter().map(|t| [t[0] + offset, t[1] + offset, t[2] + offset]).collect();
    Side { faces, edges, edge_of, verts: used, steiner: vec![Vec::new(); nf], tris }
}

fn point_box(p: Vec3) -> Bbox3 {
    Bbox3 { min: p, max: p }
}

impl Arrangement {
    fn new(a: &Solid, b: &Solid, tol: f64) -> Arrangement {
        let mut pos = a.verts.clone();
        pos.extend_from_slice(&b.verts);
        let uf = UnionFind::new(pos.len());
        let sides = [make_side(a, 0), make_side(b, a.verts.len())];
        Arrangement { pos, uf, tol, sides }
    }

    fn root(&self, i: usize) -> usize {
        self.uf.root(i)
    }

    /// Position of a vertex's representative.
    fn at(&self, i: usize) -> Vec3 {
        self.pos[self.uf.root(i)]
    }

    fn add_vertex(&mut self, p: Vec3) -> usize {
        self.pos.push(p);
        self.uf.push()
    }

    fn run(mut self, op: BoolOp3) -> Result<Solid> {
        self.weld();
        self.vertex_edge();
        self.edge_edge();
        self.edge_face();
        self.vertex_face();
        self.merge_splits();
        let bounds: [Vec<Vec<Vec<usize>>>; 2] = [0, 1].map(|s| (0..self.sides[s].faces.len()).map(|f| self.expanded_loops(s, f)).collect());
        let owned: [Vec<HashSet<usize>>; 2] = [0, 1].map(|s| {
            (0..self.sides[s].faces.len())
                .map(|f| {
                    let mut set: HashSet<usize> = bounds[s][f].iter().flatten().copied().collect();
                    set.extend(self.sides[s].steiner[f].iter().map(|&v| self.root(v)));
                    set
                })
                .collect()
        });
        let cuts = self.face_cuts(&bounds, &owned);
        let mut pieces = Vec::new();
        for s in 0..2 {
            for f in 0..self.sides[s].faces.len() {
                let subs = self.subdivide(s, f, &bounds[s][f], &cuts[s][f]).ok_or_else(|| SolidError::InvalidResult("face subdivision failed".into()))?;
                pieces.extend(subs.into_iter().map(|loops| Piece { side: s, face: f, loops, class: Class::Unknown }));
            }
        }
        self.classify(&mut pieces);
        Ok(self.assemble(&pieces, op))
    }

    /// Step 1: weld vertices of the second solid onto nearby vertices of the first.
    fn weld(&mut self) {
        let mut grid = PointGrid::new(self.tol);
        for &v in &self.sides[0].verts {
            grid.insert(self.pos[v], v);
        }
        let bverts = self.sides[1].verts.clone();
        for v in bverts {
            let p = self.pos[v];
            let mut best: Option<(f64, usize)> = None;
            for w in grid.near(p) {
                let d = self.pos[w].dist(p);
                if d <= self.tol && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, w));
                }
            }
            if let Some((_, w)) = best {
                self.uf.union(w, v);
            }
        }
    }

    fn edge_boxes(&self, s: usize) -> Vec<Bbox3> {
        self.sides[s].edges.iter().map(|e| Bbox3::from_points([self.at(e.a), self.at(e.b)])).collect()
    }

    fn face_boxes(&self, s: usize) -> Vec<Bbox3> {
        self.sides[s].faces.iter().map(|f| f.bbox).collect()
    }

    /// Step 2: vertices lying on edges of the other solid split those edges.
    fn vertex_edge(&mut self) {
        for s in 0..2 {
            let o = 1 - s;
            let eb = self.edge_boxes(s);
            let vb: Vec<Bbox3> = self.sides[o].verts.iter().map(|&v| point_box(self.at(v))).collect();
            let mut adds = Vec::new();
            for (ei, vi) in overlapping_pairs(&eb, &vb, self.tol) {
                let e = &self.sides[s].edges[ei];
                let v = self.root(self.sides[o].verts[vi]);
                let (ra, rb) = (self.root(e.a), self.root(e.b));
                if v == ra || v == rb {
                    continue;
                }
                let (pa, pb, pv) = (self.pos[ra], self.pos[rb], self.pos[v]);
                let (d, t) = seg_dist(pv, pa, pb);
                if d <= self.tol && pv.dist(pa) > self.tol && pv.dist(pb) > self.tol {
                    adds.push((ei, t, v));
                }
            }
            for (ei, t, v) in adds {
                self.sides[s].edges[ei].splits.push((t, v));
            }
        }
    }

    /// Step 3: edges of the two solids passing within the tolerance share a crossing vertex.
    fn edge_edge(&mut self) {
        let (ea, eb) = (self.edge_boxes(0), self.edge_boxes(1));
        let mut found = Vec::new();
        for (i, j) in overlapping_pairs(&ea, &eb, self.tol) {
            let (e, f) = (&self.sides[0].edges[i], &self.sides[1].edges[j]);
            let (a0, a1, b0, b1) = (self.root(e.a), self.root(e.b), self.root(f.a), self.root(f.b));
            if a0 == b0 || a0 == b1 || a1 == b0 || a1 == b1 {
                continue;
            }
            let (pa0, pa1, pb0, pb1) = (self.pos[a0], self.pos[a1], self.pos[b0], self.pos[b1]);
            let Some((s, t, d)) = seg_seg(pa0, pa1, pb0, pb1) else { continue };
            if d > self.tol {
                continue;
            }
            let (la, lb) = (pa0.dist(pa1), pb0.dist(pb1));
            if s * la <= self.tol || (1.0 - s) * la <= self.tol || t * lb <= self.tol || (1.0 - t) * lb <= self.tol {
                continue;
            }
            let p = (pa0.lerp(pa1, s) + pb0.lerp(pb1, t)) * 0.5;
            found.push((i, s, j, t, p));
        }
        for (i, s, j, t, p) in found {
            let v = self.add_vertex(p);
            self.sides[0].edges[i].splits.push((s, v));
            self.sides[1].edges[j].splits.push((t, v));
        }
    }

    /// Where `p` lies relative to face `f` of side `s` (Boundary within the tolerance of its edges).
    fn locate(&self, s: usize, f: usize, p: Vec3) -> Loc {
        let fd = &self.sides[s].faces[f];
        for l in &fd.loops {
            for i in 0..l.len() {
                let (a, b) = (self.at(l[i]), self.at(l[(i + 1) % l.len()]));
                if seg_dist(p, a, b).0 <= self.tol {
                    return Loc::Boundary;
                }
            }
        }
        let q = v2(p.dot(fd.u), p.dot(fd.v));
        let mut w = 0;
        for l in &fd.loops {
            let poly: Vec<Vec2> = l.iter().map(|&i| {
                let x = self.at(i);
                v2(x.dot(fd.u), x.dot(fd.v))
            }).collect();
            w += topo::winding(&poly, q);
        }
        if w != 0 { Loc::Inside } else { Loc::Outside }
    }

    fn plane_dist(&self, s: usize, f: usize, p: Vec3) -> f64 {
        let fd = &self.sides[s].faces[f];
        fd.n.dot(p) - fd.d
    }

    /// Step 4: edges piercing the interior of a face of the other solid.
    fn edge_face(&mut self) {
        for s in 0..2 {
            let o = 1 - s;
            let eb = self.edge_boxes(s);
            let fb = self.face_boxes(o);
            let mut found = Vec::new();
            for (ei, fi) in overlapping_pairs(&eb, &fb, self.tol) {
                let e = &self.sides[s].edges[ei];
                let (pa, pb) = (self.at(e.a), self.at(e.b));
                let (da, db) = (self.plane_dist(o, fi, pa), self.plane_dist(o, fi, pb));
                if !((da > self.tol && db < -self.tol) || (da < -self.tol && db > self.tol)) {
                    continue;
                }
                let t = da / (da - db);
                let p = pa.lerp(pb, t);
                if self.locate(o, fi, p) == Loc::Inside {
                    found.push((ei, t, fi, p));
                }
            }
            for (ei, t, fi, p) in found {
                let v = self.add_vertex(p);
                self.sides[s].edges[ei].splits.push((t, v));
                self.sides[o].steiner[fi].push(v);
            }
        }
    }

    /// Step 5: vertices lying inside a face of the other solid.
    fn vertex_face(&mut self) {
        for s in 0..2 {
            let o = 1 - s;
            let vb: Vec<Bbox3> = self.sides[s].verts.iter().map(|&v| point_box(self.at(v))).collect();
            let fb = self.face_boxes(o);
            let mut found = Vec::new();
            for (vi, fi) in overlapping_pairs(&vb, &fb, self.tol) {
                let v = self.root(self.sides[s].verts[vi]);
                let p = self.pos[v];
                if self.plane_dist(o, fi, p).abs() > self.tol {
                    continue;
                }
                if self.sides[o].faces[fi].loops.iter().flatten().any(|&w| self.root(w) == v) {
                    continue;
                }
                if self.locate(o, fi, p) == Loc::Inside {
                    found.push((fi, v));
                }
            }
            for (fi, v) in found {
                self.sides[o].steiner[fi].push(v);
            }
        }
    }

    /// Weld split points closer than the tolerance along each edge.
    fn merge_splits(&mut self) {
        for s in 0..2 {
            for ei in 0..self.sides[s].edges.len() {
                let (a, b) = (self.sides[s].edges[ei].a, self.sides[s].edges[ei].b);
                let len = self.at(a).dist(self.at(b));
                let mut sp = std::mem::take(&mut self.sides[s].edges[ei].splits);
                sp.sort_by(|x, y| x.0.total_cmp(&y.0));
                for k in 1..sp.len() {
                    if (sp[k].0 - sp[k - 1].0) * len <= self.tol || self.at(sp[k].1).dist(self.at(sp[k - 1].1)) <= self.tol {
                        self.uf.union(sp[k - 1].1, sp[k].1);
                    }
                }
                self.sides[s].edges[ei].splits = sp;
            }
        }
    }

    /// The loops of a face with every split vertex inserted, as representative ids.
    fn expanded_loops(&self, s: usize, f: usize) -> Vec<Vec<usize>> {
        let side = &self.sides[s];
        let mut out = Vec::new();
        for l in &side.faces[f].loops {
            let mut r = Vec::with_capacity(l.len());
            for i in 0..l.len() {
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                r.push(self.root(a));
                let e = &side.edges[side.edge_of[&(a.min(b), a.max(b))]];
                let ids: Vec<usize> = e.splits.iter().map(|&(_, v)| self.root(v)).collect();
                if e.a == a {
                    r.extend(ids);
                } else {
                    r.extend(ids.into_iter().rev());
                }
            }
            topo::clean_loop(&mut r);
            if r.len() >= 3 {
                out.push(r);
            }
        }
        out
    }

    /// Cut segments per face from every overlapping face pair.
    fn face_cuts(&self, bounds: &[Vec<Vec<Vec<usize>>>; 2], owned: &[Vec<HashSet<usize>>; 2]) -> [Vec<Vec<(usize, usize)>>; 2] {
        let mut cuts: [Vec<Vec<(usize, usize)>>; 2] = [vec![Vec::new(); self.sides[0].faces.len()], vec![Vec::new(); self.sides[1].faces.len()]];
        let (fa, fb) = (self.face_boxes(0), self.face_boxes(1));
        for (i, j) in overlapping_pairs(&fa, &fb, self.tol) {
            if self.coplanar(i, j) {
                self.coplanar_cuts(0, i, 1, j, bounds, owned, &mut cuts);
                self.coplanar_cuts(1, j, 0, i, bounds, owned, &mut cuts);
                continue;
            }
            let (na, nb) = (self.sides[0].faces[i].n, self.sides[1].faces[j].n);
            let dir = na.cross(nb);
            if dir.len() < 1e-15 {
                continue; // parallel planes apart: no intersection line
            }
            let mut common: Vec<usize> = owned[0][i].intersection(&owned[1][j]).copied().collect();
            if common.len() < 2 {
                continue;
            }
            let dir = dir.norm();
            common.sort_by(|&p, &q| self.pos[p].dot(dir).total_cmp(&self.pos[q].dot(dir)));
            for w in common.windows(2) {
                let (p, q) = (w[0], w[1]);
                let m = (self.pos[p] + self.pos[q]) * 0.5;
                let la = self.locate(0, i, m);
                if la == Loc::Outside {
                    continue;
                }
                let lb = self.locate(1, j, m);
                if lb == Loc::Outside {
                    continue;
                }
                if la == Loc::Inside {
                    cuts[0][i].push((p, q));
                }
                if lb == Loc::Inside {
                    cuts[1][j].push((p, q));
                }
            }
        }
        cuts
    }

    /// Faces `i` (first solid) and `j` (second) lie in one plane within the tolerance.
    fn coplanar(&self, i: usize, j: usize) -> bool {
        let (f, g) = (&self.sides[0].faces[i], &self.sides[1].faces[j]);
        if f.n.dot(g.n).abs() < 1.0 - 1e-6 {
            return false;
        }
        g.loops.iter().flatten().all(|&v| self.plane_dist(0, i, self.at(v)).abs() <= self.tol)
            && f.loops.iter().flatten().all(|&v| self.plane_dist(1, j, self.at(v)).abs() <= self.tol)
    }

    /// Boundary pieces of face (s, f) lying inside the coplanar face (o, g) cut g.
    #[allow(clippy::too_many_arguments)]
    fn coplanar_cuts(&self, s: usize, f: usize, o: usize, g: usize, bounds: &[Vec<Vec<Vec<usize>>>; 2], owned: &[Vec<HashSet<usize>>; 2], cuts: &mut [Vec<Vec<(usize, usize)>>; 2]) {
        for l in &bounds[s][f] {
            for k in 0..l.len() {
                let (p, q) = (l[k], l[(k + 1) % l.len()]);
                if !owned[o][g].contains(&p) || !owned[o][g].contains(&q) {
                    continue;
                }
                let m = (self.pos[p] + self.pos[q]) * 0.5;
                if self.locate(o, g, m) == Loc::Inside {
                    cuts[o][g].push((p, q));
                }
            }
        }
    }

    /// Split a face by its cuts into pieces (each a list of loops).
    fn subdivide(&self, s: usize, f: usize, bound: &[Vec<usize>], cuts: &[(usize, usize)]) -> Option<Vec<Vec<Vec<usize>>>> {
        if bound.is_empty() {
            return Some(Vec::new());
        }
        let fd = &self.sides[s].faces[f];
        let bedges: HashSet<(usize, usize)> = bound.iter().flat_map(|l| (0..l.len()).map(move |i| (l[i], l[(i + 1) % l.len()]))).collect();
        let mut cut: Vec<(usize, usize)> = cuts
            .iter()
            .filter(|&&(a, b)| a != b && !bedges.contains(&(a, b)) && !bedges.contains(&(b, a)))
            .map(|&(a, b)| (a.min(b), a.max(b)))
            .collect();
        cut.sort_unstable();
        cut.dedup();
        if cut.is_empty() {
            return Some(vec![bound.to_vec()]);
        }
        let to2 = |i: usize| v2(self.pos[i].dot(fd.u), self.pos[i].dot(fd.v));
        for _ in 0..=cut.len() {
            prune_dangling(&mut cut, &bedges);
            let mut edges: Vec<(usize, usize)> = bedges.iter().copied().collect();
            for &(a, b) in &cut {
                edges.push((a, b));
                edges.push((b, a));
            }
            let loops = topo::trace_loops(&edges, &to2)?;
            // A cut used both ways by one loop is a slit that separates nothing: drop it and retrace.
            let mut slit = None;
            'find: for l in &loops {
                let set: HashSet<(usize, usize)> = (0..l.len()).map(|i| (l[i], l[(i + 1) % l.len()])).collect();
                for &(a, b) in &cut {
                    if set.contains(&(a, b)) && set.contains(&(b, a)) {
                        slit = Some((a, b));
                        break 'find;
                    }
                }
            }
            match slit {
                Some(c) => cut.retain(|&x| x != c),
                None => return Some(topo::assemble_faces(loops, &to2).into_iter().map(|f| f.loops).collect()),
            }
        }
        None
    }

    /// Mark coincident pieces, then classify the rest by components and ray casting.
    fn classify(&self, pieces: &mut [Piece]) {
        let key = |p: &Piece| {
            let mut k: Vec<usize> = p.loops.iter().flatten().copied().collect();
            k.sort_unstable();
            k
        };
        let mut by_key: HashMap<Vec<usize>, Vec<usize>> = HashMap::new();
        for (i, p) in pieces.iter().enumerate() {
            if p.side == 1 {
                by_key.entry(key(p)).or_default().push(i);
            }
        }
        for i in 0..pieces.len() {
            if pieces[i].side != 0 {
                continue;
            }
            if let Some(cands) = by_key.get(&key(&pieces[i])) {
                if let Some(&j) = cands.iter().find(|&&j| pieces[j].class == Class::Unknown) {
                    let na = self.sides[0].faces[pieces[i].face].n;
                    let nb = self.sides[1].faces[pieces[j].face].n;
                    let c = if na.dot(nb) > 0.0 { Class::Same } else { Class::Opposite };
                    pieces[i].class = c;
                    pieces[j].class = c;
                }
            }
        }
        for s in 0..2 {
            let other_edges: HashSet<(usize, usize)> = pieces
                .iter()
                .filter(|p| p.side != s)
                .flat_map(|p| p.loops.iter().flat_map(|l| (0..l.len()).map(move |i| (l[i].min(l[(i + 1) % l.len()]), l[i].max(l[(i + 1) % l.len()])))))
                .collect();
            let idx: Vec<usize> = (0..pieces.len()).filter(|&i| pieces[i].side == s && pieces[i].class == Class::Unknown).collect();
            let mut uf = UnionFind::new(idx.len());
            let mut first: HashMap<(usize, usize), usize> = HashMap::new();
            for (k, &i) in idx.iter().enumerate() {
                for l in &pieces[i].loops {
                    for m in 0..l.len() {
                        let (a, b) = (l[m], l[(m + 1) % l.len()]);
                        let e = (a.min(b), a.max(b));
                        if other_edges.contains(&e) {
                            continue;
                        }
                        match first.get(&e) {
                            Some(&g) => uf.union(k, g),
                            None => {
                                first.insert(e, k);
                            }
                        }
                    }
                }
            }
            let mut comps: HashMap<usize, Vec<usize>> = HashMap::new();
            for k in 0..idx.len() {
                comps.entry(uf.find(k)).or_default().push(idx[k]);
            }
            let mut rng = Rng::new(0x5eed);
            for (_, members) in comps {
                let c = self.classify_component(s, pieces, &members, &mut rng);
                for &i in &members {
                    pieces[i].class = c;
                }
            }
        }
    }

    fn piece_area(&self, p: &Piece) -> f64 {
        let fd = &self.sides[p.side].faces[p.face];
        p.loops.iter().map(|l| super::newell(l.iter().map(|&i| self.pos[i])).dot(fd.n)).sum::<f64>() * 0.5
    }

    fn classify_component(&self, s: usize, pieces: &[Piece], members: &[usize], rng: &mut Rng) -> Class {
        let mut order: Vec<(f64, usize)> = members.iter().map(|&i| (self.piece_area(&pieces[i]), i)).collect();
        order.sort_by(|a, b| b.0.total_cmp(&a.0));
        for &(_, i) in order.iter().take(8) {
            for p in self.interior_points(&pieces[i]) {
                if let Some(w) = self.winding(1 - s, p, rng) {
                    return if w != 0 { Class::Inside } else { Class::Outside };
                }
            }
        }
        Class::Outside
    }

    /// Points well inside a piece: incentres of its fattest triangles.
    fn interior_points(&self, p: &Piece) -> Vec<Vec3> {
        let fd = &self.sides[p.side].faces[p.face];
        let loops2: Vec<Vec<Vec2>> = p.loops.iter().map(|l| l.iter().map(|&i| v2(self.pos[i].dot(fd.u), self.pos[i].dot(fd.v))).collect()).collect();
        let pts: Vec<Vec2> = loops2.iter().flatten().copied().collect();
        let mut tris: Vec<(f64, Vec2)> = super::triangulate::triangulate(&loops2)
            .into_iter()
            .map(|t| {
                let (a, b, c) = (pts[t[0]], pts[t[1]], pts[t[2]]);
                let (la, lb, lc) = (b.dist(c), c.dist(a), a.dist(b));
                let per = la + lb + lc;
                let area = 0.5 * (b - a).cross(c - a);
                let r = if per > 0.0 { 2.0 * area / per } else { 0.0 };
                let inc = if per > 0.0 { (a * la + b * lb + c * lc) / per } else { a };
                (r, inc)
            })
            .collect();
        tris.sort_by(|x, y| y.0.total_cmp(&x.0));
        tris.into_iter().take(3).filter(|t| t.0 > 0.0).map(|(_, q)| fd.u * q.x + fd.v * q.y + fd.n * fd.d).collect()
    }

    /// Winding number of side `o`'s input solid around `p` by exact ray crossings; `None` if `p` is on its surface.
    fn winding(&self, o: usize, p: Vec3, rng: &mut Rng) -> Option<i32> {
        let tris = &self.sides[o].tris;
        let bb = Bbox3::from_points(tris.iter().flatten().map(|&i| self.pos[i]));
        let far = 2.0 * bb.diag() + p.dist(bb.center()) + 1.0;
        'ray: for _ in 0..16 {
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
                let (a, b, c) = (self.pos[t[0]], self.pos[t[1]], self.pos[t[2]]);
                let s1 = orient3d(a, b, c, p);
                let s2 = orient3d(a, b, c, q);
                if s1 == 0.0 {
                    if degenerate_triangle(a, b, c) {
                        continue;
                    }
                    if coplanar_point_in_triangle(a, b, c, p) {
                        return None;
                    }
                    continue;
                }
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
                    w += if s1 > 0.0 { 1 } else { -1 };
                }
            }
            return Some(w);
        }
        None
    }

    /// Collect the selected pieces into the result solid.
    fn assemble(&self, pieces: &[Piece], op: BoolOp3) -> Solid {
        let mut faces = Vec::new();
        for p in pieces {
            let keep = match (p.side, op, p.class) {
                (0, BoolOp3::Union, Class::Outside | Class::Same) => true,
                (0, BoolOp3::Intersect, Class::Inside | Class::Same) => true,
                (0, BoolOp3::Subtract, Class::Outside | Class::Opposite) => true,
                (1, BoolOp3::Union, Class::Outside) => true,
                (1, BoolOp3::Intersect, Class::Inside) => true,
                (1, BoolOp3::Subtract, Class::Inside) => true,
                _ => false,
            };
            if !keep {
                continue;
            }
            let mut f = Face { loops: p.loops.clone() };
            if p.side == 1 && op == BoolOp3::Subtract {
                for l in &mut f.loops {
                    l.reverse();
                }
            }
            faces.push(f);
        }
        let s = topo::compact(&Solid { verts: self.pos.clone(), faces });
        if s.is_empty() {
            return s;
        }
        topo::simplify(&s, self.tol)
    }
}

/// Remove cuts that end at a vertex no other edge reaches.
fn prune_dangling(cut: &mut Vec<(usize, usize)>, bedges: &HashSet<(usize, usize)>) {
    loop {
        let mut deg: HashMap<usize, usize> = HashMap::new();
        for &(a, b) in bedges {
            *deg.entry(a).or_insert(0) += 1;
            *deg.entry(b).or_insert(0) += 1;
        }
        for &(a, b) in cut.iter() {
            *deg.entry(a).or_insert(0) += 2;
            *deg.entry(b).or_insert(0) += 2;
        }
        let before = cut.len();
        cut.retain(|&(a, b)| deg[&a] > 2 && deg[&b] > 2);
        if cut.len() == before {
            return;
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Xform3, approx};

    fn check(s: &Solid) -> f64 {
        let r = s.validate();
        assert!(r.is_valid(), "{r}");
        r.volume
    }

    fn bx(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> Solid {
        Solid::box_(v3(x0, y0, z0), v3(x1, y1, z1)).unwrap()
    }

    #[test]
    fn overlapping_boxes() {
        let a = bx(0.0, 0.0, 0.0, 2.0, 2.0, 2.0);
        let b = bx(1.0, 1.0, 1.0, 3.0, 3.0, 3.0);
        assert!(approx(check(&a.union(&b).unwrap()), 15.0, 1e-12));
        assert!(approx(check(&a.intersect(&b).unwrap()), 1.0, 1e-12));
        assert!(approx(check(&a.subtract(&b).unwrap()), 7.0, 1e-12));
        assert!(approx(check(&b.subtract(&a).unwrap()), 7.0, 1e-12));
    }

    #[test]
    fn boxes_sharing_a_face_union_to_one_box() {
        let a = bx(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
        let b = bx(1.0, 0.0, 0.0, 2.0, 1.0, 1.0);
        let u = a.union(&b).unwrap();
        assert!(approx(check(&u), 2.0, 1e-12));
        assert_eq!(u.faces.len(), 6, "{:?}", u.faces);
        assert_eq!(u.verts.len(), 8);
        let i = a.intersect(&b).unwrap();
        assert!(i.is_empty());
        assert!(approx(check(&a.subtract(&b).unwrap()), 1.0, 1e-12));
    }

    #[test]
    fn flush_subtraction_makes_a_notch() {
        let a = bx(0.0, 0.0, 0.0, 4.0, 4.0, 2.0);
        // Same top, inside in x and y: a pocket open at the top.
        let b = bx(1.0, 1.0, 1.0, 3.0, 3.0, 2.0);
        let d = a.subtract(&b).unwrap();
        assert!(approx(check(&d), 32.0 - 4.0, 1e-12));
        // Through slot flush with two faces.
        let c = bx(1.0, -1.0, 0.0, 2.0, 5.0, 2.0);
        let d = a.subtract(&c).unwrap();
        assert!(approx(check(&d), 32.0 - 8.0, 1e-12));
        assert_eq!(d.validate().shells, 2);
    }

    #[test]
    fn identical_and_nested() {
        let a = bx(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
        assert!(approx(check(&a.union(&a).unwrap()), 1.0, 1e-12));
        assert!(approx(check(&a.intersect(&a).unwrap()), 1.0, 1e-12));
        assert!(a.subtract(&a).unwrap().is_empty());
        let big = bx(-1.0, -1.0, -1.0, 2.0, 2.0, 2.0);
        let hollow = big.subtract(&a).unwrap();
        assert!(approx(check(&hollow), 26.0, 1e-12));
        assert_eq!(hollow.validate().shells, 2);
        assert!(approx(check(&big.union(&a).unwrap()), 27.0, 1e-12));
        assert!(approx(check(&big.intersect(&a).unwrap()), 1.0, 1e-12));
    }

    #[test]
    fn cylinder_through_box() {
        let a = bx(-2.0, -2.0, 0.0, 2.0, 2.0, 1.0);
        let n = 32;
        let c = Solid::cylinder(v3(0.0, 0.0, -1.0), 1.0, 3.0, n).unwrap();
        let disk = 0.5 * n as f64 * (std::f64::consts::TAU / n as f64).sin();
        let d = a.subtract(&c).unwrap();
        assert!(approx(check(&d), 16.0 - disk, 1e-12));
        assert_eq!(d.validate().genus, 1);
        let u = a.union(&c).unwrap();
        assert!(approx(check(&u), 16.0 + 2.0 * disk, 1e-12));
        let i = a.intersect(&c).unwrap();
        assert!(approx(check(&i), disk, 1e-12));
    }

    /// A random box, cylinder, sphere or rotated box on a coarse grid, so faces
    /// often coincide, touch, or are tangent.
    pub(crate) fn random_solid(rng: &mut Rng, kind: usize) -> (Solid, String) {
        let snap = |rng: &mut Rng, lo: f64, hi: f64| (rng.range(lo, hi) * 2.0).round() / 2.0;
        match kind % 5 {
            0 | 1 => {
                let p = v3(snap(rng, 0.0, 3.0), snap(rng, 0.0, 3.0), snap(rng, 0.0, 3.0));
                let s = v3(snap(rng, 0.5, 3.0).max(0.5), snap(rng, 0.5, 3.0).max(0.5), snap(rng, 0.5, 3.0).max(0.5));
                (Solid::box_(p, p + s).unwrap(), format!("box {p:?} {s:?}"))
            }
            2 => {
                let c = v3(snap(rng, 0.5, 3.0), snap(rng, 0.5, 3.0), snap(rng, 0.0, 2.5));
                let r = [0.5, 1.0, 1.5][rng.below(3)];
                let h = snap(rng, 0.5, 3.0).max(0.5);
                let n = [4, 8, 12, 16, 24][rng.below(5)];
                (Solid::cylinder(c, r, h, n).unwrap(), format!("cyl {c:?} r={r} h={h} n={n}"))
            }
            3 => {
                let c = v3(snap(rng, 0.5, 3.0), snap(rng, 0.5, 3.0), snap(rng, 0.5, 3.0));
                let r = [0.5, 1.0, 1.5][rng.below(3)];
                let (nl, nb) = [(8, 4), (12, 6), (16, 8)][rng.below(3)];
                (Solid::sphere(c, r, nl, nb).unwrap(), format!("sph {c:?} r={r} {nl}x{nb}"))
            }
            _ => {
                let p = v3(rng.range(0.0, 3.0), rng.range(0.0, 3.0), rng.range(0.0, 3.0));
                let s = v3(rng.range(0.5, 2.5), rng.range(0.5, 2.5), rng.range(0.5, 2.5));
                let axis = v3(rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(-1.0, 1.0));
                let ang = rng.range(0.0, 3.0);
                let b = Solid::box_(p, p + s).unwrap().transform(&Xform3::rotate_about(p + s * 0.5, axis, ang));
                (b, format!("rotbox {p:?} {s:?} axis {axis:?} ang {ang}"))
            }
        }
    }

    /// Run all three booleans and check validity and inclusion–exclusion; `Err` describes a failure.
    pub(crate) fn check_triple(a: &Solid, b: &Solid) -> std::result::Result<(), String> {
        let (va, vb) = (a.volume(), b.volume());
        let vol = |op: BoolOp3| -> std::result::Result<f64, String> {
            let s = boolean(a, b, op).map_err(|e| format!("{op:?}: {e}"))?;
            if s.is_empty() {
                return Ok(0.0);
            }
            let r = s.validate();
            if !r.is_valid() {
                return Err(format!("{op:?} invalid: {r}"));
            }
            Ok(r.volume)
        };
        let (vu, vi, vd) = (vol(BoolOp3::Union)?, vol(BoolOp3::Intersect)?, vol(BoolOp3::Subtract)?);
        let scale = va.max(vb).max(1e-300);
        if ((vu + vi) - (va + vb)).abs() > 1e-9 * scale {
            return Err(format!("union+intersect {vu}+{vi} != {va}+{vb}"));
        }
        if (vd - (va - vi)).abs() > 1e-9 * scale {
            return Err(format!("subtract {vd} != {va}-{vi}"));
        }
        Ok(())
    }

    #[test]
    fn random_inclusion_exclusion() {
        let mut rng = Rng::new(20261210);
        let mut fails = Vec::new();
        let n = 1500;
        let mut overlapping = 0;
        for case in 0..n {
            let (a, da) = random_solid(&mut rng, case);
            let (b, db) = random_solid(&mut rng, case / 5 + case % 3);
            if a.intersect(&b).is_ok_and(|s| !s.is_empty()) {
                overlapping += 1;
            }
            if let Err(e) = check_triple(&a, &b) {
                fails.push(format!("case {case}: A={da} B={db}: {e}"));
            }
        }
        eprintln!("{overlapping} of {n} pairs overlap; retries so far {}", RETRIES.load(std::sync::atomic::Ordering::Relaxed));
        assert!(overlapping > n / 3);
        assert!(fails.is_empty(), "{} of {n} failed:\n{}", fails.len(), fails.join("\n"));
    }

    #[test]
    fn chained_booleans() {
        let mut rng = Rng::new(99);
        let mut fails = Vec::new();
        for chain in 0..40 {
            let (mut s, _) = random_solid(&mut rng, chain);
            for step in 0..6 {
                let (b, db) = random_solid(&mut rng, chain + step + 1);
                if let Err(e) = check_triple(&s, &b) {
                    fails.push(format!("chain {chain} step {step} B={db}: {e}"));
                    break;
                }
                let op = [BoolOp3::Union, BoolOp3::Subtract, BoolOp3::Union, BoolOp3::Intersect][step % 4];
                let next = boolean(&s, &b, op).unwrap();
                if next.is_empty() {
                    break;
                }
                s = next;
            }
        }
        eprintln!("chained: retries so far {}", RETRIES.load(std::sync::atomic::Ordering::Relaxed));
        assert!(fails.is_empty(), "{} failed:\n{}", fails.len(), fails.join("\n"));
    }

    #[test]
    fn rotated_curved_solids() {
        let mut rng = Rng::new(5);
        let mut fails = Vec::new();
        for case in 0..150 {
            let rot = |rng: &mut Rng, s: Solid| {
                let axis = v3(rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(-1.0, 1.0));
                let c = v3(rng.range(0.0, 2.0), rng.range(0.0, 2.0), rng.range(0.0, 2.0));
                s.transform(&Xform3::rotate_about(c, axis, rng.range(0.0, 6.0)))
            };
            let (r, h, n) = (rng.range(0.5, 1.5), rng.range(1.0, 3.0), 4 + rng.below(30));
            let base = Solid::cylinder(v3(1.0, 1.0, 0.0), r, h, n).unwrap();
            let a = rot(&mut rng, base);
            let other = match case % 3 {
                0 => {
                    let (r, nl, nb) = (rng.range(0.5, 1.5), 6 + rng.below(20), 3 + rng.below(10));
                    Solid::sphere(v3(1.0, 1.5, 1.0), r, nl, nb).unwrap()
                }
                1 => {
                    let (r0, r1, h, n) = (rng.range(0.5, 1.5), rng.range(0.0, 0.5), rng.range(1.0, 3.0), 3 + rng.below(20));
                    Solid::cone(v3(1.5, 1.0, 0.5), r0, r1, h, n).unwrap()
                }
                _ => {
                    let (n, m) = (8 + rng.below(16), 4 + rng.below(8));
                    Solid::torus(v3(1.0, 1.0, 1.0), 1.2, 0.4, n, m).unwrap()
                }
            };
            let b = rot(&mut rng, other);
            if let Err(e) = check_triple(&a, &b) {
                fails.push(format!("case {case}: {e}"));
            }
        }
        assert!(fails.is_empty(), "{} failed:\n{}", fails.len(), fails.join("\n"));
    }

    #[test]
    fn coaxial_and_concentric() {
        // Coaxial cylinders sharing every other vertex, flush caps.
        let a = Solid::cylinder(Vec3::ZERO, 1.0, 2.0, 8).unwrap();
        let b = Solid::cylinder(Vec3::ZERO, 1.0, 2.0, 16).unwrap();
        check_triple(&a, &b).unwrap();
        assert!(approx(check(&a.intersect(&b).unwrap()), a.volume(), 1e-12));
        let c = Solid::cylinder(v3(0.0, 0.0, 1.0), 1.0, 2.0, 16).unwrap();
        check_triple(&a, &c).unwrap();
        // Concentric spheres of different resolutions.
        let s1 = Solid::sphere(Vec3::ZERO, 1.0, 12, 6).unwrap();
        let s2 = Solid::sphere(Vec3::ZERO, 1.0, 24, 12).unwrap();
        check_triple(&s1, &s2).unwrap();
        let s3 = Solid::sphere(Vec3::ZERO, 0.5, 12, 6).unwrap();
        let shell = s2.subtract(&s3).unwrap();
        assert_eq!(shell.validate().shells, 2);
        check_triple(&shell, &a).unwrap();
    }

    #[test]
    fn near_tolerance_offsets_and_far_coordinates() {
        let mut fails = Vec::new();
        for &eps in &[0.0, 1e-14, 1e-12, 1e-10, 1e-9, 1e-8, 1e-6] {
            let a = bx(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
            let b = bx(1.0 + eps, 0.25, 0.25 - eps, 2.0, 0.75, 1.0 + eps);
            if let Err(e) = check_triple(&a, &b) {
                fails.push(format!("touch eps={eps}: {e}"));
            }
            let b = bx(1.0 - eps, 0.25, 0.25, 2.0, 0.75, 0.75);
            if let Err(e) = check_triple(&a, &b) {
                fails.push(format!("overlap eps={eps}: {e}"));
            }
            let c = Solid::cylinder(v3(0.5, 0.5, eps), 0.3, 1.0 - 2.0 * eps, 16).unwrap();
            if let Err(e) = check_triple(&a, &c) {
                fails.push(format!("cyl eps={eps}: {e}"));
            }
        }
        let far = Xform3::translate(v3(1e6, -2e6, 3e5));
        let a = Solid::cylinder(Vec3::ZERO, 1.0, 2.0, 24).unwrap().transform(&far);
        let b = bx(-0.5, -2.0, 0.5, 0.5, 2.0, 1.5).transform(&far);
        if let Err(e) = check_triple(&a, &b) {
            fails.push(format!("far: {e}"));
        }
        assert!(fails.is_empty(), "{}", fails.join("\n"));
    }

    #[test]
    fn rotated_cases() {
        let a = bx(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
        let b = a.transform(&(Xform3::rotate_about(v3(0.5, 0.5, 0.5), v3(1.0, 1.0, 1.0), 0.7)));
        let u = a.union(&b).unwrap();
        let i = a.intersect(&b).unwrap();
        let (vu, vi) = (check(&u), check(&i));
        assert!(approx(vu + vi, 2.0, 1e-12), "{vu} + {vi}");
        let d = a.subtract(&b).unwrap();
        assert!(approx(check(&d), 1.0 - vi, 1e-12));
    }
}
