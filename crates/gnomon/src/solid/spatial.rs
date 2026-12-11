//! Spatial helpers: box-pair overlap by sort and sweep, and a hash grid for nearby points.

use crate::math::{Bbox3, Vec3};
use std::collections::HashMap;

/// All pairs `(i, j)` with `a[i]` and `b[j]` overlapping (each grown by `tol`).
///
/// Both lists are swept together in order of `min.x`; each box is tested only
/// against the boxes of the other list still open along x.
pub fn overlapping_pairs(a: &[Bbox3], b: &[Bbox3], tol: f64) -> Vec<(usize, usize)> {
    let mut ia: Vec<usize> = (0..a.len()).filter(|&i| !a[i].is_empty()).collect();
    let mut ib: Vec<usize> = (0..b.len()).filter(|&i| !b[i].is_empty()).collect();
    ia.sort_by(|&x, &y| a[x].min.x.total_cmp(&a[y].min.x));
    ib.sort_by(|&x, &y| b[x].min.x.total_cmp(&b[y].min.x));
    let mut out = Vec::new();
    let mut open_a: Vec<usize> = Vec::new();
    let mut open_b: Vec<usize> = Vec::new();
    let (mut i, mut j) = (0, 0);
    let yz = |p: &Bbox3, q: &Bbox3| p.min.y <= q.max.y + tol && q.min.y <= p.max.y + tol && p.min.z <= q.max.z + tol && q.min.z <= p.max.z + tol;
    while i < ia.len() || j < ib.len() {
        let take_a = j >= ib.len() || (i < ia.len() && a[ia[i]].min.x <= b[ib[j]].min.x);
        if take_a {
            let k = ia[i];
            let x = a[k].min.x - tol;
            open_b.retain(|&m| b[m].max.x >= x);
            for &m in &open_b {
                if yz(&a[k], &b[m]) {
                    out.push((k, m));
                }
            }
            open_a.push(k);
            i += 1;
        } else {
            let k = ib[j];
            let x = b[k].min.x - tol;
            open_a.retain(|&m| a[m].max.x >= x);
            for &m in &open_a {
                if yz(&a[m], &b[k]) {
                    out.push((m, k));
                }
            }
            open_b.push(k);
            j += 1;
        }
    }
    out
}

/// A uniform hash grid of points for radius queries.
pub struct PointGrid {
    cell: f64,
    map: HashMap<(i64, i64, i64), Vec<usize>>,
}

impl PointGrid {
    pub fn new(cell: f64) -> PointGrid {
        PointGrid { cell: cell.max(1e-300), map: HashMap::new() }
    }
    fn key(&self, p: Vec3) -> (i64, i64, i64) {
        ((p.x / self.cell).floor() as i64, (p.y / self.cell).floor() as i64, (p.z / self.cell).floor() as i64)
    }
    pub fn insert(&mut self, p: Vec3, id: usize) {
        let k = self.key(p);
        self.map.entry(k).or_default().push(id);
    }
    /// Ids stored in the cells around `p` (a superset of the points within one cell size).
    pub fn near(&self, p: Vec3) -> Vec<usize> {
        let (x, y, z) = self.key(p);
        let mut out = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(v) = self.map.get(&(x + dx, y + dy, z + dz)) {
                        out.extend_from_slice(v);
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Rng, v3};

    #[test]
    fn sweep_matches_brute_force() {
        let mut rng = Rng::new(3);
        let mk = |rng: &mut Rng| {
            let p = v3(rng.range(0.0, 10.0), rng.range(0.0, 10.0), rng.range(0.0, 10.0));
            let s = v3(rng.range(0.0, 2.0), rng.range(0.0, 2.0), rng.range(0.0, 2.0));
            Bbox3 { min: p, max: p + s }
        };
        let a: Vec<Bbox3> = (0..150).map(|_| mk(&mut rng)).collect();
        let b: Vec<Bbox3> = (0..120).map(|_| mk(&mut rng)).collect();
        let mut got = overlapping_pairs(&a, &b, 0.0);
        got.sort();
        let mut want = Vec::new();
        for i in 0..a.len() {
            for j in 0..b.len() {
                if a[i].overlaps(&b[j], 0.0) {
                    want.push((i, j));
                }
            }
        }
        assert_eq!(got, want);
    }
}
