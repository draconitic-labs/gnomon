//! Non-uniform rational B-splines in the plane (algorithms after Piegl & Tiller, *The NURBS Book*).

use crate::math::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Nurbs2 {
    pub degree: usize,
    pub knots: Vec<f64>,
    pub ctrl: Vec<Vec2>,
    /// Empty means every weight is 1 (non-rational).
    pub weights: Vec<f64>,
    /// Points the spline was fitted through, kept for round-tripping DXF fit data.
    pub fit_points: Vec<Vec2>,
}

impl Nurbs2 {
    pub fn new(degree: usize, knots: Vec<f64>, ctrl: Vec<Vec2>, weights: Vec<f64>) -> Nurbs2 {
        Nurbs2 { degree, knots, ctrl, weights, fit_points: Vec::new() }
    }

    /// A clamped uniform B-spline through the given control points.
    pub fn clamped_uniform(degree: usize, ctrl: Vec<Vec2>) -> Nurbs2 {
        let n = ctrl.len();
        let p = degree.min(n.saturating_sub(1)).max(1);
        let mut knots = vec![0.0; p + 1];
        let inner = n - p - 1;
        for i in 1..=inner {
            knots.push(i as f64 / (inner + 1) as f64);
        }
        knots.extend(std::iter::repeat_n(1.0, p + 1));
        Nurbs2::new(p, knots, ctrl, Vec::new())
    }

    pub fn is_valid(&self) -> bool {
        let n = self.ctrl.len();
        n > self.degree
            && self.degree >= 1
            && self.knots.len() == n + self.degree + 1
            && self.knots.windows(2).all(|w| w[1] >= w[0])
            && (self.weights.is_empty() || (self.weights.len() == n && self.weights.iter().all(|&w| w > 0.0)))
            && self.knots[self.degree] < self.knots[n]
    }

    pub fn is_rational(&self) -> bool {
        !self.weights.is_empty() && self.weights.iter().any(|&w| (w - 1.0).abs() > 1e-14)
    }

    pub fn weight(&self, i: usize) -> f64 {
        if self.weights.is_empty() { 1.0 } else { self.weights[i] }
    }

    pub fn domain(&self) -> (f64, f64) {
        (self.knots[self.degree], self.knots[self.ctrl.len()])
    }

    fn find_span(&self, u: f64) -> usize {
        let n = self.ctrl.len() - 1;
        let p = self.degree;
        if u >= self.knots[n + 1] {
            return n;
        }
        if u <= self.knots[p] {
            return p;
        }
        let (mut lo, mut hi) = (p, n + 1);
        let mut mid = (lo + hi) / 2;
        while u < self.knots[mid] || u >= self.knots[mid + 1] {
            if u < self.knots[mid] {
                hi = mid;
            } else {
                lo = mid;
            }
            mid = (lo + hi) / 2;
        }
        mid
    }

    /// Basis functions and their derivatives up to order `nd` at `u` (P&T algorithm A2.3).
    fn basis_derivs(&self, span: usize, u: f64, nd: usize) -> Vec<Vec<f64>> {
        let p = self.degree;
        let k = &self.knots;
        let mut ndu = vec![vec![0.0; p + 1]; p + 1];
        let mut left = vec![0.0; p + 1];
        let mut right = vec![0.0; p + 1];
        ndu[0][0] = 1.0;
        for j in 1..=p {
            left[j] = u - k[span + 1 - j];
            right[j] = k[span + j] - u;
            let mut saved = 0.0;
            for r in 0..j {
                ndu[j][r] = right[r + 1] + left[j - r];
                let temp = if ndu[j][r] != 0.0 { ndu[r][j - 1] / ndu[j][r] } else { 0.0 };
                ndu[r][j] = saved + right[r + 1] * temp;
                saved = left[j - r] * temp;
            }
            ndu[j][j] = saved;
        }
        let mut ders = vec![vec![0.0; p + 1]; nd + 1];
        for j in 0..=p {
            ders[0][j] = ndu[j][p];
        }
        let mut a = vec![vec![0.0; p + 1]; 2];
        for r in 0..=p {
            let (mut s1, mut s2) = (0usize, 1usize);
            a[0][0] = 1.0;
            for kk in 1..=nd.min(p) {
                let mut d = 0.0;
                let rk = r as isize - kk as isize;
                let pk = p as isize - kk as isize;
                if r >= kk {
                    a[s2][0] = a[s1][0] / ndu[(pk + 1) as usize][rk as usize];
                    d = a[s2][0] * ndu[rk as usize][pk as usize];
                }
                let j1 = if rk >= -1 { 1 } else { (-rk) as usize };
                let j2 = if (r as isize - 1) <= pk { kk - 1 } else { p - r };
                for j in j1..=j2 {
                    let idx = (rk + j as isize) as usize;
                    let denom = ndu[(pk + 1) as usize][idx];
                    a[s2][j] = if denom != 0.0 { (a[s1][j] - a[s1][j - 1]) / denom } else { 0.0 };
                    d += a[s2][j] * ndu[idx][pk as usize];
                }
                if r as isize <= pk {
                    let denom = ndu[(pk + 1) as usize][r];
                    a[s2][kk] = if denom != 0.0 { -a[s1][kk - 1] / denom } else { 0.0 };
                    d += a[s2][kk] * ndu[r][pk as usize];
                }
                ders[kk][r] = d;
                std::mem::swap(&mut s1, &mut s2);
            }
        }
        let mut rr = p as f64;
        for kk in 1..=nd.min(p) {
            for j in 0..=p {
                ders[kk][j] *= rr;
            }
            rr *= (p - kk) as f64;
        }
        ders
    }

    /// Point and derivatives up to order `nd` at knot value `u`.
    pub fn derivs(&self, u: f64, nd: usize) -> Vec<Vec2> {
        let p = self.degree;
        let span = self.find_span(u);
        let n = self.basis_derivs(span, u, nd);
        // Homogeneous derivatives A^(k) and w^(k).
        let mut aders = vec![Vec2::ZERO; nd + 1];
        let mut wders = vec![0.0; nd + 1];
        for k in 0..=nd.min(p) {
            for j in 0..=p {
                let i = span - p + j;
                let w = self.weight(i);
                aders[k] += self.ctrl[i] * (n[k][j] * w);
                wders[k] += n[k][j] * w;
            }
        }
        // Rational: C^(k) = (A^(k) - Σ_{i=1}^{k} C(k,i) w^(i) C^(k-i)) / w.
        let mut ck = vec![Vec2::ZERO; nd + 1];
        for k in 0..=nd {
            let mut v = aders[k];
            for i in 1..=k {
                v -= ck[k - i] * (binom(k, i) * wders[i]);
            }
            ck[k] = v / wders[0];
        }
        ck
    }

    /// De Boor's algorithm on the stack, stopped `keep` rounds short: the last `keep + 1`
    /// homogeneous points, the knot span and the blend factors still to apply.
    fn de_boor(&self, u: f64, keep: usize) -> ([(Vec2, f64); 16], usize) {
        let p = self.degree;
        let span = self.find_span(u);
        let mut d = [(Vec2::ZERO, 0.0); 16];
        for (j, q) in d.iter_mut().enumerate().take(p + 1) {
            let i = span - p + j;
            let w = self.weight(i);
            *q = (self.ctrl[i] * w, w);
        }
        for r in 1..=p - keep {
            for j in (r..=p).rev() {
                let i = span - p + j;
                let (lo, hi) = (self.knots[i], self.knots[i + p + 1 - r]);
                let a = if hi > lo { (u - lo) / (hi - lo) } else { 0.0 };
                d[j] = (d[j - 1].0 * (1.0 - a) + d[j].0 * a, d[j - 1].1 * (1.0 - a) + d[j].1 * a);
            }
        }
        (d, span)
    }

    pub fn eval(&self, u: f64) -> Vec2 {
        if self.degree > 15 {
            return self.derivs(u, 0)[0];
        }
        let (d, _) = self.de_boor(u, 0);
        d[self.degree].0 / d[self.degree].1
    }

    /// Point and first derivative at knot value `u`.
    pub fn eval_deriv(&self, u: f64) -> (Vec2, Vec2) {
        let p = self.degree;
        if p > 15 {
            let d = self.derivs(u, 1);
            return (d[0], d[1]);
        }
        let (d, span) = self.de_boor(u, 1);
        let (lo, hi) = (self.knots[span], self.knots[span + 1]);
        let h = if hi > lo {
            hi - lo
        } else {
            return {
                let d = self.derivs(u, 1);
                (d[0], d[1])
            };
        };
        let a = (u - lo) / h;
        let ((p0, w0), (p1, w1)) = (d[p - 1], d[p]);
        let (pt, w) = (p0 * (1.0 - a) + p1 * a, w0 * (1.0 - a) + w1 * a);
        let k = p as f64 / h;
        let (dp, dw) = ((p1 - p0) * k, (w1 - w0) * k);
        let c = pt / w;
        (c, (dp - c * dw) / w)
    }

    /// Map a normalized parameter t ∈ [0, 1] onto the knot domain.
    pub fn u_of(&self, t: f64) -> f64 {
        let (a, b) = self.domain();
        a + (b - a) * t
    }

    pub fn t_of(&self, u: f64) -> f64 {
        let (a, b) = self.domain();
        (u - a) / (b - a)
    }

    pub fn at(&self, t: f64) -> Vec2 {
        self.eval(self.u_of(t.clamp(0.0, 1.0)))
    }

    /// Derivative with respect to the normalized parameter t.
    pub fn deriv(&self, t: f64) -> Vec2 {
        let (a, b) = self.domain();
        self.eval_deriv(self.u_of(t.clamp(0.0, 1.0))).1 * (b - a)
    }

    pub fn second_deriv(&self, t: f64) -> Vec2 {
        let (a, b) = self.domain();
        self.derivs(self.u_of(t.clamp(0.0, 1.0)), 2)[2] * ((b - a) * (b - a))
    }

    /// Distinct knot values inside the domain, including its ends.
    pub fn breakpoints(&self) -> Vec<f64> {
        let (a, b) = self.domain();
        let mut v: Vec<f64> = self.knots.iter().copied().filter(|&k| k >= a && k <= b).collect();
        v.dedup_by(|x, y| (*x - *y).abs() < 1e-14);
        v
    }

    pub fn len(&self) -> f64 {
        self.breakpoints().windows(2).map(|w| crate::geom::quad::integrate(|u| self.eval_deriv(u).1.len(), w[0], w[1], 1e-12)).sum()
    }

    /// Adaptive flattening within chord tolerance; returns (t, point) pairs with t normalized.
    pub fn flatten_params(&self, tol: f64) -> Vec<(f64, Vec2)> {
        let bp = self.breakpoints();
        let mut out = vec![(0.0, self.at(0.0))];
        for w in bp.windows(2) {
            let (t0, t1) = (self.t_of(w[0]), self.t_of(w[1]));
            let n0 = 4 * self.degree.max(1);
            let mut prev = t0;
            for i in 1..=n0 {
                let t = t0 + (t1 - t0) * i as f64 / n0 as f64;
                self.subdivide(prev, t, tol, 0, &mut out);
                prev = t;
            }
        }
        out
    }

    fn subdivide(&self, t0: f64, t1: f64, tol: f64, depth: u32, out: &mut Vec<(f64, Vec2)>) {
        let p0 = out.last().map(|x| x.1).unwrap_or_else(|| self.at(t0));
        let p1 = self.at(t1);
        let pm = self.at(0.5 * (t0 + t1));
        let q1 = self.at(0.25 * (3.0 * t0 + t1));
        let q3 = self.at(0.25 * (t0 + 3.0 * t1));
        let chord = super::prim::Line2::new(p0, p1);
        let dev = [pm, q1, q3].iter().map(|&q| point_segment_dist(q, chord.a, chord.b).0).fold(0.0, f64::max);
        if dev <= tol || depth >= 18 {
            out.push((t1, p1));
        } else {
            let tm = 0.5 * (t0 + t1);
            self.subdivide(t0, tm, tol, depth + 1, out);
            self.subdivide(tm, t1, tol, depth + 1, out);
        }
    }

    pub fn flatten(&self, tol: f64) -> Vec<Vec2> {
        self.flatten_params(tol).into_iter().map(|x| x.1).collect()
    }

    pub fn bbox(&self) -> Bbox2 {
        // The ends, the knots, and every place where the curve turns back in x or y.
        let mut b = Bbox2::from_points([self.at(0.0), self.at(1.0)]);
        for w in self.breakpoints().windows(2) {
            let n = 4 * self.degree;
            let at = |k: usize| w[0] + (w[1] - w[0]) * k as f64 / n as f64;
            let (p, mut d0) = self.eval_deriv(at(0));
            b.add(p);
            for k in 1..=n {
                let (p, d1) = self.eval_deriv(at(k));
                b.add(p);
                for x in [true, false] {
                    let f = |d: Vec2| if x { d.x } else { d.y };
                    if f(d0) * f(d1) < 0.0 {
                        let (mut lo, mut hi) = (at(k - 1), at(k));
                        for _ in 0..40 {
                            let m = 0.5 * (lo + hi);
                            if f(self.eval_deriv(m).1) * f(d0) > 0.0 { lo = m } else { hi = m }
                        }
                        b.add(self.eval(0.5 * (lo + hi)));
                    }
                }
                d0 = d1;
            }
        }
        b
    }

    pub fn ctrl_bbox(&self) -> Bbox2 {
        Bbox2::from_points(self.ctrl.iter().copied())
    }

    pub fn closest(&self, p: Vec2) -> (f64, Vec2) {
        let pts = self.flatten_params(1e-4 * self.ctrl_bbox().diag().max(1e-9));
        let mut best = (0.0, f64::INFINITY);
        for w in pts.windows(2) {
            let (d, s) = point_segment_dist(p, w[0].1, w[1].1);
            if d < best.1 {
                best = (w[0].0 + (w[1].0 - w[0].0) * s, d);
            }
        }
        let mut t = best.0;
        for _ in 0..30 {
            let q = self.at(t) - p;
            let d1 = self.deriv(t);
            let d2 = self.second_deriv(t);
            let f = q.dot(d1);
            let fp = d1.dot(d1) + q.dot(d2);
            if fp.abs() < 1e-300 {
                break;
            }
            let nt = (t - f / fp).clamp(0.0, 1.0);
            if (nt - t).abs() < 1e-15 {
                t = nt;
                break;
            }
            t = nt;
        }
        (t, self.at(t))
    }

    /// Insert knot `u` once (Boehm's algorithm in homogeneous coordinates).
    pub fn insert_knot(&self, u: f64) -> Nurbs2 {
        let p = self.degree;
        let k = self.find_span(u);
        let hw: Vec<(Vec2, f64)> = (0..self.ctrl.len()).map(|i| (self.ctrl[i] * self.weight(i), self.weight(i))).collect();
        let mut nq = Vec::with_capacity(hw.len() + 1);
        for i in 0..=hw.len() {
            if i + p <= k {
                nq.push(hw[i]);
            } else if i > k {
                nq.push(hw[i - 1]);
            } else {
                let a = (u - self.knots[i]) / (self.knots[i + p] - self.knots[i]);
                let (p0, w0) = hw[i - 1];
                let (p1, w1) = hw[i];
                nq.push((p0 * (1.0 - a) + p1 * a, w0 * (1.0 - a) + w1 * a));
            }
        }
        let mut knots = self.knots.clone();
        knots.insert(k + 1, u);
        let rational = !self.weights.is_empty();
        Nurbs2 { degree: p, knots, ctrl: nq.iter().map(|(q, w)| *q / *w).collect(), weights: if rational { nq.iter().map(|x| x.1).collect() } else { Vec::new() }, fit_points: Vec::new() }
    }

    /// Split at normalized parameter t into two clamped splines.
    pub fn split(&self, t: f64) -> (Nurbs2, Nurbs2) {
        let u = self.u_of(t);
        let p = self.degree;
        let mult = self.knots.iter().filter(|&&k| (k - u).abs() < 1e-14).count();
        let mut s = self.clone();
        s.fit_points.clear();
        for _ in mult..p + 1 {
            s = s.insert_knot(u);
        }
        // Now u has multiplicity p+1; locate its first occurrence.
        let first = s.knots.iter().position(|&k| (k - u).abs() < 1e-14).unwrap();
        let rational = !s.weights.is_empty();
        let left_n = first; // control points before the split
        let left = Nurbs2 {
            degree: p,
            knots: s.knots[..first + p + 1].to_vec(),
            ctrl: s.ctrl[..left_n].to_vec(),
            weights: if rational { s.weights[..left_n].to_vec() } else { Vec::new() },
            fit_points: Vec::new(),
        };
        let right =
            Nurbs2 { degree: p, knots: s.knots[first..].to_vec(), ctrl: s.ctrl[left_n..].to_vec(), weights: if rational { s.weights[left_n..].to_vec() } else { Vec::new() }, fit_points: Vec::new() };
        (left, right)
    }

    pub fn sub(&self, t0: f64, t1: f64) -> Nurbs2 {
        let mut c = self.clone();
        c.fit_points.clear();
        let (a, b) = self.domain();
        let t0 = if (b - a) * t0 < 1e-13 { 0.0 } else { t0 };
        if t0 > 1e-12 {
            c = c.split(t0).1;
        }
        if t1 < 1.0 - 1e-12 {
            let tt = (t1 - t0) / (1.0 - t0);
            c = c.split(tt).0;
        }
        c
    }

    pub fn reversed(&self) -> Nurbs2 {
        let (a, b) = (self.knots[0], self.knots[self.knots.len() - 1]);
        let mut knots: Vec<f64> = self.knots.iter().rev().map(|k| a + b - k).collect();
        knots.iter_mut().for_each(|k| *k = k.clamp(a, b));
        let mut w = self.weights.clone();
        w.reverse();
        let mut fp = self.fit_points.clone();
        fp.reverse();
        Nurbs2 { degree: self.degree, knots, ctrl: self.ctrl.iter().rev().copied().collect(), weights: w, fit_points: fp }
    }

    /// Affine maps act on control points (NURBS are affinely invariant).
    pub fn transform(&self, x: &Xform2) -> Nurbs2 {
        Nurbs2 {
            degree: self.degree,
            knots: self.knots.clone(),
            ctrl: self.ctrl.iter().map(|&p| x.apply(p)).collect(),
            weights: self.weights.clone(),
            fit_points: self.fit_points.iter().map(|&p| x.apply(p)).collect(),
        }
    }

    pub fn is_closed(&self) -> bool {
        self.at(0.0).approx_eq(self.at(1.0), 1e-9)
    }

    /// Cubic (or lower) interpolation through `pts` with chord-length parameters
    /// and averaged knots (P&T §9.2.1). Optional end tangents fix the end derivatives.
    pub fn interpolate(pts: &[Vec2], degree: usize, start_tan: Option<Vec2>, end_tan: Option<Vec2>) -> Option<Nurbs2> {
        let pts: Vec<Vec2> = {
            let mut v: Vec<Vec2> = Vec::new();
            for &p in pts {
                if v.last().is_none_or(|q: &Vec2| !q.approx_eq(p, 1e-12)) {
                    v.push(p);
                }
            }
            v
        };
        let m = pts.len();
        if m < 2 {
            return None;
        }
        let extra = start_tan.is_some() as usize + end_tan.is_some() as usize;
        let n_ctrl = m + extra;
        let p = degree.min(n_ctrl - 1).max(1);
        // Chord-length parameters.
        let mut ub = vec![0.0; m];
        let total: f64 = pts.windows(2).map(|w| w[0].dist(w[1])).sum();
        for i in 1..m {
            ub[i] = ub[i - 1] + pts[i].dist(pts[i - 1]) / total;
        }
        ub[m - 1] = 1.0;
        // Parameters for knot averaging include the tangent rows.
        let mut uk: Vec<f64> = Vec::new();
        if start_tan.is_some() {
            uk.push(0.0);
        }
        uk.extend(ub.iter().copied());
        if end_tan.is_some() {
            uk.push(1.0);
        }
        let mut knots = vec![0.0; p + 1];
        for j in 1..n_ctrl - p {
            let s: f64 = uk[j..j + p].iter().sum();
            knots.push(s / p as f64);
        }
        knots.extend(std::iter::repeat_n(1.0, p + 1));
        let tmp = Nurbs2::new(p, knots.clone(), vec![Vec2::ZERO; n_ctrl], Vec::new());
        // Assemble the linear system rows.
        let mut a = vec![vec![0.0; n_ctrl]; n_ctrl];
        let mut rhs = vec![Vec2::ZERO; n_ctrl];
        let mut row = 0;
        let mut put = |u: f64, order: usize, val: Vec2, a: &mut Vec<Vec<f64>>, rhs: &mut Vec<Vec2>| {
            let span = tmp.find_span(u);
            let d = tmp.basis_derivs(span, u, order);
            for j in 0..=p {
                a[row][span - p + j] = d[order][j];
            }
            rhs[row] = val;
            row += 1;
        };
        put(ub[0], 0, pts[0], &mut a, &mut rhs);
        if let Some(t) = start_tan {
            put(0.0, 1, t * total, &mut a, &mut rhs);
        }
        for i in 1..m - 1 {
            put(ub[i], 0, pts[i], &mut a, &mut rhs);
        }
        if let Some(t) = end_tan {
            put(1.0, 1, t * total, &mut a, &mut rhs);
        }
        put(ub[m - 1], 0, pts[m - 1], &mut a, &mut rhs);
        let ctrl = solve_dense(a, rhs)?;
        let mut s = Nurbs2::new(p, knots, ctrl, Vec::new());
        s.fit_points = pts;
        Some(s)
    }

    /// A spline through fit points the way AutoCAD and BricsCAD build one: cubic, chord-length
    /// parameters, the interior knots at the fit parameters ("natural" knots) and two extra
    /// control points fixed by the end conditions — zero second derivative at an end without a
    /// tangent, otherwise the first derivative along the tangent with the total chord length as
    /// its magnitude.
    pub fn interpolate_cad(fit: &[Vec2], start_tan: Option<Vec2>, end_tan: Option<Vec2>) -> Option<Nurbs2> {
        let mut pts: Vec<Vec2> = Vec::new();
        for &p in fit {
            if pts.last().is_none_or(|q: &Vec2| !q.approx_eq(p, 1e-12)) {
                pts.push(p);
            }
        }
        let m = pts.len();
        if m < 2 {
            return None;
        }
        let total: f64 = pts.windows(2).map(|w| w[0].dist(w[1])).sum();
        let mut ub = vec![0.0; m];
        for i in 1..m {
            ub[i] = ub[i - 1] + pts[i].dist(pts[i - 1]) / total;
        }
        ub[m - 1] = 1.0;
        let p = 3;
        let n_ctrl = m + 2;
        let mut knots = vec![0.0; p + 1];
        knots.extend_from_slice(&ub[1..m - 1]);
        knots.extend(std::iter::repeat_n(1.0, p + 1));
        let tmp = Nurbs2::new(p, knots.clone(), vec![Vec2::ZERO; n_ctrl], Vec::new());
        let mut a = vec![vec![0.0; n_ctrl]; n_ctrl];
        let mut rhs = vec![Vec2::ZERO; n_ctrl];
        let mut row = 0;
        let mut put = |u: f64, order: usize, val: Vec2, a: &mut Vec<Vec<f64>>, rhs: &mut Vec<Vec2>| {
            let span = tmp.find_span(u);
            let d = tmp.basis_derivs(span, u, order);
            for j in 0..=p {
                a[row][span - p + j] = d[order][j];
            }
            rhs[row] = val;
            row += 1;
        };
        put(0.0, 0, pts[0], &mut a, &mut rhs);
        match start_tan {
            Some(t) => put(0.0, 1, t.norm() * total, &mut a, &mut rhs),
            None => put(0.0, 2, Vec2::ZERO, &mut a, &mut rhs),
        }
        for i in 1..m - 1 {
            put(ub[i], 0, pts[i], &mut a, &mut rhs);
        }
        match end_tan {
            Some(t) => put(1.0, 1, t.norm() * total, &mut a, &mut rhs),
            None => put(1.0, 2, Vec2::ZERO, &mut a, &mut rhs),
        }
        put(1.0, 0, pts[m - 1], &mut a, &mut rhs);
        let ctrl = solve_dense(a, rhs)?;
        let mut s = Nurbs2::new(p, knots, ctrl, Vec::new());
        s.fit_points = pts;
        Some(s)
    }

    /// Bézier pieces (control points in normalized order) for non-rational splines of degree ≤ 3,
    /// each elevated to cubic. `None` for rational or higher-degree splines.
    pub fn to_cubic_beziers(&self) -> Option<Vec<[Vec2; 4]>> {
        if self.is_rational() || self.degree > 3 {
            return None;
        }
        let p = self.degree;
        let mut s = self.clone();
        // Raise every interior knot to multiplicity p.
        for u in self.breakpoints() {
            let (a, b) = s.domain();
            if u <= a || u >= b {
                continue;
            }
            let mult = s.knots.iter().filter(|&&k| (k - u).abs() < 1e-14).count();
            for _ in mult..p {
                s = s.insert_knot(u);
            }
        }
        let mut out = Vec::new();
        let segs = (s.ctrl.len() - 1) / p;
        for i in 0..segs {
            let c = &s.ctrl[i * p..=i * p + p];
            let cub = match p {
                1 => [c[0], c[0].lerp(c[1], 1.0 / 3.0), c[0].lerp(c[1], 2.0 / 3.0), c[1]],
                2 => [c[0], c[0] + (c[1] - c[0]) * (2.0 / 3.0), c[2] + (c[1] - c[2]) * (2.0 / 3.0), c[2]],
                _ => [c[0], c[1], c[2], c[3]],
            };
            out.push(cub);
        }
        Some(out)
    }
}

fn binom(n: usize, k: usize) -> f64 {
    let mut r = 1.0;
    for i in 0..k {
        r = r * (n - i) as f64 / (i + 1) as f64;
    }
    r
}

/// Solve a dense linear system with vector right-hand sides (partial pivoting).
pub fn solve_dense(mut a: Vec<Vec<f64>>, mut b: Vec<Vec2>) -> Option<Vec<Vec2>> {
    let n = a.len();
    for col in 0..n {
        let piv = (col..n).max_by(|&i, &j| a[i][col].abs().partial_cmp(&a[j][col].abs()).unwrap())?;
        if a[piv][col].abs() < 1e-300 {
            return None;
        }
        a.swap(col, piv);
        b.swap(col, piv);
        for r in col + 1..n {
            let f = a[r][col] / a[col][col];
            if f == 0.0 {
                continue;
            }
            for c in col..n {
                a[r][c] -= f * a[col][c];
            }
            let bc = b[col];
            b[r] -= bc * f;
        }
    }
    let mut x = vec![Vec2::ZERO; n];
    for r in (0..n).rev() {
        let mut s = b[r];
        for c in r + 1..n {
            s -= x[c] * a[r][c];
        }
        x[r] = s / a[r][r];
    }
    Some(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    /// A quarter circle as a rational quadratic: exact on the circle.
    fn quarter() -> Nurbs2 {
        let w = std::f64::consts::FRAC_1_SQRT_2;
        Nurbs2::new(2, vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], vec![v2(1.0, 0.0), v2(1.0, 1.0), v2(0.0, 1.0)], vec![1.0, w, 1.0])
    }

    #[test]
    fn rational_circle_is_exact() {
        let q = quarter();
        assert!(q.is_valid());
        for i in 0..=100 {
            let p = q.at(i as f64 / 100.0);
            assert!((p.len() - 1.0).abs() < 1e-14);
        }
        assert!((q.len() - PI / 2.0).abs() < 1e-11);
        // Tangent is perpendicular to the radius.
        for i in 0..=10 {
            let t = i as f64 / 10.0;
            assert!(q.at(t).dot(q.deriv(t)).abs() < 1e-12);
        }
    }

    #[test]
    fn derivative_matches_finite_difference() {
        let s = Nurbs2::new(
            3,
            vec![0.0, 0.0, 0.0, 0.0, 0.3, 0.7, 1.0, 1.0, 1.0, 1.0],
            vec![v2(0.0, 0.0), v2(1.0, 2.0), v2(3.0, 3.0), v2(4.0, 0.0), v2(6.0, 1.0), v2(7.0, 4.0)],
            vec![1.0, 0.5, 2.0, 1.0, 0.8, 1.0],
        );
        assert!(s.is_valid());
        let h = 1e-6;
        for i in 1..20 {
            let t = i as f64 / 20.0;
            let fd = (s.at(t + h) - s.at(t - h)) / (2.0 * h);
            assert!(fd.approx_eq(s.deriv(t), 1e-5 * fd.len().max(1.0)), "t={t}");
            let fd2 = (s.deriv(t + h) - s.deriv(t - h)) / (2.0 * h);
            assert!(fd2.approx_eq(s.second_deriv(t), 1e-4 * fd2.len().max(1.0)), "t={t}");
        }
    }

    #[test]
    fn split_and_insert_preserve_shape() {
        let s = Nurbs2::clamped_uniform(3, vec![v2(0.0, 0.0), v2(1.0, 3.0), v2(4.0, 3.0), v2(5.0, 0.0), v2(8.0, 2.0)]);
        let k = s.insert_knot(0.37);
        for i in 0..=50 {
            let t = i as f64 / 50.0;
            assert!(s.at(t).approx_eq(k.at(t), 1e-12));
        }
        let (l, r) = s.split(0.4);
        assert!(l.is_valid() && r.is_valid());
        for i in 0..=20 {
            let t = i as f64 / 20.0;
            assert!(l.at(t).approx_eq(s.eval(s.u_of(0.0) + (s.u_of(0.4) - s.u_of(0.0)) * t), 1e-11));
            assert!(r.at(t).approx_eq(s.eval(s.u_of(0.4) + (s.u_of(1.0) - s.u_of(0.4)) * t), 1e-11));
        }
        assert!((l.len() + r.len() - s.len()).abs() < 1e-9);
    }

    #[test]
    fn interpolation_passes_through_points() {
        let pts = [v2(0.0, 0.0), v2(1.0, 1.0), v2(2.0, 0.5), v2(4.0, 2.0), v2(5.0, -1.0)];
        let s = Nurbs2::interpolate(&pts, 3, None, None).unwrap();
        assert!(s.is_valid());
        for p in pts {
            let (_, q) = s.closest(p);
            assert!(q.dist(p) < 1e-9, "{p:?} {q:?}");
        }
        let st = Nurbs2::interpolate(&pts, 3, Some(v2(0.0, 1.0)), Some(v2(1.0, 0.0))).unwrap();
        assert!(st.deriv(0.0).norm().approx_eq(v2(0.0, 1.0), 1e-9));
        assert!(st.deriv(1.0).norm().approx_eq(v2(1.0, 0.0), 1e-9));
    }

    #[test]
    fn bezier_decomposition_matches() {
        let s = Nurbs2::clamped_uniform(3, vec![v2(0.0, 0.0), v2(1.0, 3.0), v2(4.0, 3.0), v2(5.0, 0.0), v2(8.0, 2.0), v2(9.0, 5.0)]);
        let bz = s.to_cubic_beziers().unwrap();
        assert_eq!(bz.len(), 3);
        let bez = |c: &[Vec2; 4], t: f64| {
            let m = 1.0 - t;
            c[0] * (m * m * m) + c[1] * (3.0 * m * m * t) + c[2] * (3.0 * m * t * t) + c[3] * (t * t * t)
        };
        for (i, c) in bz.iter().enumerate() {
            for j in 0..=10 {
                let tl = j as f64 / 10.0;
                let t = (i as f64 + tl) / 3.0;
                assert!(bez(c, tl).approx_eq(s.at(t), 1e-12));
            }
        }
    }
}
