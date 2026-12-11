//! Real roots of low-degree polynomials, polished with Newton steps.

/// Real roots of `a x² + b x + c = 0`, sorted, with a double root reported once.
pub fn solve_quadratic(a: f64, b: f64, c: f64) -> Vec<f64> {
    let scale = a.abs().max(b.abs()).max(c.abs());
    if scale == 0.0 {
        return vec![];
    }
    if a.abs() <= 1e-14 * scale {
        if b.abs() <= 1e-14 * scale {
            return vec![];
        }
        return vec![-c / b];
    }
    let disc = b * b - 4.0 * a * c;
    let tol = 1e-13 * (b * b).max((4.0 * a * c).abs());
    if disc < -tol {
        return vec![];
    }
    if disc <= tol {
        return vec![-b / (2.0 * a)];
    }
    // Numerically stable form: avoid cancellation between -b and sqrt(disc).
    let q = -0.5 * (b + b.signum() * disc.sqrt());
    let (mut r1, mut r2) = if q != 0.0 { (q / a, c / q) } else { (0.0, -b / a) };
    if r1 > r2 {
        std::mem::swap(&mut r1, &mut r2);
    }
    vec![r1, r2]
}

fn eval(c: &[f64], x: f64) -> (f64, f64) {
    // Horner for value and derivative; c is highest degree first.
    let mut p = 0.0;
    let mut d = 0.0;
    for &k in c {
        d = d * x + p;
        p = p * x + k;
    }
    (p, d)
}

fn polish(c: &[f64], mut x: f64) -> f64 {
    for _ in 0..8 {
        let (p, d) = eval(c, x);
        if d == 0.0 {
            break;
        }
        let nx = x - p / d;
        if !nx.is_finite() || (nx - x).abs() <= 1e-16 * x.abs().max(1.0) {
            if nx.is_finite() && eval(c, nx).0.abs() < p.abs() {
                x = nx;
            }
            break;
        }
        if eval(c, nx).0.abs() > p.abs() {
            break;
        }
        x = nx;
    }
    x
}

/// Sort and merge roots closer than `tol` (relative); a multiple root computed in floating
/// point splits into a cluster about √ε wide, which this collapses to its mean.
fn dedup(r: Vec<f64>, tol: f64, coeffs: &[f64]) -> Vec<f64> {
    // Derivative coefficients (highest degree first), to refine multiple roots, which are
    // simple roots of the derivative and so well conditioned there.
    let n = coeffs.len() - 1;
    let dc: Vec<f64> = coeffs[..n].iter().enumerate().map(|(i, c)| c * (n - i) as f64).collect();
    cluster(r, tol)
        .into_iter()
        .map(|(x, m)| {
            if m < 2 {
                return x;
            }
            let y = polish(&dc, x);
            // Accept when the value stays at the level of rounding noise in evaluating p.
            let noise: f64 = 1e-14 * coeffs.iter().fold(0.0, |acc, c| acc * y.abs() + c.abs());
            if (y - x).abs() <= tol * (1.0 + x.abs()) && eval(coeffs, y).0.abs() <= eval(coeffs, x).0.abs().max(noise) { y } else { x }
        })
        .collect()
}

fn cluster(mut r: Vec<f64>, tol: f64) -> Vec<(f64, usize)> {
    r.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mut out: Vec<(f64, usize)> = Vec::new();
    for x in r {
        match out.last_mut() {
            Some((s, n)) if (x - *s / *n as f64).abs() <= tol * (1.0 + x.abs()) => {
                *s += x;
                *n += 1;
            }
            _ => out.push((x, 1)),
        }
    }
    out.into_iter().map(|(s, n)| (s / n as f64, n)).collect()
}

/// Real roots of `a x³ + b x² + c x + d = 0`, sorted.
pub fn solve_cubic(a: f64, b: f64, c: f64, d: f64) -> Vec<f64> {
    let scale = a.abs().max(b.abs()).max(c.abs()).max(d.abs());
    if scale == 0.0 {
        return vec![];
    }
    if a.abs() <= 1e-14 * scale {
        return solve_quadratic(b, c, d);
    }
    let (b, c, d) = (b / a, c / a, d / a);
    // Depressed cubic t³ + p t + q with x = t - b/3.
    let p = c - b * b / 3.0;
    let q = 2.0 * b * b * b / 27.0 - b * c / 3.0 + d;
    let shift = -b / 3.0;
    let mut roots = Vec::new();
    let disc = (q / 2.0).powi(2) + (p / 3.0).powi(3);
    if p.abs() < 1e-15 && q.abs() < 1e-15 {
        roots.push(shift);
    } else if disc > 1e-14 * (q * q).max(1e-300) {
        let s = disc.sqrt();
        let u = (-q / 2.0 + s).cbrt();
        let v = (-q / 2.0 - s).cbrt();
        roots.push(u + v + shift);
    } else if disc < 0.0 {
        let r = (-p / 3.0).sqrt();
        let phi = (-q / (2.0 * r * r * r)).clamp(-1.0, 1.0).acos();
        for k in 0..3 {
            roots.push(2.0 * r * ((phi + 2.0 * std::f64::consts::PI * k as f64) / 3.0).cos() + shift);
        }
    } else {
        // Double root.
        let u = (-q / 2.0).cbrt();
        roots.push(2.0 * u + shift);
        roots.push(-u + shift);
    }
    let coeffs = [1.0, b, c, d];
    dedup(roots.into_iter().map(|x| polish(&coeffs, x)).collect(), 1e-7, &coeffs)
}

/// Real roots of `a x⁴ + b x³ + c x² + d x + e = 0`, sorted (Ferrari's method, then Newton polishing).
pub fn solve_quartic(a: f64, b: f64, c: f64, d: f64, e: f64) -> Vec<f64> {
    let scale = a.abs().max(b.abs()).max(c.abs()).max(d.abs()).max(e.abs());
    if scale == 0.0 {
        return vec![];
    }
    if a.abs() <= 1e-14 * scale {
        return solve_cubic(b, c, d, e);
    }
    let (b, c, d, e) = (b / a, c / a, d / a, e / a);
    // Depressed quartic y⁴ + p y² + q y + r with x = y - b/4.
    let b2 = b * b;
    let p = c - 3.0 * b2 / 8.0;
    let q = b2 * b / 8.0 - b * c / 2.0 + d;
    let r = -3.0 * b2 * b2 / 256.0 + b2 * c / 16.0 - b * d / 4.0 + e;
    let shift = -b / 4.0;
    let mut ys = Vec::new();
    if q.abs() < 1e-14 {
        // Biquadratic.
        for z in solve_quadratic(1.0, p, r) {
            if z > 1e-14 {
                ys.push(z.sqrt());
                ys.push(-z.sqrt());
            } else if z > -1e-12 {
                ys.push(0.0);
            }
        }
    } else {
        // Resolvent cubic: m³ + p m² + (p²/4 - r) m - q²/8 = 0; pick a positive root.
        let ms = solve_cubic(1.0, p, p * p / 4.0 - r, -q * q / 8.0);
        let m = ms.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if m > 0.0 {
            let s = (2.0 * m).sqrt();
            for (sgn, t) in [(1.0, s), (-1.0, -s)] {
                // y² ∓ s y + (p/2 + m ± q/(2s)) = 0
                let _ = sgn;
                for y in solve_quadratic(1.0, -t, p / 2.0 + m + q / (2.0 * t)) {
                    ys.push(y);
                }
            }
        }
    }
    let coeffs = [1.0, b, c, d, e];
    let roots: Vec<f64> = ys.into_iter().map(|y| polish(&coeffs, y + shift)).collect();
    dedup(roots, 1e-7, &coeffs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &[f64], b: &[f64]) {
        assert_eq!(a.len(), b.len(), "{a:?} vs {b:?}");
        for (x, y) in a.iter().zip(b) {
            assert!((x - y).abs() < 1e-9, "{a:?} vs {b:?}");
        }
    }

    #[test]
    fn quadratic() {
        close(&solve_quadratic(1.0, -3.0, 2.0), &[1.0, 2.0]);
        close(&solve_quadratic(1.0, 2.0, 1.0), &[-1.0]);
        close(&solve_quadratic(1.0, 0.0, 1.0), &[]);
        // Cancellation-prone: roots 1e-8 and 1e8.
        let r = solve_quadratic(1.0, -(1e8 + 1e-8), 1.0);
        assert!((r[0] - 1e-8).abs() < 1e-20 && (r[1] - 1e8).abs() < 1e-6);
    }

    #[test]
    fn cubic() {
        close(&solve_cubic(1.0, -6.0, 11.0, -6.0), &[1.0, 2.0, 3.0]);
        close(&solve_cubic(1.0, 0.0, 0.0, -8.0), &[2.0]);
        close(&solve_cubic(1.0, -3.0, 3.0, -1.0), &[1.0]);
        close(&solve_cubic(1.0, -4.0, 5.0, -2.0), &[1.0, 2.0]);
    }

    #[test]
    fn quartic() {
        // (x-1)(x-2)(x-3)(x-4)
        close(&solve_quartic(1.0, -10.0, 35.0, -50.0, 24.0), &[1.0, 2.0, 3.0, 4.0]);
        // x⁴ - 5x² + 4 = (x²-1)(x²-4)
        close(&solve_quartic(1.0, 0.0, -5.0, 0.0, 4.0), &[-2.0, -1.0, 1.0, 2.0]);
        close(&solve_quartic(1.0, 0.0, 0.0, 0.0, 1.0), &[]);
        // (x-1)²(x+2)(x-5)
        let r = solve_quartic(1.0, -5.0, -3.0, 17.0, -10.0);
        close(&r, &[-2.0, 1.0, 5.0]);
    }

    #[test]
    fn quartic_random_roots() {
        let mut rng = crate::math::Rng::new(7);
        for _ in 0..500 {
            let mut rs: Vec<f64> = (0..4).map(|_| rng.range(-10.0, 10.0)).collect();
            rs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            if rs.windows(2).any(|w| w[1] - w[0] < 1e-2) {
                continue;
            }
            let (r1, r2, r3, r4) = (rs[0], rs[1], rs[2], rs[3]);
            let b = -(r1 + r2 + r3 + r4);
            let c = r1 * r2 + r1 * r3 + r1 * r4 + r2 * r3 + r2 * r4 + r3 * r4;
            let d = -(r1 * r2 * r3 + r1 * r2 * r4 + r1 * r3 * r4 + r2 * r3 * r4);
            let e = r1 * r2 * r3 * r4;
            let got = solve_quartic(1.0, b, c, d, e);
            assert_eq!(got.len(), 4, "{rs:?} -> {got:?}");
            for (g, w) in got.iter().zip(&rs) {
                assert!((g - w).abs() < 1e-6 * (1.0 + w.abs()), "{rs:?} -> {got:?}");
            }
        }
    }
}
