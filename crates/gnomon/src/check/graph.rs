//! Joining pieces end to end into paths, and nesting closed paths into outlines and holes.

use super::overlap::{Off, pairs};
use super::{Check, Extra, Gap, Mark, Piece};
use crate::geom::*;
use crate::math::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::f64::consts::TAU;

/// Pieces that follow one another. `true` runs a piece start to end.
#[derive(Clone, Debug)]
pub struct Path {
    pub run: Vec<(usize, bool)>,
    pub closed: bool,
    /// One end or both touch nothing.
    pub loose: bool,
}

/// A closed path.
#[derive(Clone, Debug)]
pub struct Loop {
    pub run: Vec<(usize, bool)>,
    /// Lines and arcs exact; ellipses and splines as short chords.
    pub poly: Polyline2,
    pub area: f64,
    pub len: f64,
    pub bbox: Bbox2,
    /// How many loops this one lies inside: even is an outline, odd is a hole.
    pub depth: usize,
    pub parent: Option<usize>,
    /// Centre and radius, for a round one.
    pub circle: Option<(Vec2, f64)>,
    /// Sides, for a circle that was saved as straight lines.
    pub facets: usize,
}

pub(super) const NONE: usize = usize::MAX;

/// Points in square cells, for finding near neighbours.
struct Grid {
    cell: f64,
    map: HashMap<(i64, i64), Vec<usize>>,
}

impl Grid {
    fn new(pts: impl Iterator<Item = (usize, Vec2)>, cell: f64) -> Grid {
        let mut g = Grid { cell, map: HashMap::new() };
        for (i, p) in pts {
            g.map.entry(g.key(p)).or_default().push(i);
        }
        g
    }
    fn key(&self, p: Vec2) -> (i64, i64) {
        ((p.x / self.cell).floor() as i64, (p.y / self.cell).floor() as i64)
    }
    fn near(&self, p: Vec2, mut f: impl FnMut(usize)) {
        let (x, y) = self.key(p);
        for i in x - 1..=x + 1 {
            for j in y - 1..=y + 1 {
                if let Some(v) = self.map.get(&(i, j)) {
                    v.iter().for_each(|&k| f(k));
                }
            }
        }
    }
}

impl Check {
    fn live(&self, i: usize) -> bool {
        !self.pieces[i].shared && self.pieces[i].n[0] != NONE
    }

    pub(super) fn degrees(&self) -> Vec<u32> {
        let mut d = vec![0u32; self.nodes.len()];
        for i in 0..self.pieces.len() {
            if self.live(i) {
                d[self.pieces[i].n[0]] += 1;
                d[self.pieces[i].n[1]] += 1;
            }
        }
        d
    }

    /// Give every piece its end nodes.
    pub(super) fn connect(&mut self, off: Vec<Off>) {
        let origin = if self.bbox.is_empty() { Vec2::ZERO } else { self.bbox.center() };
        let fine = (self.bbox.diag() * 1e-10).max(1e-9);
        let tol = self.tol;
        // Ends at the same point first, so that a curve saved as very short lines stays a curve.
        let mut nodes: Vec<Vec2> = Vec::new();
        let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        let key = |p: Vec2| (((p.x - origin.x) / (2.0 * fine)).floor() as i64, ((p.y - origin.y) / (2.0 * fine)).floor() as i64);
        let mut node = |p: Vec2| -> usize {
            let (x, y) = key(p);
            for i in x - 1..=x + 1 {
                for j in y - 1..=y + 1 {
                    if let Some(&k) = cells.get(&(i, j)).and_then(|v| v.iter().find(|&&k| nodes[k].dist(p) <= fine)) {
                        return k;
                    }
                }
            }
            nodes.push(p);
            cells.entry((x, y)).or_default().push(nodes.len() - 1);
            nodes.len() - 1
        };
        for p in &mut self.pieces {
            p.n = if p.len <= fine { [NONE, NONE] } else { [node(p.curve.start()), node(p.curve.end())] };
        }
        self.nodes = nodes;
        // Then ends that touch nothing: to each other, to a corner, and to the middle of a line.
        let ends = self.free_ends();
        let at: Vec<Vec2> = ends.iter().map(|&e| self.end(e)).collect();
        let grid = Grid::new(at.iter().copied().enumerate(), tol);
        let mut cand: Vec<(f64, usize, usize)> = Vec::new();
        for i in 0..ends.len() {
            grid.near(at[i], |j| {
                let d = at[i].dist(at[j]);
                if j > i && d <= tol && (ends[i].0 != ends[j].0 || self.pieces[ends[i].0].len > 4.0 * tol) {
                    cand.push((d, i, j));
                }
            });
        }
        cand.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut done = vec![false; ends.len()];
        for (_, i, j) in cand {
            if !done[i] && !done[j] {
                (done[i], done[j]) = (true, true);
                let k = self.pieces[ends[i].0].n[ends[i].1];
                self.pieces[ends[j].0].n[ends[j].1] = k;
            }
        }
        if done.iter().any(|d| !d) {
            let deg = self.degrees();
            let grid = Grid::new(self.nodes.iter().copied().enumerate().filter(|(i, _)| deg[*i] > 0), tol);
            for (i, &(p, e)) in ends.iter().enumerate() {
                if done[i] {
                    continue;
                }
                let own = self.pieces[p].n;
                let far = self.pieces[p].len > 4.0 * tol;
                let mut best = (tol, NONE);
                grid.near(at[i], |k| {
                    let d = self.nodes[k].dist(at[i]);
                    if k != own[e] && (k != own[1 - e] || far) && d <= best.0 {
                        best = (d, k);
                    }
                });
                if best.1 != NONE {
                    self.pieces[p].n[e] = best.1;
                    done[i] = true;
                }
            }
        }
        self.split_at_touches();
        // Doubled edges: one that both neighbours need is shared, the rest are waste.
        let deg = self.degrees();
        let grid = Grid::new(self.nodes.iter().copied().enumerate().filter(|(i, _)| deg[*i] > 0), 4.0 * tol);
        let joint = |p: Vec2| {
            let mut best = NONE;
            grid.near(p, |k| {
                if deg[k] >= 3 && self.nodes[k].dist(p) <= 4.0 * tol {
                    best = k;
                }
            });
            best
        };
        let mut shared = Vec::new();
        for o in off {
            let (a, b) = (joint(o.piece.curve.start()), joint(o.piece.curve.end()));
            if a != NONE && b != NONE && a != b {
                shared.push(Piece { n: [a, b], shared: true, ..o.piece });
            } else {
                self.extras.push(Extra { len: o.piece.len, curve: o.piece.curve, layer: o.piece.layer, same: o.same });
            }
        }
        self.pieces.extend(shared);
    }

    /// Where a free end touches the middle of another piece, that piece gets a node there.
    fn split_at_touches(&mut self) {
        let ends = self.free_ends();
        if ends.is_empty() {
            return;
        }
        let tol = self.tol;
        let n = self.pieces.len();
        let mut boxes: Vec<Bbox2> = (0..n).map(|i| if self.live(i) { self.pieces[i].curve.bbox() } else { Bbox2::EMPTY }).collect();
        for &e in &ends {
            boxes.push(Bbox2::from_points([self.end(e)]));
        }
        let mut cuts: BTreeMap<usize, Vec<(f64, usize)>> = BTreeMap::new();
        let mut used = HashSet::new();
        pairs(&boxes, tol, |i, j| {
            let (p, e) = match (i < n, j < n) {
                (true, false) => (i, j - n),
                (false, true) => (j, i - n),
                _ => return,
            };
            let (q, side) = ends[e];
            if p == q || used.contains(&e) {
                return;
            }
            let c = &self.pieces[p].curve;
            let at = self.end((q, side));
            let (t, x) = c.closest(at);
            if x.dist(at) <= tol && x.dist(c.start()) > tol && x.dist(c.end()) > tol {
                used.insert(e);
                cuts.entry(p).or_default().push((t / c.t_max(), self.pieces[q].n[side]));
            }
        });
        let mut same: HashMap<usize, usize> = HashMap::new();
        for (p, mut ts) in cuts {
            ts.sort_by(|a, b| a.0.total_cmp(&b.0));
            let whole = self.pieces[p].clone();
            // Several ends touching at one place share one node.
            let mut at: Vec<(f64, usize)> = Vec::new();
            for (t, n) in ts {
                match at.last() {
                    Some(l) if (t - l.0) * whole.len <= tol => {
                        same.insert(n, l.1);
                    }
                    _ => at.push((t, n)),
                }
            }
            let mut ts = at;
            let (mut t0, mut n0) = (0.0, whole.n[0]);
            let mut first = true;
            ts.push((1.0, whole.n[1]));
            for (t1, n1) in ts {
                let part = Piece { n: [n0, n1], ..whole.part(t0, t1) };
                if std::mem::take(&mut first) {
                    self.pieces[p] = part;
                } else {
                    self.pieces.push(part);
                }
                (t0, n0) = (t1, n1);
            }
        }
        for n in self.pieces.iter_mut().flat_map(|p| p.n.iter_mut()) {
            if let Some(&m) = same.get(n) {
                *n = m;
            }
        }
    }

    /// Ends of pieces that touch nothing: (piece, 0 start or 1 end).
    pub fn free_ends(&self) -> Vec<(usize, usize)> {
        let deg = self.degrees();
        let mut out = Vec::new();
        for i in 0..self.pieces.len() {
            if self.live(i) && !self.specks.contains(&i) {
                for e in 0..2 {
                    if deg[self.pieces[i].n[e]] == 1 {
                        out.push((i, e));
                    }
                }
            }
        }
        out
    }

    /// Loose bits too short to be meant: whole paths under `tiny`, and stubs on another path.
    pub(super) fn find_specks(&mut self, tiny: f64) {
        let mut specks: Vec<usize> = Vec::new();
        let comp = self.components();
        let mut len: HashMap<usize, f64> = HashMap::new();
        for (i, p) in self.pieces.iter().enumerate() {
            if self.live(i) {
                *len.entry(comp[p.n[0]]).or_default() += p.len;
            }
        }
        let deg = self.degrees();
        for (i, p) in self.pieces.iter().enumerate() {
            if p.n[0] == NONE {
                specks.push(i);
            } else if self.live(i) && p.len <= tiny {
                let (a, b) = (deg[p.n[0]], deg[p.n[1]]);
                if len[&comp[p.n[0]]] <= tiny || a == 1 && b >= 3 || b == 1 && a >= 3 {
                    specks.push(i);
                }
            }
        }
        for &i in &specks {
            self.pieces[i].n = [NONE, NONE];
        }
        self.specks = specks;
    }

    /// The connected group each node belongs to.
    fn components(&self) -> Vec<usize> {
        let mut up: Vec<usize> = (0..self.nodes.len()).collect();
        fn root(up: &mut [usize], mut i: usize) -> usize {
            while up[i] != i {
                up[i] = up[up[i]];
                i = up[i];
            }
            i
        }
        for (i, p) in self.pieces.iter().enumerate() {
            if self.live(i) {
                let (a, b) = (root(&mut up, p.n[0]), root(&mut up, p.n[1]));
                up[a.max(b)] = a.min(b);
            }
        }
        (0..up.len()).map(|i| root(&mut up, i)).collect()
    }

    fn adjacency(&self) -> Vec<Vec<(usize, usize)>> {
        let mut adj = vec![Vec::new(); self.nodes.len()];
        for (i, p) in self.pieces.iter().enumerate() {
            if self.live(i) {
                adj[p.n[0]].push((i, 0));
                adj[p.n[1]].push((i, 1));
            }
        }
        adj
    }

    /// Follow pieces from end to end; paths stop where a third piece joins.
    pub(super) fn trace(&mut self) {
        let adj = self.adjacency();
        let mut used = vec![false; self.pieces.len()];
        let mut paths = Vec::new();
        let walk = |start: (usize, usize), used: &mut Vec<bool>| -> Path {
            let from = self.pieces[start.0].n[start.1];
            let mut run = Vec::new();
            let (mut p, mut e) = start;
            loop {
                used[p] = true;
                run.push((p, e == 0));
                let to = self.pieces[p].n[1 - e];
                if to == from || adj[to].len() != 2 {
                    return Path { run, closed: to == from, loose: adj[from].len() == 1 || adj[to].len() == 1 };
                }
                let Some(&(q, f)) = adj[to].iter().find(|x| !used[x.0]) else {
                    return Path { run, closed: false, loose: false };
                };
                (p, e) = (q, f);
            }
        };
        for (n, a) in adj.iter().enumerate() {
            if a.len() != 2 {
                for &(p, e) in &adj[n] {
                    if !used[p] {
                        paths.push(walk((p, e), &mut used));
                    }
                }
            }
        }
        for i in 0..self.pieces.len() {
            if self.live(i) && !used[i] {
                paths.push(walk((i, 0), &mut used));
            }
        }
        self.paths = paths;
    }

    fn piece_dir(&self, (p, fwd): (usize, bool)) -> Curve2 {
        if fwd { self.pieces[p].curve.clone() } else { self.pieces[p].curve.reversed() }
    }

    fn make_loop(&self, run: Vec<(usize, bool)>) -> Loop {
        let o = self.bbox.center();
        let tol = self.tol;
        let mut poly = Polyline2::new(true);
        let mut area = 0.0;
        let len = run.iter().map(|r| self.pieces[r.0].len).sum();
        let mut bbox = Bbox2::EMPTY;
        let curves: Vec<Curve2> = run.iter().map(|&r| self.piece_dir(r)).collect();
        for c in &curves {
            bbox = bbox.union(&c.bbox());
            area += c.area() + 0.5 * (c.start() - o).cross(c.end() - o);
            match c {
                Curve2::Line(l) => poly.push(l.a, 0.0),
                Curve2::Arc(a) if a.sweep.abs() > 3.0 => {
                    poly.push(a.start(), (a.sweep / 8.0).tan());
                    poly.push(a.mid(), (a.sweep / 8.0).tan());
                }
                Curve2::Arc(a) => poly.push(a.start(), a.bulge()),
                c => {
                    let mut pts = c.flatten((bbox.diag() * 1e-4).max(tol * 0.1));
                    pts.pop();
                    pts.iter().for_each(|&p| poly.push(p, 0.0));
                }
            }
        }
        // Round?
        let mut circle = None;
        let mut facets = 0;
        let even = |pts: &[Vec2], slack: f64| -> Option<(Vec2, f64)> {
            let c = bbox.center();
            let r = pts.iter().map(|p| p.dist(c)).sum::<f64>() / pts.len() as f64;
            pts.iter().all(|p| (p.dist(c) - r).abs() <= slack.max(r * 2e-4)).then_some((c, r))
        };
        if let Curve2::Arc(a) = &curves[0] {
            if curves.iter().all(|c| matches!(c, Curve2::Arc(b) if b.c.dist(a.c) <= 2.0 * tol && (b.r - a.r).abs() <= 2.0 * tol)) {
                circle = Some((a.c, a.r));
            }
        } else if curves.iter().all(|c| matches!(c, Curve2::Line(_))) {
            let lens: Vec<f64> = curves.iter().map(|c| c.len()).collect();
            let longest = lens.iter().copied().fold(0.0, f64::max);
            if curves.len() >= 12 && longest < 0.6 * bbox.width().min(bbox.height()) && (bbox.width() - bbox.height()).abs() < 0.02 * bbox.width() {
                let pts: Vec<Vec2> = curves.iter().map(|c| c.start()).collect();
                circle = even(&pts, 2.0 * tol);
                if circle.is_some() {
                    facets = curves.len();
                }
            }
        } else if (bbox.width() - bbox.height()).abs() <= 4.0 * tol {
            let pts: Vec<Vec2> = curves.iter().flat_map(|c| (0..16).map(move |k| c.at(c.t_max() * k as f64 / 16.0))).collect();
            circle = even(&pts, tol);
        }
        Loop { run, poly, area: area.abs(), len, bbox, depth: 0, parent: None, circle, facets }
    }

    /// Outlines and holes, parts, pierces and area.
    pub(super) fn nest(&mut self) {
        let deg = self.degrees();
        let comp = self.components();
        let mut branched: HashSet<usize> = HashSet::new();
        let mut odd: HashMap<usize, usize> = HashMap::new();
        for (n, &d) in deg.iter().enumerate() {
            if d > 2 {
                branched.insert(comp[n]);
            }
            if d % 2 == 1 {
                *odd.entry(comp[n]).or_default() += 1;
            }
        }
        let doubled: HashSet<usize> = self.pieces.iter().filter(|p| p.shared).map(|p| comp[p.n[0]]).collect();
        let mut runs: Vec<Vec<(usize, bool)>> = Vec::new();
        self.pierces = 0;
        for p in &self.paths {
            if !branched.contains(&comp[self.pieces[p.run[0].0].n[0]]) {
                self.pierces += 1;
                if p.closed {
                    runs.push(p.run.clone());
                }
            }
        }
        let mut groups: Vec<usize> = branched.into_iter().collect();
        groups.sort();
        if !groups.is_empty() {
            let faces = self.faces();
            for g in groups {
                let o = odd.get(&g).copied().unwrap_or(0);
                let mine: Vec<&(f64, Vec<(usize, bool)>)> = faces.iter().filter(|f| comp[self.pieces[f.1[0].0].n[0]] == g).collect();
                let cells: Vec<_> = mine.iter().filter(|f| f.0 > 0.0).collect();
                if doubled.contains(&g) || o == 0 {
                    // Shapes side by side: each is its own loop.
                    self.pierces += cells.len().max(1);
                    runs.extend(cells.iter().map(|f| f.1.clone()));
                } else {
                    // Lines that meet in a T: the outside is the outline.
                    self.pierces += (o / 2).max(1);
                    if let Some(f) = mine.iter().min_by(|a, b| a.0.total_cmp(&b.0)).filter(|f| f.0 < 0.0) {
                        runs.push(f.1.iter().rev().map(|&(p, d)| (p, !d)).collect());
                    }
                }
            }
        }
        let mut loops: Vec<Loop> = runs.into_iter().map(|r| self.make_loop(r)).collect();
        let boxes: Vec<Bbox2> = loops.iter().map(|l| l.bbox).collect();
        let mut inside: Vec<Vec<usize>> = vec![Vec::new(); loops.len()];
        pairs(&boxes, 0.0, |i, j| {
            let (out, inn) = if loops[i].area >= loops[j].area { (i, j) } else { (j, i) };
            if boxes[out].expand(self.tol).contains_box(&boxes[inn]) {
                let p = &loops[inn].poly;
                if (0..p.n_segs().min(3)).map(|k| p.at(k as f64 + 0.5)).filter(|q| loops[out].poly.contains(*q)).count() * 2 > p.n_segs().min(3) {
                    inside[inn].push(out);
                }
            }
        });
        self.frame = self.stock_edge(&loops, &inside);
        self.area = 0.0;
        (self.parts, self.holes) = (0, 0);
        for i in 0..loops.len() {
            if self.frame == Some(loops[i].bbox) && inside[i].is_empty() {
                continue;
            }
            // Parts drawn on their sheet are counted as if the sheet's edge weren't there.
            let depth = inside[i].len() - usize::from(self.frame.is_some());
            let parent = inside[i].iter().copied().min_by(|&a, &b| loops[a].area.total_cmp(&loops[b].area));
            loops[i].depth = depth;
            loops[i].parent = parent;
            if depth % 2 == 0 {
                self.parts += 1;
                self.area += loops[i].area;
            } else {
                self.holes += 1;
                self.area -= loops[i].area;
            }
        }
        self.loops = loops;
    }

    /// The edge of a sheet the parts are laid out on: one rectangle round everything, with shapes
    /// in it that have round holes of their own.
    fn stock_edge(&self, loops: &[Loop], inside: &[Vec<usize>]) -> Option<Bbox2> {
        let mut outer = (0..loops.len()).filter(|&i| inside[i].is_empty());
        let (Some(o), None) = (outer.next(), outer.next()) else { return None };
        let (l, b) = (&loops[o], loops[o].bbox);
        let on_edge = |p: Vec2| [p.x - b.min.x, b.max.x - p.x, p.y - b.min.y, b.max.y - p.y].iter().any(|d| d.abs() <= self.tol);
        if l.circle.is_some() || !l.run.iter().all(|r| self.pieces.get(r.0).is_some_and(|p| matches!(&p.curve, Curve2::Line(s) if on_edge(s.a) && on_edge(s.b) && on_edge(s.a.mid(s.b))))) {
            return None;
        }
        let mut drilled: HashMap<usize, usize> = HashMap::new();
        for i in (0..loops.len()).filter(|&i| inside[i].len() == 2 && loops[i].circle.is_some()) {
            if let Some(&p) = inside[i].iter().find(|&&p| p != o && loops[p].circle.is_none()) {
                *drilled.entry(p).or_default() += 1;
            }
        }
        drilled.values().any(|&n| n >= 2).then_some(b)
    }

    /// The pieces that make up the sheet's edge.
    pub(super) fn frame_pieces(&self) -> Vec<usize> {
        let Some(b) = self.frame else { return vec![] };
        let on = |p: Vec2, q: Vec2| {
            let t = self.tol;
            [(p.x - b.min.x, q.x - b.min.x), (p.x - b.max.x, q.x - b.max.x), (p.y - b.min.y, q.y - b.min.y), (p.y - b.max.y, q.y - b.max.y)].iter().any(|d| d.0.abs() <= t && d.1.abs() <= t)
        };
        (0..self.pieces.len()).filter(|&i| matches!(&self.pieces[i].curve, Curve2::Line(s) if on(s.a, s.b))).collect()
    }

    /// The regions a network of pieces divides the plane into: signed area (the outside is
    /// negative) and the pieces round each, dead ends left out.
    fn faces(&self) -> Vec<(f64, Vec<(usize, bool)>)> {
        let mut adj = self.adjacency();
        // Take dead ends off until none are left.
        let mut stack: Vec<usize> = (0..adj.len()).filter(|&n| adj[n].len() == 1).collect();
        while let Some(n) = stack.pop() {
            if adj[n].len() != 1 {
                continue;
            }
            let (p, e) = adj[n].pop().unwrap();
            let m = self.pieces[p].n[1 - e];
            adj[m].retain(|&x| x != (p, 1 - e));
            if adj[m].len() == 1 {
                stack.push(m);
            }
        }
        // Order the pieces around each node by the direction they leave in.
        let leave = |&(p, e): &(usize, usize)| {
            let c = &self.pieces[p].curve;
            let step = (0.02 * c.len()).min(20.0 * self.tol).max(1e-3 * c.len()) / c.len();
            let (a, b) = if e == 0 { (0.0, step) } else { (1.0, 1.0 - step) };
            let tm = c.t_max();
            (c.at(b * tm) - c.at(a * tm)).angle()
        };
        let mut slot: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
        for (n, a) in adj.iter_mut().enumerate() {
            a.sort_by(|x, y| leave(x).total_cmp(&leave(y)));
            for (k, &h) in a.iter().enumerate() {
                slot.insert(h, (n, k));
            }
        }
        let mut seen: HashSet<(usize, usize)> = HashSet::new();
        let mut starts: Vec<(usize, usize)> = slot.keys().copied().collect();
        starts.sort();
        let o = self.bbox.center();
        let mut out = Vec::new();
        for s in starts {
            if seen.contains(&s) {
                continue;
            }
            let mut run = Vec::new();
            let mut area = 0.0;
            let mut h = s;
            while seen.insert(h) {
                let c = self.piece_dir((h.0, h.1 == 0));
                area += c.area() + 0.5 * (c.start() - o).cross(c.end() - o);
                run.push((h.0, h.1 == 0));
                // Arriving at the far end, leave by the next piece clockwise.
                let (n, k) = slot[&(h.0, 1 - h.1)];
                let a = &adj[n];
                h = a[(k + a.len() - 1) % a.len()];
            }
            out.push((area, run));
        }
        out
    }

    /// Pair up free ends that nearly meet, closest first.
    pub(super) fn find_gaps(&mut self, widest: f64) {
        let ends = self.free_ends();
        if ends.len() < 2 {
            return;
        }
        // Length of the path each end belongs to: a gap is small beside what it interrupts.
        let mut path_of = vec![0usize; self.pieces.len()];
        let mut plen = Vec::new();
        for (k, p) in self.paths.iter().enumerate() {
            plen.push(p.run.iter().map(|r| self.pieces[r.0].len).sum::<f64>());
            p.run.iter().for_each(|r| path_of[r.0] = k);
        }
        let at: Vec<Vec2> = ends.iter().map(|&e| self.end(e)).collect();
        let grid = Grid::new(at.iter().copied().enumerate(), widest);
        let mut cand = Vec::new();
        for i in 0..ends.len() {
            grid.near(at[i], |j| {
                if j <= i {
                    return;
                }
                let d = at[i].dist(at[j]);
                let (a, b) = (path_of[ends[i].0], path_of[ends[j].0]);
                let room = if a == b { 0.1 * plen[a] } else { 0.25 * plen[a].min(plen[b]) };
                if d <= widest && d <= room {
                    cand.push((d, i, j));
                }
            });
        }
        cand.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut used = vec![false; ends.len()];
        for (d, i, j) in cand {
            if !used[i] && !used[j] {
                (used[i], used[j]) = (true, true);
                self.gaps.push(Gap { a: ends[i], b: ends[j], width: d });
            }
        }
    }

    /// Nodes where three or more pieces meet, other than the corners of shared edges.
    pub(super) fn branches(&self) -> Vec<Vec2> {
        let deg = self.degrees();
        let known: HashSet<usize> = self.pieces.iter().filter(|p| p.shared).flat_map(|p| p.n).collect();
        (0..deg.len()).filter(|n| deg[*n] >= 3 && !known.contains(n)).map(|n| self.nodes[n]).collect()
    }

    /// Places where one cut runs across another, and how many pairs of paths do.
    pub(super) fn crossings(&self) -> (Vec<Mark>, usize) {
        let comp = self.components();
        let tol = self.tol;
        let boxes: Vec<Bbox2> = (0..self.pieces.len()).map(|i| if self.live(i) { self.pieces[i].curve.bbox() } else { Bbox2::EMPTY }).collect();
        let mut out = Vec::new();
        let mut who = HashSet::new();
        let mut budget = 400_000usize;
        pairs(&boxes, 0.0, |i, j| {
            let (a, b) = (&self.pieces[i], &self.pieces[j]);
            let next = a.n.iter().any(|n| b.n.contains(n));
            if next && matches!((&a.curve, &b.curve), (Curve2::Line(_), Curve2::Line(_))) {
                return;
            }
            let curvy = |c: &Curve2| matches!(c, Curve2::Spline(_) | Curve2::Ellipse(_));
            let cost = if curvy(&a.curve) || curvy(&b.curve) { 40 } else { 1 };
            if budget < cost || out.len() >= 2000 {
                return;
            }
            budget -= cost;
            for h in intersect(&a.curve, &b.curve, tol * 1e-2) {
                // Meeting at a corner, or touching without passing through, is not a crossing.
                let near = |c: &Curve2| {
                    let r = if let Curve2::Arc(a) = c { a.r } else { 50.0 * tol };
                    if next { (3.0 * tol).max((2.0 * r * tol).sqrt()) } else { 3.0 * tol }
                };
                let reach = near(&a.curve).max(near(&b.curve)).min(0.45 * a.len.min(b.len).max(6.0 * tol));
                if [&a.curve, &b.curve].iter().any(|c| c.start().dist(h.p) <= reach && c.start().dist(c.end()) > tol || c.end().dist(h.p) <= reach && c.start().dist(c.end()) > tol) {
                    continue;
                }
                let (da, db) = (a.curve.deriv(h.ta).norm(), b.curve.deriv(h.tb).norm());
                if da.cross(db).abs() < 0.02 {
                    continue;
                }
                out.push(Mark { p: h.p, q: None, v: 0.0 });
                let (x, y) = (comp[a.n[0]], comp[b.n[0]]);
                who.insert((x.min(y), x.max(y)));
            }
        });
        (out, who.len())
    }
}

/// The turn from one direction to another, in (−π, π].
pub(super) fn turn(a: Vec2, b: Vec2) -> f64 {
    let t = b.angle() - a.angle();
    if t > TAU / 2.0 {
        t - TAU
    } else if t <= -TAU / 2.0 {
        t + TAU
    } else {
        t
    }
}
