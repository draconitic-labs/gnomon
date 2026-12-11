//! Triangulation of plane polygons with holes by ear clipping.
//!
//! Holes are first joined to the outer boundary by bridge edges (Eberly,
//! "Triangulation by Ear Clipping", 2002): the hole vertex M of largest x is
//! connected to a boundary vertex visible from it, found by casting a ray
//! towards +x and, if other vertices lie inside the triangle formed by M, the
//! hit point and the hit edge's endpoint, taking the one at the smallest angle
//! to the ray. The joined polygon is weakly simple (the bridge vertices appear
//! twice) and is clipped ear by ear. All orientation and containment tests use
//! the exact [`orient2d`] predicate, and every input vertex appears in the
//! output, so triangulations of neighbouring faces meet without T-junctions.

use crate::math::{Vec2, orient2d};

/// Triangulate a polygon given as loops: the first is the outer boundary, the
/// rest are holes; orientations are normalized internally. Returns index
/// triples into the loops' points numbered consecutively, counter-clockwise.
pub fn triangulate(loops: &[Vec<Vec2>]) -> Vec<[usize; 3]> {
    let mut out = Vec::new();
    if loops.is_empty() {
        return out;
    }
    let pts: Vec<Vec2> = loops.iter().flatten().copied().collect();
    let mut offset = 0;
    let mut rings: Vec<Vec<usize>> = Vec::new();
    for l in loops {
        let mut r: Vec<usize> = Vec::with_capacity(l.len());
        for i in 0..l.len() {
            let id = offset + i;
            if r.last().is_none_or(|&q| pts[q] != pts[id]) {
                r.push(id);
            }
        }
        while r.len() > 1 && pts[r[0]] == pts[*r.last().unwrap()] {
            r.pop();
        }
        offset += l.len();
        rings.push(r);
    }
    let mut outer = rings.remove(0);
    if outer.len() < 3 {
        return out;
    }
    if ring_area(&outer, &pts) < 0.0 {
        outer.reverse();
    }
    let mut holes: Vec<Vec<usize>> = rings.into_iter().filter(|h| h.len() >= 3).collect();
    for h in &mut holes {
        if ring_area(h, &pts) > 0.0 {
            h.reverse();
        }
    }
    let max_x = |h: &Vec<usize>| h.iter().map(|&i| pts[i].x).fold(f64::NEG_INFINITY, f64::max);
    holes.sort_by(|a, b| max_x(b).total_cmp(&max_x(a)));
    for h in &holes {
        bridge(&mut outer, h, &pts);
    }
    ear_clip(&outer, &pts, &mut out);
    out
}

/// Signed area of an index ring (positive counter-clockwise).
fn ring_area(r: &[usize], pts: &[Vec2]) -> f64 {
    let n = r.len();
    let o = pts[r[0]];
    let mut s = 0.0;
    for i in 1..n.saturating_sub(1) {
        s += (pts[r[i]] - o).cross(pts[r[i + 1]] - o);
    }
    0.5 * s
}

/// True when `p` lies inside or on the triangle `a, b, c` (counter-clockwise).
fn in_triangle(a: Vec2, b: Vec2, c: Vec2, p: Vec2) -> bool {
    orient2d(a, b, p) >= 0.0 && orient2d(b, c, p) >= 0.0 && orient2d(c, a, p) >= 0.0
}

/// True when the point `m` lies inside the interior angle of the polygon at position `k`.
fn locally_inside(poly: &[usize], pts: &[Vec2], k: usize, m: Vec2) -> bool {
    let n = poly.len();
    let a = pts[poly[(k + n - 1) % n]];
    let p = pts[poly[k]];
    let b = pts[poly[(k + 1) % n]];
    if orient2d(a, p, b) >= 0.0 { orient2d(a, p, m) >= 0.0 && orient2d(p, b, m) >= 0.0 } else { orient2d(a, p, m) >= 0.0 || orient2d(p, b, m) >= 0.0 }
}

/// Join a clockwise hole into the counter-clockwise polygon by a bridge edge.
fn bridge(poly: &mut Vec<usize>, hole: &[usize], pts: &[Vec2]) {
    let mi = (0..hole.len()).max_by(|&i, &j| pts[hole[i]].x.total_cmp(&pts[hole[j]].x).then(pts[hole[j]].y.total_cmp(&pts[hole[i]].y))).unwrap();
    let m = pts[hole[mi]];
    let n = poly.len();
    // Nearest boundary edge crossing the ray from M towards +x. Leaving the
    // interior to the right means crossing an upward edge.
    let mut best: Option<(f64, usize)> = None;
    for i in 0..n {
        let a = pts[poly[i]];
        let b = pts[poly[(i + 1) % n]];
        if !(a.y <= m.y && m.y <= b.y && a.y < b.y) {
            continue;
        }
        let x = if a.y == m.y {
            a.x
        } else if b.y == m.y {
            b.x
        } else {
            a.x + (m.y - a.y) * (b.x - a.x) / (b.y - a.y)
        };
        if x >= m.x && best.is_none_or(|(bx, _)| x < bx) {
            best = Some((x, i));
        }
    }
    let Some((ix, ei)) = best else {
        // No visible edge (degenerate input): bridge to the nearest vertex.
        let k = (0..n).min_by(|&i, &j| pts[poly[i]].dist2(m).total_cmp(&pts[poly[j]].dist2(m))).unwrap();
        splice(poly, k, hole, mi);
        return;
    };
    let i_pt = Vec2 { x: ix, y: m.y };
    let ea = pts[poly[ei]];
    let eb = pts[poly[(ei + 1) % n]];
    let mut k = if ea == i_pt {
        ei
    } else if eb == i_pt {
        (ei + 1) % n
    } else if ea.x > eb.x {
        ei
    } else {
        (ei + 1) % n
    };
    let p = pts[poly[k]];
    if p != i_pt {
        // Vertices inside triangle (M, I, P) may hide P; take the one at the smallest angle to the ray.
        let (t0, t1, t2) = if orient2d(m, i_pt, p) > 0.0 { (m, i_pt, p) } else { (m, p, i_pt) };
        let mut best_tan = f64::INFINITY;
        let mut best_d = f64::INFINITY;
        for j in 0..n {
            let r = pts[poly[j]];
            if r == p || r.x <= m.x || !in_triangle(t0, t1, t2, r) {
                continue;
            }
            let tan = (r.y - m.y).abs() / (r.x - m.x);
            let d = r.dist2(m);
            if (tan < best_tan || (tan == best_tan && d < best_d)) && locally_inside(poly, pts, j, m) {
                best_tan = tan;
                best_d = d;
                k = j;
            }
        }
    }
    // The chosen point may occur several times (earlier bridges); use the copy whose angle contains M.
    let target = pts[poly[k]];
    if !locally_inside(poly, pts, k, m) {
        if let Some(j) = (0..n).find(|&j| pts[poly[j]] == target && locally_inside(poly, pts, j, m)) {
            k = j;
        }
    }
    splice(poly, k, hole, mi);
}

fn splice(poly: &mut Vec<usize>, k: usize, hole: &[usize], mi: usize) {
    let h = hole.len();
    let mut ins: Vec<usize> = (0..=h).map(|i| hole[(mi + i) % h]).collect();
    ins.push(poly[k]);
    poly.splice(k + 1..k + 1, ins);
}

/// Clip ears from a weakly simple counter-clockwise polygon.
fn ear_clip(poly: &[usize], pts: &[Vec2], out: &mut Vec<[usize; 3]>) {
    let n = poly.len();
    if n < 3 {
        return;
    }
    let p = |i: usize| pts[poly[i]];
    let mut prev: Vec<usize> = (0..n).map(|i| (i + n - 1) % n).collect();
    let mut next: Vec<usize> = (0..n).map(|i| (i + 1) % n).collect();
    let mut convex: Vec<bool> = (0..n).map(|i| orient2d(p(prev[i]), p(i), p(next[i])) > 0.0).collect();
    let mut alive = n;
    let mut cur = 0;
    let mut stall = 0;
    while alive > 3 {
        let a = prev[cur];
        let c = next[cur];
        if convex[cur] && is_ear(a, cur, c, &next, &convex, &p) {
            out.push([poly[a], poly[cur], poly[c]]);
            next[a] = c;
            prev[c] = a;
            alive -= 1;
            convex[a] = orient2d(p(prev[a]), p(a), p(c)) > 0.0;
            convex[c] = orient2d(p(a), p(c), p(next[c])) > 0.0;
            cur = c;
            stall = 0;
            continue;
        }
        cur = next[cur];
        stall += 1;
        if stall <= alive {
            continue;
        }
        // No ear in a full turn: the polygon is degenerate somewhere. Drop a
        // zero-area spike if there is one, otherwise clip the best convex corner.
        stall = 0;
        let mut v = cur;
        let mut chosen = None;
        for _ in 0..alive {
            let (pa, pv, pc) = (p(prev[v]), p(v), p(next[v]));
            if orient2d(pa, pv, pc) == 0.0 && (pv - pa).dot(pc - pv) <= 0.0 {
                chosen = Some((v, false));
                break;
            }
            v = next[v];
        }
        if chosen.is_none() {
            let mut best = f64::NEG_INFINITY;
            let mut v = cur;
            for _ in 0..alive {
                if convex[v] {
                    let q = triangle_quality(p(prev[v]), p(v), p(next[v]));
                    if q > best {
                        best = q;
                        chosen = Some((v, true));
                    }
                }
                v = next[v];
            }
        }
        let Some((v, emit)) = chosen else { return };
        let (a, c) = (prev[v], next[v]);
        if emit {
            out.push([poly[a], poly[v], poly[c]]);
        }
        next[a] = c;
        prev[c] = a;
        alive -= 1;
        convex[a] = orient2d(p(prev[a]), p(a), p(c)) > 0.0;
        convex[c] = orient2d(p(a), p(c), p(next[c])) > 0.0;
        cur = c;
    }
    let a = prev[cur];
    let c = next[cur];
    if orient2d(p(a), p(cur), p(c)) > 0.0 {
        out.push([poly[a], poly[cur], poly[c]]);
    }
}

/// Twice the area over the squared longest side: larger is better shaped.
fn triangle_quality(a: Vec2, b: Vec2, c: Vec2) -> f64 {
    let l = a.dist2(b).max(b.dist2(c)).max(c.dist2(a));
    if l > 0.0 { (b - a).cross(c - a) / l } else { 0.0 }
}

fn is_ear(a: usize, b: usize, c: usize, next: &[usize], convex: &[bool], p: &impl Fn(usize) -> Vec2) -> bool {
    let (pa, pb, pc) = (p(a), p(b), p(c));
    let mut j = next[c];
    while j != a {
        if !convex[j] {
            let r = p(j);
            if r != pa && r != pb && r != pc && in_triangle(pa, pb, pc, r) {
                return false;
            }
        }
        j = next[j];
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Rng, polygon_area, v2};

    fn area_of(tris: &[[usize; 3]], pts: &[Vec2]) -> f64 {
        tris.iter().map(|t| 0.5 * (pts[t[1]] - pts[t[0]]).cross(pts[t[2]] - pts[t[0]])).sum()
    }

    #[test]
    fn concave_polygon() {
        let l = vec![v2(0.0, 0.0), v2(4.0, 0.0), v2(4.0, 4.0), v2(2.0, 1.0), v2(0.0, 4.0)];
        let t = triangulate(&[l.clone()]);
        assert_eq!(t.len(), 3);
        assert!((area_of(&t, &l) - polygon_area(&l)).abs() < 1e-12);
        assert!(t.iter().all(|t| orient2d(l[t[0]], l[t[1]], l[t[2]]) > 0.0));
    }

    #[test]
    fn collinear_vertices_are_kept() {
        let l = vec![v2(0.0, 0.0), v2(1.0, 0.0), v2(2.0, 0.0), v2(2.0, 2.0), v2(1.0, 2.0), v2(0.0, 2.0)];
        let t = triangulate(&[l.clone()]);
        assert_eq!(t.len(), 4);
        let mut used = [false; 6];
        for tri in &t {
            for &i in tri {
                used[i] = true;
            }
            assert!(orient2d(l[tri[0]], l[tri[1]], l[tri[2]]) > 0.0);
        }
        assert!(used.iter().all(|&u| u));
    }

    #[test]
    fn several_holes() {
        let outer = vec![v2(0.0, 0.0), v2(10.0, 0.0), v2(10.0, 6.0), v2(0.0, 6.0)];
        let mut loops = vec![outer];
        for k in 0..4 {
            let x = 1.0 + 2.2 * k as f64;
            // Holes given counter-clockwise on purpose: orientation is normalized.
            loops.push(vec![v2(x, 1.0), v2(x + 1.0, 1.0), v2(x + 1.0, 5.0), v2(x, 5.0)]);
        }
        let pts: Vec<Vec2> = loops.iter().flatten().copied().collect();
        let t = triangulate(&loops);
        assert!((area_of(&t, &pts) - (60.0 - 16.0)).abs() < 1e-12);
        // n vertices and h holes give n + 2h − 2 triangles.
        assert_eq!(t.len(), 20 + 2 * 4 - 2);
        assert!(t.iter().all(|t| orient2d(pts[t[0]], pts[t[1]], pts[t[2]]) > 0.0));
    }

    #[test]
    fn random_star_polygons() {
        let mut rng = Rng::new(7);
        for _ in 0..200 {
            let n = 3 + rng.below(40);
            let mut l = Vec::new();
            for i in 0..n {
                let a = std::f64::consts::TAU * i as f64 / n as f64;
                let r = rng.range(0.3, 1.0);
                l.push(v2(r * a.cos(), r * a.sin()));
            }
            let hole: Vec<Vec2> = (0..5)
                .map(|i| {
                    let a = -std::f64::consts::TAU * i as f64 / 5.0;
                    v2(0.1 * a.cos(), 0.1 * a.sin())
                })
                .collect();
            let loops = vec![l.clone(), hole.clone()];
            let pts: Vec<Vec2> = loops.iter().flatten().copied().collect();
            let t = triangulate(&loops);
            assert_eq!(t.len(), n + 5);
            let want = polygon_area(&l) + polygon_area(&hole);
            assert!((area_of(&t, &pts) - want).abs() < 1e-12, "{} vs {want}", area_of(&t, &pts));
        }
    }
}
