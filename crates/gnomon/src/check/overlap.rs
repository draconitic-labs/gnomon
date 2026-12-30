//! Cuts that lie on top of other cuts.

use super::Piece;
use crate::geom::*;
use crate::math::*;
use std::f64::consts::TAU;

/// Call `f` for every pair of boxes that come within `pad` of each other (sweep along x).
pub(super) fn pairs(boxes: &[Bbox2], pad: f64, mut f: impl FnMut(usize, usize)) {
    let mut order: Vec<usize> = (0..boxes.len()).filter(|&i| !boxes[i].is_empty()).collect();
    order.sort_by(|&a, &b| boxes[a].min.x.total_cmp(&boxes[b].min.x));
    let mut active: Vec<usize> = Vec::new();
    for &i in &order {
        let b = &boxes[i];
        active.retain(|&j| boxes[j].max.x >= b.min.x - pad);
        for &j in &active {
            if boxes[j].min.y <= b.max.y + pad && boxes[j].max.y >= b.min.y - pad {
                f(j, i);
            }
        }
        active.push(i);
    }
}

/// The parameter intervals of `b` that lie on `a`.
fn covered(a: &Curve2, b: &Curve2, tol: f64) -> Vec<(f64, f64)> {
    let lb = b.len();
    match (a, b) {
        (Curve2::Line(la), Curve2::Line(l)) => {
            let n = la.len();
            if n <= tol || lb <= tol {
                return vec![];
            }
            if la.side_dist(l.a).abs() > tol || la.side_dist(l.b).abs() > tol {
                return vec![];
            }
            let u = la.dir() * (1.0 / n);
            let (s0, s1) = ((l.a - la.a).dot(u), (l.b - la.a).dot(u));
            let (lo, hi) = (s0.min(s1).max(0.0), s0.max(s1).min(n));
            if hi - lo <= (5.0 * tol).min(0.5 * lb) {
                return vec![];
            }
            let t = |s: f64| ((s - s0) / (s1 - s0)).clamp(0.0, 1.0);
            let (t0, t1) = (t(lo), t(hi));
            vec![(t0.min(t1), t0.max(t1))]
        }
        (Curve2::Arc(x), Curve2::Arc(y)) => {
            if x.c.dist(y.c) > tol || (x.r - y.r).abs() > tol || y.r <= tol {
                return vec![];
            }
            if x.is_full() {
                return vec![(0.0, 1.0)];
            }
            let (x, yc) = (x.to_ccw(), y.to_ccw());
            let d = norm_angle(yc.a0 - x.a0);
            let slack = tol / y.r;
            let mut out = Vec::new();
            for k in [-1.0, 0.0, 1.0] {
                let (lo, hi) = (d.max(k * TAU), (d + yc.sweep).min(k * TAU + x.sweep));
                if (hi - lo) > (5.0 * slack).min(0.5 * yc.sweep) {
                    let (t0, t1) = ((lo - d) / yc.sweep, (hi - d) / yc.sweep);
                    out.push(if y.is_ccw() { (t0, t1) } else { (1.0 - t1, 1.0 - t0) });
                }
            }
            out
        }
        (Curve2::Spline(_), Curve2::Spline(_)) | (Curve2::Ellipse(_), Curve2::Ellipse(_)) => {
            // Copies only: the same ends, either way round, and the same points between.
            let (a0, a1, b0, b1) = (a.start(), a.end(), b.start(), b.end());
            let forward = a0.dist(b0) <= tol && a1.dist(b1) <= tol;
            let back = a0.dist(b1) <= tol && a1.dist(b0) <= tol;
            if !forward && !back {
                return vec![];
            }
            let along = |flip: bool| (1..8).all(|k| b.at(k as f64 / 8.0).dist(a.at(if flip { 1.0 - k as f64 / 8.0 } else { k as f64 / 8.0 })) <= tol);
            let on = |p: Vec2| a.closest(p).1.dist(p) <= tol;
            if forward && along(false) || back && along(true) || on(b.at(0.37)) && (1..8).all(|k| on(b.at(k as f64 / 8.0))) { vec![(0.0, 1.0)] } else { vec![] }
        }
        _ => vec![],
    }
}

/// A cut-off copy: its curve, properties and whether it repeats a whole piece.
pub(super) struct Off {
    pub piece: Piece,
    pub same: bool,
}

/// Keep one of every stretch of cut; return the pieces kept and what lay on top of them.
pub(super) fn separate(raw: Vec<Piece>, tol: f64) -> (Vec<Piece>, Vec<Off>) {
    let n = raw.len();
    let lens: Vec<f64> = raw.iter().map(|p| p.len).collect();
    let boxes: Vec<Bbox2> = raw.iter().map(|p| p.curve.bbox()).collect();
    // Longer pieces keep their place; of equals, the one that comes first in the file.
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| {
        let (x, y) = ((lens[a] / tol).round(), (lens[b] / tol).round());
        y.total_cmp(&x).then(a.cmp(&b))
    });
    let mut rank = vec![0usize; n];
    for (k, &i) in order.iter().enumerate() {
        rank[i] = k;
    }
    let mut cover: Vec<Vec<(f64, f64, bool)>> = vec![Vec::new(); n];
    pairs(&boxes, tol, |i, j| {
        let (a, b) = if rank[i] < rank[j] { (i, j) } else { (j, i) };
        for (t0, t1) in covered(&raw[a].curve, &raw[b].curve, tol) {
            cover[b].push((t0, t1, (lens[a] - lens[b]).abs() <= 2.0 * tol && t0 <= 1e-6 + 2.0 * tol / lens[b] && t1 >= 1.0 - 1e-6 - 2.0 * tol / lens[b]));
        }
    });
    let (mut kept, mut off) = (Vec::with_capacity(n), Vec::new());
    for (i, p) in raw.into_iter().enumerate() {
        let c = &mut cover[i];
        if c.is_empty() {
            kept.push(p);
            continue;
        }
        let same = c.iter().any(|x| x.2);
        if same {
            off.push(Off { piece: p, same: true });
            continue;
        }
        c.sort_by(|a, b| a.0.total_cmp(&b.0));
        let slack = (2.0 * tol / lens[i]).max(1e-9);
        let mut merged: Vec<(f64, f64)> = Vec::new();
        for &(a, b, _) in c.iter() {
            match merged.last_mut() {
                Some(l) if a <= l.1 + slack => l.1 = l.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        let mut at = 0.0;
        for &(a, b) in &merged {
            if a - at > slack {
                kept.push(p.part(at, a));
            }
            off.push(Off { piece: p.part(a, b), same: false });
            at = b;
        }
        if 1.0 - at > slack {
            kept.push(p.part(at, 1.0));
        }
    }
    (kept, off)
}
