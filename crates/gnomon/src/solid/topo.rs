//! Cleanup passes shared by the solid operations: welding, compaction,
//! splitting non-manifold contacts, merging coplanar faces and removing
//! redundant collinear vertices.

use super::spatial::PointGrid;
use super::{Face, Solid, plane_frame};
use crate::math::{Vec2, Vec3, orient2d, v2};
use std::collections::{HashMap, HashSet};

/// Disjoint sets with path halving; the smallest index of a set is its root.
#[derive(Clone, Debug)]
pub struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    pub fn new(n: usize) -> UnionFind {
        UnionFind { parent: (0..n).collect() }
    }
    pub fn push(&mut self) -> usize {
        self.parent.push(self.parent.len());
        self.parent.len() - 1
    }
    pub fn len(&self) -> usize {
        self.parent.len()
    }
    pub fn is_empty(&self) -> bool {
        self.parent.is_empty()
    }
    pub fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }
    /// The root of `x` without compressing paths (for shared borrows).
    pub fn root(&self, mut x: usize) -> usize {
        while self.parent[x] != x {
            x = self.parent[x];
        }
        x
    }
    pub fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            let (lo, hi) = (ra.min(rb), ra.max(rb));
            self.parent[hi] = lo;
        }
    }
}

/// Remove repeated consecutive vertices and there-and-back spikes from a loop.
pub fn clean_loop(l: &mut Vec<usize>) {
    loop {
        let n = l.len();
        if n < 3 {
            return;
        }
        let mut changed = false;
        let mut out: Vec<usize> = Vec::with_capacity(n);
        for &v in l.iter() {
            if out.last() != Some(&v) {
                out.push(v);
            }
        }
        while out.len() > 1 && out[0] == *out.last().unwrap() {
            out.pop();
        }
        if out.len() != n {
            changed = true;
        }
        // Spike a, b, a: drop b and the second a.
        let m = out.len();
        if m >= 3 {
            if let Some(i) = (0..m).find(|&i| out[i] == out[(i + 2) % m]) {
                let j = (i + 1) % m;
                let k = (i + 2) % m;
                let (j, k) = (j.max(k), j.min(k));
                out.remove(j);
                out.remove(k);
                changed = true;
            }
        }
        *l = out;
        if !changed {
            return;
        }
    }
}

/// Clean every loop, dropping degenerate holes and faces whose outer loop collapsed.
pub fn clean_faces(s: &mut Solid) {
    let mut faces = Vec::with_capacity(s.faces.len());
    for f in s.faces.drain(..) {
        let mut loops = Vec::with_capacity(f.loops.len());
        for (k, mut l) in f.loops.into_iter().enumerate() {
            clean_loop(&mut l);
            if l.len() >= 3 {
                loops.push(l);
            } else if k == 0 {
                loops.clear();
                break;
            }
        }
        if !loops.is_empty() {
            faces.push(Face { loops });
        }
    }
    s.faces = faces;
}

/// Merge vertices closer than `tol` (the first of each cluster keeps its position).
pub fn weld(s: &Solid, tol: f64) -> Solid {
    let mut grid = PointGrid::new(tol.max(1e-300));
    let mut verts: Vec<Vec3> = Vec::new();
    let mut map = vec![0usize; s.verts.len()];
    for (i, &p) in s.verts.iter().enumerate() {
        let found = grid.near(p).into_iter().find(|&j| verts[j].approx_eq(p, tol));
        map[i] = match found {
            Some(j) => j,
            None => {
                verts.push(p);
                grid.insert(p, verts.len() - 1);
                verts.len() - 1
            }
        };
    }
    let mut out = Solid { verts, faces: s.faces.iter().map(|f| Face { loops: f.loops.iter().map(|l| l.iter().map(|&i| map[i]).collect()).collect() }).collect() };
    clean_faces(&mut out);
    out
}

/// Drop vertices no face uses and renumber the rest in order of first use.
pub fn compact(s: &Solid) -> Solid {
    let mut map = vec![usize::MAX; s.verts.len()];
    let mut verts = Vec::new();
    let mut faces = Vec::with_capacity(s.faces.len());
    for f in &s.faces {
        let loops = f
            .loops
            .iter()
            .map(|l| {
                l.iter()
                    .map(|&i| {
                        if map[i] == usize::MAX {
                            map[i] = verts.len();
                            verts.push(s.verts[i]);
                        }
                        map[i]
                    })
                    .collect()
            })
            .collect();
        faces.push(Face { loops });
    }
    Solid { verts, faces }
}

/// The usual cleanup after an operation: separate shells that touch along
/// edges or at vertices, merge coplanar neighbouring faces, remove collinear
/// vertices that only two faces share, and drop unused vertices.
pub fn simplify(s: &Solid, tol: f64) -> Solid {
    let mut s = split_nonmanifold(s);
    s = merge_coplanar(&s, tol);
    remove_collinear(&mut s, tol);
    compact(&s)
}

impl Solid {
    /// Build a solid from a polygon mesh as read from a file; see [`Solid::from_faces`].
    pub fn from_mesh(verts: Vec<Vec3>, polys: Vec<Vec<usize>>) -> Solid {
        Solid::from_faces(verts, polys.into_iter().map(Face::new).collect())
    }

    /// Build a solid from faces as read from a file: vertices with identical
    /// coordinates are merged, collapsed loops dropped, faces that are not
    /// planar split into triangles, neighbouring faces made to agree on
    /// orientation with each shell turned outward, and shells that touch
    /// along edges or at vertices separated. Run [`Solid::validate`] on the
    /// result to see whether the mesh was closed.
    pub fn from_faces(verts: Vec<Vec3>, faces: Vec<Face>) -> Solid {
        let mut ids: HashMap<[u64; 3], usize> = HashMap::new();
        let mut map = Vec::with_capacity(verts.len());
        let mut out = Vec::new();
        for p in verts {
            // +0.0 turns -0.0 into 0.0 so both weld.
            let key = [(p.x + 0.0).to_bits(), (p.y + 0.0).to_bits(), (p.z + 0.0).to_bits()];
            map.push(*ids.entry(key).or_insert_with(|| {
                out.push(p);
                out.len() - 1
            }));
        }
        let faces = faces
            .into_iter()
            .filter(|f| !f.loops.is_empty() && f.loops.iter().flatten().all(|&i| i < map.len()))
            .map(|f| Face { loops: f.loops.iter().map(|l| l.iter().map(|&i| map[i]).collect()).collect() })
            .collect();
        let mut s = Solid { verts: out, faces };
        clean_faces(&mut s);
        let tol = 1e-9 * s.scale();
        let mut faces = Vec::with_capacity(s.faces.len());
        for fi in 0..s.faces.len() {
            if s.faces[fi].loops.iter().map(Vec::len).sum::<usize>() > 3 && s.face_flatness(fi) > tol {
                faces.extend(s.face_triangles(fi).into_iter().map(|t| Face::new(t.to_vec())));
            } else {
                faces.push(s.faces[fi].clone());
            }
        }
        s.faces = faces;
        orient_consistently(&mut s);
        compact(&split_nonmanifold(&s))
    }
}

/// Make neighbouring faces agree on orientation (flipping faces breadth-first
/// across shared edges), then orient each shell by its nesting depth: outward
/// when an even number of other shells encloses it, inward (a void) when the
/// number is odd. For meshes read from files whose faces are wound
/// inconsistently; a valid solid is left unchanged.
pub fn orient_consistently(s: &mut Solid) {
    let mut shells: Vec<Vec<usize>> = Vec::new();
    let mut by_edge: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (fi, f) in s.faces.iter().enumerate() {
        for (a, b) in f.edges() {
            by_edge.entry((a.min(b), a.max(b))).or_default().push(fi);
        }
    }
    let n = s.faces.len();
    let mut seen = vec![false; n];
    for start in 0..n {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let mut shell = vec![start];
        let mut queue = std::collections::VecDeque::from([start]);
        while let Some(f) = queue.pop_front() {
            let edges: Vec<(usize, usize)> = s.faces[f].edges().collect();
            for (a, b) in edges {
                let Some(nb) = by_edge.get(&(a.min(b), a.max(b))) else { continue };
                if nb.len() != 2 {
                    continue;
                }
                let g = if nb[0] == f { nb[1] } else { nb[0] };
                if seen[g] {
                    continue;
                }
                // g must use the edge as b → a.
                if s.faces[g].edges().any(|e| e == (a, b)) {
                    for l in &mut s.faces[g].loops {
                        l.reverse();
                    }
                }
                seen[g] = true;
                shell.push(g);
                queue.push_back(g);
            }
        }
        shells.push(shell);
    }
    let parts: Vec<Solid> = shells.iter().map(|sh| Solid { verts: s.verts.clone(), faces: sh.iter().map(|&f| s.faces[f].clone()).collect() }).collect();
    let boxes: Vec<_> = parts.iter().map(Solid::bbox).collect();
    let vols: Vec<f64> = parts.iter().map(Solid::volume).collect();
    for (i, sh) in shells.iter().enumerate() {
        let p = s.verts[s.faces[sh[0]].loops[0][0]];
        let depth = (0..parts.len())
            .filter(|&j| j != i && boxes[j].min.x <= boxes[i].min.x && boxes[j].min.y <= boxes[i].min.y && boxes[j].min.z <= boxes[i].min.z)
            .filter(|&j| boxes[j].max.x >= boxes[i].max.x && boxes[j].max.y >= boxes[i].max.y && boxes[j].max.z >= boxes[i].max.z)
            .filter(|&j| parts[j].winding_number(p).is_some_and(|w| w != 0))
            .count();
        if (vols[i] < 0.0) != (depth % 2 == 1) {
            for &f in sh {
                for l in &mut s.faces[f].loops {
                    l.reverse();
                }
            }
        }
    }
}

/// A half-edge occurrence: face, loop, position of its start vertex.
type Corner = (usize, usize, usize);

/// Make a solid manifold by giving each fan of faces around a vertex its own vertex.
///
/// Where more than two faces meet at an edge (shells touching along it), the
/// half-edges are sorted by angle about the edge and each is paired with the
/// neighbour across the material wedge. Then the faces around every vertex are
/// walked through the pairs; each separate fan after the first gets a copy of
/// the vertex. Coincident copies keep shells that touch topologically apart.
pub fn split_nonmanifold(s: &Solid) -> Solid {
    let mut out = s.clone();
    let mut groups: HashMap<(usize, usize), Vec<Corner>> = HashMap::new();
    for (fi, f) in s.faces.iter().enumerate() {
        for (li, l) in f.loops.iter().enumerate() {
            for i in 0..l.len() {
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                groups.entry((a.min(b), a.max(b))).or_default().push((fi, li, i));
            }
        }
    }
    let he = |c: Corner| {
        let l = &s.faces[c.0].loops[c.1];
        (l[c.2], l[(c.2 + 1) % l.len()])
    };
    let needs_pairing = groups.values().any(|g| g.len() != 2);
    let mut partner: HashMap<Corner, Corner> = HashMap::new();
    let normals: Vec<Vec3> = (0..s.faces.len()).map(|f| s.face_normal(f)).collect();
    for (&(lo, hi), g) in &groups {
        if g.len() == 2 {
            let (a0, _) = he(g[0]);
            let (a1, _) = he(g[1]);
            if a0 != a1 {
                partner.insert(g[0], g[1]);
                partner.insert(g[1], g[0]);
            }
            continue;
        }
        let fwd = g.iter().filter(|&&c| he(c).0 == lo).count();
        if fwd * 2 != g.len() {
            continue;
        }
        let e = (s.verts[hi] - s.verts[lo]).norm();
        let (x, y) = plane_frame(e);
        let mut sorted: Vec<(f64, Corner, bool)> = g
            .iter()
            .map(|&c| {
                let forward = he(c).0 == lo;
                let dir = if forward { e } else { -e };
                let w = normals[c.0].cross(dir);
                (w.dot(y).atan2(w.dot(x)), c, forward)
            })
            .collect();
        sorted.sort_by(|p, q| p.0.total_cmp(&q.0));
        let k = sorted.len();
        let ok = (0..k).all(|i| sorted[i].2 != sorted[(i + k - 1) % k].2);
        if !ok {
            continue;
        }
        for i in 0..k {
            if sorted[i].2 {
                let p = sorted[(i + k - 1) % k].1;
                partner.insert(sorted[i].1, p);
                partner.insert(p, sorted[i].1);
            }
        }
    }
    // Fans around each vertex: corner (f, l, i) at vertex l[i]; its outgoing
    // half-edge starts at i, its incoming one at i - 1.
    let mut corners_of: HashMap<usize, Vec<Corner>> = HashMap::new();
    for (fi, f) in s.faces.iter().enumerate() {
        for (li, l) in f.loops.iter().enumerate() {
            for i in 0..l.len() {
                corners_of.entry(l[i]).or_default().push((fi, li, i));
            }
        }
    }
    let mut vkeys: Vec<usize> = corners_of.keys().copied().collect();
    vkeys.sort_unstable();
    for v in vkeys {
        let corners = &corners_of[&v];
        if corners.len() < 2 || (!needs_pairing && corners.len() < 3) {
            continue;
        }
        let set: HashSet<Corner> = corners.iter().copied().collect();
        let mut seen: HashSet<Corner> = HashSet::new();
        let mut fans: Vec<Vec<Corner>> = Vec::new();
        for &c in corners {
            if seen.contains(&c) {
                continue;
            }
            // Walk both ways from c so open chains are collected whole.
            let mut fan = vec![c];
            seen.insert(c);
            let mut cur = c;
            while let Some(&p) = partner.get(&cur) {
                // p is the reverse of cur's outgoing edge; its end is v, so the next corner is p's successor.
                let l = &s.faces[p.0].loops[p.1];
                let nc = (p.0, p.1, (p.2 + 1) % l.len());
                if !set.contains(&nc) || !seen.insert(nc) {
                    break;
                }
                fan.push(nc);
                cur = nc;
            }
            let mut cur = c;
            loop {
                let l = &s.faces[cur.0].loops[cur.1];
                let inc = (cur.0, cur.1, (cur.2 + l.len() - 1) % l.len());
                let Some(&p) = partner.get(&inc) else { break };
                let pc = p;
                if !set.contains(&pc) || !seen.insert(pc) {
                    break;
                }
                fan.push(pc);
                cur = pc;
            }
            fans.push(fan);
        }
        for fan in fans.iter().skip(1) {
            let nv = out.verts.len();
            out.verts.push(s.verts[v]);
            for &(f, l, i) in fan {
                out.faces[f].loops[l][i] = nv;
            }
        }
    }
    out
}

fn coplanar(s: &Solid, planes: &[(Vec3, f64)], f: usize, g: usize, tol: f64) -> bool {
    let (nf, df) = planes[f];
    let (ng, dg) = planes[g];
    if nf.dot(ng) < 1.0 - 1e-9 {
        return false;
    }
    s.faces[g].loops.iter().flatten().all(|&i| (nf.dot(s.verts[i]) - df).abs() <= tol)
        && s.faces[f].loops.iter().flatten().all(|&i| (ng.dot(s.verts[i]) - dg).abs() <= tol)
}

/// Merge edge-adjacent faces that lie in one plane (within `tol`) into single faces with holes.
pub fn merge_coplanar(s: &Solid, tol: f64) -> Solid {
    let nf = s.faces.len();
    let planes: Vec<(Vec3, f64)> = (0..nf).map(|f| s.face_plane(f)).collect();
    let mut owner: HashMap<(usize, usize), usize> = HashMap::new();
    for (fi, f) in s.faces.iter().enumerate() {
        for e in f.edges() {
            owner.insert(e, fi);
        }
    }
    let mut uf = UnionFind::new(nf);
    for (fi, f) in s.faces.iter().enumerate() {
        for (a, b) in f.edges() {
            if let Some(&g) = owner.get(&(b, a)) {
                if g != fi && uf.find(g) != uf.find(fi) && coplanar(s, &planes, fi, g, tol) {
                    uf.union(fi, g);
                }
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for f in 0..nf {
        groups.entry(uf.find(f)).or_default().push(f);
    }
    let mut keys: Vec<usize> = groups.keys().copied().collect();
    keys.sort_unstable();
    let mut faces = Vec::with_capacity(nf);
    for k in keys {
        let g = &groups[&k];
        if g.len() == 1 {
            faces.push(s.faces[g[0]].clone());
            continue;
        }
        match merge_group(s, g, planes[g[0]].0) {
            Some(fs) => faces.extend(fs),
            None => faces.extend(g.iter().map(|&f| s.faces[f].clone())),
        }
    }
    Solid { verts: s.verts.clone(), faces }
}

/// The union of a group of coplanar faces as faces with holes; `None` if tracing fails.
fn merge_group(s: &Solid, group: &[usize], n: Vec3) -> Option<Vec<Face>> {
    let mut edges: HashSet<(usize, usize)> = HashSet::new();
    for &f in group {
        for e in s.faces[f].edges() {
            edges.insert(e);
        }
    }
    let boundary: Vec<(usize, usize)> = edges.iter().copied().filter(|&(a, b)| !edges.contains(&(b, a))).collect();
    let (u, v) = plane_frame(n);
    let to2 = |i: usize| v2(s.verts[i].dot(u), s.verts[i].dot(v));
    let loops = trace_loops(&boundary, &to2)?;
    Some(assemble_faces(loops, &to2))
}

/// Chain directed edges into closed loops. At a vertex with several outgoing
/// edges, take the first one clockwise from the way back, so loops that touch
/// at a vertex stay separate (the region lies to the left of every edge).
pub fn trace_loops(edges: &[(usize, usize)], to2: &impl Fn(usize) -> Vec2) -> Option<Vec<Vec<usize>>> {
    let mut out_of: HashMap<usize, Vec<usize>> = HashMap::new();
    for &(a, b) in edges {
        out_of.entry(a).or_default().push(b);
    }
    let mut used: HashSet<(usize, usize)> = HashSet::new();
    let mut loops = Vec::new();
    let mut order: Vec<(usize, usize)> = edges.to_vec();
    order.sort_unstable();
    for &(a0, b0) in &order {
        if used.contains(&(a0, b0)) {
            continue;
        }
        let mut lp = vec![a0];
        used.insert((a0, b0));
        let (mut a, mut b) = (a0, b0);
        let mut guard = 0;
        while b != a0 {
            guard += 1;
            if guard > edges.len() + 1 {
                return None;
            }
            lp.push(b);
            let cands: Vec<usize> = out_of.get(&b)?.iter().copied().filter(|&c| !used.contains(&(b, c))).collect();
            let c = match cands.len() {
                0 => return None,
                1 => cands[0],
                _ => pick_clockwise(to2(a), to2(b), &cands, to2),
            };
            used.insert((b, c));
            a = b;
            b = c;
        }
        loops.push(lp);
    }
    Some(loops)
}

/// Among candidate next vertices from `b` (arrived from `a`), the first clockwise from the direction back to `a`.
pub fn pick_clockwise(a: Vec2, b: Vec2, cands: &[usize], to2: &impl Fn(usize) -> Vec2) -> usize {
    let back = (a - b).angle();
    let mut best = cands[0];
    let mut best_turn = f64::INFINITY;
    for &c in cands {
        let d = (to2(c) - b).angle();
        // Clockwise sweep from `back` to `d`, in (0, 2π].
        let mut t = back - d;
        while t <= 0.0 {
            t += std::f64::consts::TAU;
        }
        while t > std::f64::consts::TAU {
            t -= std::f64::consts::TAU;
        }
        if t < best_turn {
            best_turn = t;
            best = c;
        }
    }
    best
}

/// Group traced loops into faces: counter-clockwise loops are outer
/// boundaries, clockwise ones holes, each assigned to the smallest outer loop around it.
pub fn assemble_faces(loops: Vec<Vec<usize>>, to2: &impl Fn(usize) -> Vec2) -> Vec<Face> {
    let area = |l: &[usize]| {
        let p: Vec<Vec2> = l.iter().map(|&i| to2(i)).collect();
        crate::math::polygon_area(&p)
    };
    let mut outers: Vec<(Vec<usize>, f64)> = Vec::new();
    let mut holes: Vec<Vec<usize>> = Vec::new();
    for l in loops {
        let a = area(&l);
        if a > 0.0 {
            outers.push((l, a));
        } else if a < 0.0 {
            holes.push(l);
        }
    }
    let mut faces: Vec<Face> = outers.iter().map(|(l, _)| Face::new(l.clone())).collect();
    for h in holes {
        let mut best: Option<(usize, f64)> = None;
        for (k, (o, a)) in outers.iter().enumerate() {
            if loop_contains_loop(o, &h, to2) && best.is_none_or(|(_, ba)| *a < ba) {
                best = Some((k, *a));
            }
        }
        if let Some((k, _)) = best {
            faces[k].loops.push(h);
        } else if outers.len() == 1 {
            faces[0].loops.push(h);
        }
    }
    faces
}

/// True when the clockwise loop `inner` (a hole) lies inside the counter-clockwise loop
/// `outer`. Decided exactly at a vertex of `inner` not on `outer`; a loop with exactly
/// the hole's vertices is the region the hole bounds and never contains it; otherwise
/// a point just left of the hole's longest edge (inside the face around the hole) is tested.
fn loop_contains_loop(outer: &[usize], inner: &[usize], to2: &impl Fn(usize) -> Vec2) -> bool {
    let oset: HashSet<usize> = outer.iter().copied().collect();
    let poly: Vec<Vec2> = outer.iter().map(|&i| to2(i)).collect();
    if let Some(&v) = inner.iter().find(|v| !oset.contains(v)) {
        return winding(&poly, to2(v)) != 0;
    }
    let iset: HashSet<usize> = inner.iter().copied().collect();
    if iset == oset {
        return false;
    }
    let n = inner.len();
    let k = (0..n).max_by(|&i, &j| to2(inner[i]).dist2(to2(inner[(i + 1) % n])).total_cmp(&to2(inner[j]).dist2(to2(inner[(j + 1) % n])))).unwrap_or(0);
    let (a, b) = (to2(inner[k]), to2(inner[(k + 1) % n]));
    let m = a.mid(b) + (b - a).perp() * 1e-7;
    winding(&poly, m) != 0
}

/// Winding number of a closed polygon around `p` using exact orientation tests.
pub fn winding(poly: &[Vec2], p: Vec2) -> i32 {
    let n = poly.len();
    let mut w = 0;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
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

/// Remove vertices that lie on a straight line between their only two
/// neighbours, from both faces that use them.
pub fn remove_collinear(s: &mut Solid, tol: f64) {
    let mut nbrs: HashMap<usize, HashSet<usize>> = HashMap::new();
    for f in &s.faces {
        for (a, b) in f.edges() {
            nbrs.entry(a).or_default().insert(b);
            nbrs.entry(b).or_default().insert(a);
        }
    }
    let mut cands: Vec<usize> = nbrs.iter().filter(|(_, n)| n.len() == 2).map(|(&v, _)| v).collect();
    cands.sort_unstable();
    let mut removed: HashSet<usize> = HashSet::new();
    for v in cands {
        let Some(nv) = nbrs.get(&v) else { continue };
        if nv.len() != 2 {
            continue;
        }
        let mut it = nv.iter().copied();
        let (a, b) = (it.next().unwrap(), it.next().unwrap());
        if nbrs.get(&a).is_some_and(|n| n.contains(&b)) {
            continue;
        }
        let (pa, pb, pv) = (s.verts[a], s.verts[b], s.verts[v]);
        let d = pb - pa;
        let l2 = d.len2();
        if l2 <= 0.0 {
            continue;
        }
        let t = (pv - pa).dot(d) / l2;
        if t <= 0.0 || t >= 1.0 || (pa + d * t).dist(pv) > tol {
            continue;
        }
        // Each loop through v must keep at least three vertices.
        if s.faces.iter().flat_map(|f| f.loops.iter()).any(|l| l.contains(&v) && l.len() <= 3) {
            continue;
        }
        for f in &mut s.faces {
            for l in &mut f.loops {
                l.retain(|&x| x != v);
            }
        }
        removed.insert(v);
        nbrs.remove(&v);
        if let Some(n) = nbrs.get_mut(&a) {
            n.remove(&v);
            n.insert(b);
        }
        if let Some(n) = nbrs.get_mut(&b) {
            n.remove(&v);
            n.insert(a);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::v3;

    #[test]
    fn coplanar_split_faces_merge_back() {
        // A cube whose top face is split into two triangles and whose front face has a midpoint on an edge.
        let mut c = super::super::tests::unit_cube();
        c.faces[1] = Face::new(vec![4, 5, 6]);
        c.faces.push(Face::new(vec![4, 6, 7]));
        let m = merge_coplanar(&c, 1e-9);
        assert_eq!(m.faces.len(), 6);
        assert!(m.validate().is_valid());
        let mut c = super::super::tests::unit_cube();
        c.verts.push(v3(0.5, 0.0, 0.0));
        c.faces[0] = Face::new(vec![0, 3, 2, 1, 8]);
        c.faces[2] = Face::new(vec![0, 8, 1, 5, 4]);
        assert!(c.validate().is_valid());
        remove_collinear(&mut c, 1e-9);
        let c = compact(&c);
        assert_eq!(c.verts.len(), 8);
        assert!(c.validate().is_valid());
    }

    #[test]
    fn edge_touching_cubes_are_separated() {
        let a = super::super::tests::unit_cube();
        let b = a.transform(&crate::math::Xform3::translate(v3(1.0, 1.0, 0.0)));
        // Weld the shared edge so four faces meet there.
        let both = weld(&Solid::merge_disjoint(&[a, b]), 1e-12);
        let r = both.validate();
        assert!(!r.manifold);
        let fixed = split_nonmanifold(&both);
        let r = fixed.validate();
        assert!(r.is_valid(), "{r}");
        assert_eq!(r.shells, 2);
    }
}
