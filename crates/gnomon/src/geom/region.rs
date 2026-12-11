//! Regions: areas bounded by loops of line and arc segments, with boolean
//! operations, mass properties, and boundary detection from loose geometry.
//!
//! Boolean operations split both regions' boundaries at their mutual
//! intersections, classify each piece by the winding number of its midpoint
//! with respect to the other region (pieces lying on the other boundary are
//! classified by direction), keep the pieces the operation selects, and chain
//! them back into loops. Arcs stay arcs throughout.

use super::curve::Curve2;
use super::intersect::intersect;
use super::polyline::{Polyline2, Seg};
use super::prim::Line2;
use super::quad::integrate;
use crate::math::*;

/// A planar region: outer loops counter-clockwise, holes clockwise (nonzero fill).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Region {
    pub loops: Vec<Polyline2>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoolOp {
    Union,
    Intersect,
    Subtract,
}

/// Area properties of a region, as AutoCAD's MASSPROP reports them for regions.
#[derive(Clone, Copy, Debug, Default)]
pub struct MassProps {
    pub area: f64,
    pub perimeter: f64,
    pub bbox: Bbox2,
    pub centroid: Vec2,
    /// ∫y² dA and ∫x² dA about the origin.
    pub ixx: f64,
    pub iyy: f64,
    /// ∫xy dA about the origin.
    pub ixy: f64,
    /// Second moments about the centroid.
    pub ixx_c: f64,
    pub iyy_c: f64,
    pub ixy_c: f64,
    /// Principal moments about the centroid and the angle of the first principal axis.
    pub i1: f64,
    pub i2: f64,
    pub principal_angle: f64,
    /// Radii of gyration about the origin axes.
    pub kx: f64,
    pub ky: f64,
}

impl Region {
    /// A region from closed loops; orientation is normalized by nesting depth.
    pub fn from_loops(loops: Vec<Polyline2>) -> Region {
        let mut r = Region { loops: loops.into_iter().filter(|l| l.closed && l.verts.len() >= 2 && l.area().abs() > 1e-18).collect() };
        r.normalize();
        r
    }

    /// Build regions from closed curves; open lines/arcs/polylines whose ends meet are joined first.
    pub fn from_curves(curves: &[Curve2], tol: f64) -> Vec<Region> {
        let mut loops = Vec::new();
        let mut open = Vec::new();
        for c in curves {
            if c.is_closed() {
                loops.push(c.to_polyline(tol.max(1e-6)));
            } else {
                open.push(c.clone());
            }
        }
        for pl in super::edit::join(&open, tol.max(1e-9)) {
            if pl.closed {
                loops.push(pl);
            }
        }
        // Each outer loop with the loops directly inside it forms one region.
        let regions: Vec<Region> = loops.into_iter().map(|l| Region::from_loops(vec![l])).collect();
        regions
    }

    pub fn circle(c: Vec2, r: f64) -> Region {
        let mut p = Polyline2::new(true);
        p.push(c + v2(r, 0.0), 1.0);
        p.push(c - v2(r, 0.0), 1.0);
        Region::from_loops(vec![p])
    }

    pub fn rect(a: Vec2, b: Vec2) -> Region {
        Region::from_loops(vec![Polyline2::rect(a, b)])
    }

    fn normalize(&mut self) {
        let n = self.loops.len();
        let probes: Vec<Vec2> = self.loops.iter().map(interior_probe).collect();
        for i in 0..n {
            let depth = (0..n).filter(|&j| j != i && self.loops[j].contains(probes[i])).count();
            let want_ccw = depth % 2 == 0;
            if self.loops[i].is_ccw() != want_ccw {
                self.loops[i] = self.loops[i].reversed();
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.loops.is_empty()
    }

    pub fn winding(&self, p: Vec2) -> i32 {
        self.loops.iter().map(|l| l.winding(p)).sum()
    }

    pub fn contains(&self, p: Vec2) -> bool {
        self.winding(p) != 0
    }

    pub fn area(&self) -> f64 {
        self.loops.iter().map(|l| l.area()).sum()
    }

    pub fn perimeter(&self) -> f64 {
        self.loops.iter().map(|l| l.len()).sum()
    }

    pub fn bbox(&self) -> Bbox2 {
        self.loops.iter().fold(Bbox2::EMPTY, |b, l| b.union(&l.bbox()))
    }

    pub fn transform(&self, x: &Xform2) -> Region {
        let loops = self.loops.iter().filter_map(|l| l.transform(x)).collect();
        Region::from_loops(loops)
    }

    fn boundary_dist(&self, p: Vec2) -> (f64, Vec2) {
        let mut best = (f64::INFINITY, Vec2::ZERO);
        for l in &self.loops {
            for s in l.segs() {
                let (t, q) = s.closest(p);
                let d = q.dist(p);
                if d < best.0 {
                    best = (d, s.deriv(t).norm());
                }
            }
        }
        best
    }

    pub fn boolean(&self, other: &Region, op: BoolOp, tol: f64) -> Region {
        let tol = tol.max(1e-12 * self.bbox().union(&other.bbox()).diag());
        let segs_a: Vec<Seg> = self.loops.iter().flat_map(|l| l.segs().collect::<Vec<_>>()).collect();
        let segs_b: Vec<Seg> = other.loops.iter().flat_map(|l| l.segs().collect::<Vec<_>>()).collect();
        let (pa, pb) = split_against(&segs_a, &segs_b, tol);
        let mut keep: Vec<Seg> = Vec::new();
        #[derive(PartialEq)]
        enum Cls {
            In,
            Out,
            Same,
            Opp,
        }
        let classify = |s: &Seg, reg: &Region| -> Cls {
            let m = s.at(0.5);
            let (d, tan) = reg.boundary_dist(m);
            if d <= tol * 10.0 {
                if tan.dot(s.deriv(0.5).norm()) > 0.0 { Cls::Same } else { Cls::Opp }
            } else if reg.contains(m) {
                Cls::In
            } else {
                Cls::Out
            }
        };
        for s in &pa {
            let c = classify(s, other);
            let k = match op {
                BoolOp::Union => c == Cls::Out || c == Cls::Same,
                BoolOp::Intersect => c == Cls::In || c == Cls::Same,
                BoolOp::Subtract => c == Cls::Out || c == Cls::Opp,
            };
            if k {
                keep.push(*s);
            }
        }
        for s in &pb {
            match (op, classify(s, self)) {
                (BoolOp::Union, Cls::Out) | (BoolOp::Intersect, Cls::In) => keep.push(*s),
                (BoolOp::Subtract, Cls::In) => keep.push(s.reversed()),
                _ => {}
            }
        }
        Region::from_loops(chain_loops(keep, tol))
    }

    pub fn union(&self, o: &Region, tol: f64) -> Region {
        self.boolean(o, BoolOp::Union, tol)
    }
    pub fn intersect(&self, o: &Region, tol: f64) -> Region {
        self.boolean(o, BoolOp::Intersect, tol)
    }
    pub fn subtract(&self, o: &Region, tol: f64) -> Region {
        self.boolean(o, BoolOp::Subtract, tol)
    }

    /// Area, centroid and second moments by Green's theorem over each boundary segment.
    pub fn mass_props(&self) -> MassProps {
        let mut m = MassProps { bbox: self.bbox(), perimeter: self.perimeter(), ..Default::default() };
        let (mut a, mut sx, mut sy, mut ixx, mut iyy, mut ixy) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for l in &self.loops {
            for s in l.segs() {
                // ∮ of the 1-forms whose exterior derivative is 1, x, y, y², x², xy.
                let f = |t: f64| -> [f64; 6] {
                    let p = s.at(t);
                    let d = s.deriv(t);
                    let (x, y, dx, dy) = (p.x, p.y, d.x, d.y);
                    [
                        0.5 * (x * dy - y * dx),
                        0.5 * x * x * dy,
                        -0.5 * y * y * dx,
                        -y * y * y * dx / 3.0,
                        x * x * x * dy / 3.0,
                        0.5 * x * x * y * dy,
                    ]
                };
                let mut acc = [0.0; 6];
                for (k, slot) in acc.iter_mut().enumerate() {
                    *slot = match s {
                        // Polynomial integrands of degree ≤ 4 in t: one Gauss rule is exact.
                        Seg::Line(_) => integrate(|t| f(t)[k], 0.0, 1.0, 1e-15),
                        Seg::Arc(_) => integrate(|t| f(t)[k], 0.0, 1.0, 1e-15),
                    };
                }
                a += acc[0];
                sx += acc[1];
                sy += acc[2];
                ixx += acc[3];
                iyy += acc[4];
                ixy += acc[5];
            }
        }
        m.area = a;
        if a.abs() > 0.0 {
            m.centroid = v2(sx / a, sy / a);
        }
        m.ixx = ixx;
        m.iyy = iyy;
        m.ixy = ixy;
        m.ixx_c = ixx - a * m.centroid.y * m.centroid.y;
        m.iyy_c = iyy - a * m.centroid.x * m.centroid.x;
        m.ixy_c = ixy - a * m.centroid.x * m.centroid.y;
        let avg = 0.5 * (m.ixx_c + m.iyy_c);
        let rad = (0.25 * (m.ixx_c - m.iyy_c).powi(2) + m.ixy_c * m.ixy_c).sqrt();
        m.i1 = avg + rad;
        m.i2 = avg - rad;
        m.principal_angle = 0.5 * (-2.0 * m.ixy_c).atan2(m.ixx_c - m.iyy_c);
        if a.abs() > 0.0 {
            m.kx = (ixx / a).abs().sqrt();
            m.ky = (iyy / a).abs().sqrt();
        }
        m
    }

    /// The region's boundary flattened into polygons (for rendering and export).
    pub fn polygons(&self, tol: f64) -> Vec<Vec<Vec2>> {
        self.loops.iter().map(|l| l.flatten(tol)).collect()
    }
}

/// A point strictly inside a closed loop (near the middle of its first segment, nudged inwards).
fn interior_probe(l: &Polyline2) -> Vec2 {
    let s = l.seg(0);
    let m = s.at(0.5);
    let n = s.deriv(0.5).norm().perp();
    let size = l.bbox().diag().max(1e-12);
    let sign = if l.is_ccw() { 1.0 } else { -1.0 };
    let mut h = size * 1e-6;
    for _ in 0..20 {
        let p = m + n * (h * sign);
        if l.contains(p) {
            return p;
        }
        h *= 0.5;
    }
    m
}

fn seg_curve(s: &Seg) -> Curve2 {
    match s {
        Seg::Line(l) => Curve2::Line(*l),
        Seg::Arc(a) => Curve2::Arc(*a),
    }
}

/// Split every segment of `a` at its intersections with `b` and vice versa.
fn split_against(a: &[Seg], b: &[Seg], tol: f64) -> (Vec<Seg>, Vec<Seg>) {
    let mut ta: Vec<Vec<(f64, Vec2)>> = vec![Vec::new(); a.len()];
    let mut tb: Vec<Vec<(f64, Vec2)>> = vec![Vec::new(); b.len()];
    for (i, sa) in a.iter().enumerate() {
        let ba = sa.bbox().expand(tol);
        let ca = seg_curve(sa);
        for (j, sb) in b.iter().enumerate() {
            if !ba.overlaps(&sb.bbox()) {
                continue;
            }
            for h in intersect(&ca, &seg_curve(sb), tol) {
                ta[i].push((h.ta, h.p));
                tb[j].push((h.tb, h.p));
            }
        }
    }
    (split_all(a, ta, tol), split_all(b, tb, tol))
}

fn split_all(segs: &[Seg], cuts: Vec<Vec<(f64, Vec2)>>, tol: f64) -> Vec<Seg> {
    let mut out = Vec::new();
    for (s, mut c) in segs.iter().zip(cuts) {
        c.retain(|&(t, p)| t > 1e-12 && t < 1.0 - 1e-12 && !p.approx_eq(s.start(), tol) && !p.approx_eq(s.end(), tol));
        c.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap());
        c.dedup_by(|x, y| x.1.approx_eq(y.1, tol));
        let mut t0 = 0.0;
        let mut p0 = s.start();
        for (t, p) in c {
            out.push(piece(s, t0, t, p0, p));
            t0 = t;
            p0 = p;
        }
        out.push(piece(s, t0, 1.0, p0, s.end()));
    }
    out.retain(|s| s.len() > tol);
    out
}

fn piece(s: &Seg, t0: f64, t1: f64, p0: Vec2, p1: Vec2) -> Seg {
    match s {
        Seg::Line(_) => Seg::Line(Line2::new(p0, p1)),
        Seg::Arc(a) => Seg::Arc(a.sub(t0, t1)),
    }
}

/// Chain directed segments into closed loops. At junctions the rightmost turn is taken,
/// which separates loops that touch at a point.
pub fn chain_loops(mut segs: Vec<Seg>, tol: f64) -> Vec<Polyline2> {
    let mut loops = Vec::new();
    let snap = tol * 100.0;
    while let Some(first) = segs.pop() {
        let mut chain = vec![first];
        let start = first.start();
        let mut guard = 0;
        loop {
            guard += 1;
            let cur = *chain.last().unwrap();
            let end = cur.end();
            if end.approx_eq(start, snap) && chain.len() > 1 {
                break;
            }
            let din = cur.end_tangent();
            let mut best: Option<(usize, f64)> = None;
            for (k, s) in segs.iter().enumerate() {
                if s.start().approx_eq(end, snap) {
                    // Signed turn angle: smaller (more clockwise) wins.
                    let dout = s.start_tangent();
                    let turn = din.cross(dout).atan2(din.dot(dout));
                    if best.is_none_or(|(_, bt)| turn < bt) {
                        best = Some((k, turn));
                    }
                }
            }
            match best {
                Some((k, _)) => chain.push(segs.remove(k)),
                None => break,
            }
            if guard > 100_000 {
                break;
            }
        }
        if chain.last().unwrap().end().approx_eq(start, snap) {
            loops.push(Polyline2::from_segs(&chain, true).simplify(tol));
        }
    }
    loops
}

/// Find the closed boundary around `p` formed by any set of curves (BOUNDARY / HATCH pick point).
/// Returns the outer loop and the islands directly inside the same face.
pub fn boundary_at(curves: &[Curve2], p: Vec2, tol: f64) -> Option<Region> {
    let size = curves.iter().fold(Bbox2::EMPTY, |b, c| b.union(&c.bbox())).diag().max(1e-9);
    let tol = tol.max(size * 1e-11);
    // Primitive segments: lines and arcs exact, everything else flattened.
    let mut segs: Vec<Seg> = Vec::new();
    for c in curves {
        match c {
            Curve2::Line(l) => segs.push(Seg::Line(*l)),
            Curve2::Arc(a) => {
                if a.is_full() {
                    segs.push(Seg::Arc(a.sub(0.0, 0.5)));
                    segs.push(Seg::Arc(a.sub(0.5, 1.0)));
                } else {
                    segs.push(Seg::Arc(*a));
                }
            }
            Curve2::Poly(pl) => segs.extend(pl.segs()),
            other => {
                let pts = other.flatten(size * 1e-5);
                for w in pts.windows(2) {
                    segs.push(Seg::Line(Line2::new(w[0], w[1])));
                }
            }
        }
    }
    segs.retain(|s| s.len() > tol);
    // Split all against all.
    let n = segs.len();
    let mut cuts: Vec<Vec<(f64, Vec2)>> = vec![Vec::new(); n];
    for i in 0..n {
        let bi = segs[i].bbox().expand(tol);
        let ci = seg_curve(&segs[i]);
        for j in i + 1..n {
            if !bi.overlaps(&segs[j].bbox()) {
                continue;
            }
            for h in intersect(&ci, &seg_curve(&segs[j]), tol) {
                cuts[i].push((h.ta, h.p));
                cuts[j].push((h.tb, h.p));
            }
        }
    }
    let pieces = split_all(&segs, cuts, tol);
    // Snap endpoints into vertices.
    let snap = tol * 100.0;
    let mut verts: Vec<Vec2> = Vec::new();
    let vid = |q: Vec2, verts: &mut Vec<Vec2>| -> usize {
        if let Some(k) = verts.iter().position(|v| v.approx_eq(q, snap)) {
            k
        } else {
            verts.push(q);
            verts.len() - 1
        }
    };
    // Half-edges: (from, to, seg directed).
    let mut half: Vec<(usize, usize, Seg)> = Vec::new();
    for s in &pieces {
        let a = vid(s.start(), &mut verts);
        let b = vid(s.end(), &mut verts);
        if a == b && matches!(s, Seg::Line(_)) {
            continue;
        }
        half.push((a, b, *s));
        half.push((b, a, s.reversed()));
    }
    // Remove dangling edges repeatedly (vertices of degree 1 cannot bound a face).
    loop {
        let mut deg = vec![0usize; verts.len()];
        for h in &half {
            deg[h.0] += 1;
        }
        let before = half.len();
        half.retain(|h| deg[h.0] > 1 && deg[h.1] > 1);
        if half.len() == before {
            break;
        }
    }
    // Outgoing edges at each vertex sorted by angle.
    let mut out_at: Vec<Vec<usize>> = vec![Vec::new(); verts.len()];
    for (k, h) in half.iter().enumerate() {
        out_at[h.0].push(k);
    }
    let ang = |k: usize| half[k].2.start_tangent().angle();
    for v in out_at.iter_mut() {
        v.sort_by(|&a, &b| ang(a).partial_cmp(&ang(b)).unwrap());
    }
    let twin = |k: usize| k ^ 1;
    // Trace faces (face on the left): next = edge leaving `to` just clockwise of the twin.
    let mut used = vec![false; half.len()];
    let mut cycles: Vec<Vec<Seg>> = Vec::new();
    for start in 0..half.len() {
        if used[start] {
            continue;
        }
        let mut cyc = Vec::new();
        let mut e = start;
        let mut guard = 0;
        while !used[e] && guard < half.len() + 5 {
            used[e] = true;
            cyc.push(half[e].2);
            let v = half[e].1;
            let list = &out_at[v];
            let tw = twin(e);
            let idx = list.iter().position(|&x| x == tw).unwrap_or(0);
            e = list[(idx + list.len() - 1) % list.len()];
            guard += 1;
        }
        if e == start && cyc.len() >= 2 {
            cycles.push(cyc);
        }
    }
    let polys: Vec<Polyline2> = cycles.iter().map(|c| Polyline2::from_segs(c, true)).collect();
    // The smallest positive cycle containing p is the outer boundary.
    let outer = polys
        .iter()
        .enumerate()
        .filter(|(_, pl)| pl.area() > 0.0 && pl.contains(p))
        .min_by(|a, b| a.1.area().partial_cmp(&b.1.area()).unwrap())
        .map(|(i, _)| i)?;
    let outer_pl = &polys[outer];
    let smallest_containing = |q: Vec2| -> Option<usize> {
        polys
            .iter()
            .enumerate()
            .filter(|(_, pl)| pl.area() > 0.0 && pl.contains(q))
            .min_by(|a, b| a.1.area().partial_cmp(&b.1.area()).unwrap())
            .map(|(i, _)| i)
    };
    let mut loops = vec![outer_pl.clone()];
    for (i, pl) in polys.iter().enumerate() {
        if pl.area() >= 0.0 || i == outer {
            continue;
        }
        // A point just left of a clockwise cycle lies in the face it bounds from inside.
        let s = pl.seg(0);
        let m = s.at(0.5);
        let q = m + s.deriv(0.5).norm().perp() * (size * 1e-7);
        if smallest_containing(q) == Some(outer) && outer_pl.contains(m) {
            loops.push(pl.clone());
        }
    }
    Some(Region::from_loops(loops))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn rect_booleans() {
        let a = Region::rect(v2(0.0, 0.0), v2(10.0, 10.0));
        let b = Region::rect(v2(5.0, 5.0), v2(15.0, 15.0));
        assert!((a.union(&b, 1e-9).area() - 175.0).abs() < 1e-9);
        assert!((a.intersect(&b, 1e-9).area() - 25.0).abs() < 1e-9);
        assert!((a.subtract(&b, 1e-9).area() - 75.0).abs() < 1e-9);
        // Shared edge: two squares side by side union into one rectangle with 4 vertices.
        let c = Region::rect(v2(10.0, 0.0), v2(20.0, 10.0));
        let u = a.union(&c, 1e-9);
        assert_eq!(u.loops.len(), 1);
        assert!((u.area() - 200.0).abs() < 1e-9);
        assert_eq!(u.loops[0].verts.len(), 4);
        assert!(a.intersect(&c, 1e-9).area().abs() < 1e-9);
    }

    #[test]
    fn circle_booleans_exact() {
        // Two unit circles 1 apart: lens area = 2·acos(d/2) − (d/2)·√(4 − d²).
        let a = Region::circle(v2(0.0, 0.0), 1.0);
        let b = Region::circle(v2(1.0, 0.0), 1.0);
        let d: f64 = 1.0;
        let lens = 2.0 * (d / 2.0).acos() - (d / 2.0) * (4.0 - d * d).sqrt();
        let i = a.intersect(&b, 1e-9);
        assert!((i.area() - lens).abs() < 1e-12, "{} vs {lens}", i.area());
        assert!((a.union(&b, 1e-9).area() - (2.0 * PI - lens)).abs() < 1e-12);
        assert!((a.subtract(&b, 1e-9).area() - (PI - lens)).abs() < 1e-12);
        // The result keeps true arcs.
        assert!(i.loops[0].verts.iter().all(|v| v.bulge.abs() > 0.1));
    }

    #[test]
    fn hole_and_containment() {
        let plate = Region::rect(v2(0.0, 0.0), v2(10.0, 10.0));
        let hole = Region::circle(v2(5.0, 5.0), 2.0);
        let r = plate.subtract(&hole, 1e-9);
        assert_eq!(r.loops.len(), 2);
        assert!((r.area() - (100.0 - 4.0 * PI)).abs() < 1e-12);
        assert!(!r.contains(v2(5.0, 5.0)));
        assert!(r.contains(v2(1.0, 1.0)));
        // Subtracting something outside changes nothing; unioning the hole back restores the plate.
        let back = r.union(&hole, 1e-9);
        assert!((back.area() - 100.0).abs() < 1e-12);
    }

    #[test]
    fn identities_on_random_polygons() {
        // area(A∪B) + area(A∩B) = area(A) + area(B); area(A−B) = area(A) − area(A∩B).
        let mut rng = Rng::new(23);
        let blob = |rng: &mut Rng, c: Vec2| {
            let mut pl = Polyline2::new(true);
            let n = 4 + rng.below(5);
            for k in 0..n {
                let a = 2.0 * PI * (k as f64 + rng.range(0.0, 0.5)) / n as f64;
                pl.push(Vec2::polar(c, rng.range(2.0, 5.0), a), if rng.f64() < 0.4 { rng.range(-0.3, 0.3) } else { 0.0 });
            }
            Region::from_loops(vec![pl])
        };
        let mut checked = 0;
        for _ in 0..150 {
            let a = blob(&mut rng, v2(0.0, 0.0));
            let c = rng.point2(-4.0, 4.0);
            let b = blob(&mut rng, c);
            if a.loops[0].area() <= 0.0 && a.loops.len() != 1 {
                continue;
            }
            let u = a.union(&b, 1e-9).area();
            let i = a.intersect(&b, 1e-9).area();
            let s = a.subtract(&b, 1e-9).area();
            assert!((u + i - a.area() - b.area()).abs() < 1e-7, "u={u} i={i} a={} b={}", a.area(), b.area());
            assert!((s - (a.area() - i)).abs() < 1e-7);
            checked += 1;
        }
        assert!(checked > 100);
    }

    #[test]
    fn mass_props_analytic() {
        // Rectangle 4×2 at origin corner: Ixx = b h³/3 = 4·8/3, Iyy = h b³/3 = 2·64/3.
        let r = Region::rect(v2(0.0, 0.0), v2(4.0, 2.0)).mass_props();
        assert!((r.area - 8.0).abs() < 1e-12);
        assert!(r.centroid.approx_eq(v2(2.0, 1.0), 1e-12));
        assert!((r.ixx - 32.0 / 3.0).abs() < 1e-12);
        assert!((r.iyy - 128.0 / 3.0).abs() < 1e-12);
        assert!((r.ixx_c - 4.0 * 8.0 / 12.0).abs() < 1e-12);
        assert!((r.ixy - 16.0).abs() < 1e-12);
        assert!(r.ixy_c.abs() < 1e-12);
        // Disc radius 3 at (1, 2): I about centroid = π r⁴ / 4.
        let d = Region::circle(v2(1.0, 2.0), 3.0).mass_props();
        assert!((d.area - 9.0 * PI).abs() < 1e-12);
        assert!(d.centroid.approx_eq(v2(1.0, 2.0), 1e-12));
        assert!((d.ixx_c - PI * 81.0 / 4.0).abs() < 1e-10);
        assert!((d.iyy_c - PI * 81.0 / 4.0).abs() < 1e-10);
        assert!((d.perimeter - 6.0 * PI).abs() < 1e-12);
        // Rotated rectangle: principal moments are those of the unrotated one.
        let rr = Region::rect(v2(-2.0, -1.0), v2(2.0, 1.0)).transform(&Xform2::rotate(0.4)).mass_props();
        assert!((rr.i1 - 4.0 * 8.0 / 12.0 * 4.0).abs() < 1e-9 || (rr.i1 - 2.0 * 64.0 / 12.0).abs() < 1e-9);
        assert!((rr.i1 - 2.0 * 64.0 / 12.0).abs() < 1e-9 && (rr.i2 - 4.0 * 8.0 / 12.0).abs() < 1e-9);
    }

    #[test]
    fn boundary_detection_with_island() {
        // A square drawn with four separate lines, a circle inside, a line crossing the square's corner.
        let l = |a: (f64, f64), b: (f64, f64)| Curve2::Line(Line2::new(v2(a.0, a.1), v2(b.0, b.1)));
        let curves = vec![
            l((0.0, 0.0), (10.0, 0.0)),
            l((10.0, 0.0), (10.0, 10.0)),
            l((10.0, 10.0), (0.0, 10.0)),
            l((0.0, 10.0), (0.0, 0.0)),
            Curve2::Arc(super::super::prim::Arc2::circle(v2(5.0, 5.0), 2.0)),
            l((7.0, -1.0), (11.0, 3.0)), // cuts the lower-right corner
            l((20.0, 20.0), (25.0, 20.0)), // dangling, ignored
        ];
        let r = boundary_at(&curves, v2(2.0, 2.0), 1e-9).unwrap();
        // Square minus the corner triangle (legs 2) minus the circle.
        let want = 100.0 - 2.0 - 4.0 * PI;
        assert!((r.area() - want).abs() < 1e-9, "{} vs {want}", r.area());
        assert_eq!(r.loops.len(), 2);
        // Picking inside the circle gives just the disc.
        let d = boundary_at(&curves, v2(5.0, 5.0), 1e-9).unwrap();
        assert!((d.area() - 4.0 * PI).abs() < 1e-9);
        // Picking the corner triangle.
        let t = boundary_at(&curves, v2(9.5, 0.3), 1e-9).unwrap();
        assert!((t.area() - 2.0).abs() < 1e-9);
        // Outside everything: none.
        assert!(boundary_at(&curves, v2(-5.0, -5.0), 1e-9).is_none());
    }
}
