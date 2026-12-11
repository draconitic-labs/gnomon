//! Adaptive Gauss–Legendre quadrature.

const X: [f64; 7] = [
    0.0,
    0.405_845_151_377_397_2,
    -0.405_845_151_377_397_2,
    0.741_531_185_599_394_4,
    -0.741_531_185_599_394_4,
    0.949_107_912_342_758_5,
    -0.949_107_912_342_758_5,
];
const W: [f64; 7] = [
    0.417_959_183_673_469_4,
    0.381_830_050_505_118_9,
    0.381_830_050_505_118_9,
    0.279_705_391_489_276_7,
    0.279_705_391_489_276_7,
    0.129_484_966_168_869_7,
    0.129_484_966_168_869_7,
];

fn gauss7<F: Fn(f64) -> f64>(f: &F, a: f64, b: f64) -> f64 {
    let h = 0.5 * (b - a);
    let m = 0.5 * (a + b);
    let mut s = 0.0;
    for i in 0..7 {
        s += W[i] * f(m + h * X[i]);
    }
    s * h
}

fn adapt<F: Fn(f64) -> f64>(f: &F, a: f64, b: f64, whole: f64, tol: f64, depth: u32) -> f64 {
    let m = 0.5 * (a + b);
    let l = gauss7(f, a, m);
    let r = gauss7(f, m, b);
    if depth == 0 || (l + r - whole).abs() <= tol * (1.0 + (l + r).abs()) {
        return l + r;
    }
    adapt(f, a, m, l, tol, depth - 1) + adapt(f, m, b, r, tol, depth - 1)
}

/// ∫ₐᵇ f to a relative tolerance `tol`.
pub fn integrate<F: Fn(f64) -> f64>(f: F, a: f64, b: f64, tol: f64) -> f64 {
    if a == b {
        return 0.0;
    }
    // Start from a few panels so short features are not missed.
    let n = 8;
    let mut s = 0.0;
    for i in 0..n {
        let lo = a + (b - a) * i as f64 / n as f64;
        let hi = a + (b - a) * (i + 1) as f64 / n as f64;
        let whole = gauss7(&f, lo, hi);
        s += adapt(&f, lo, hi, whole, tol, 24);
    }
    s
}

#[cfg(test)]
mod tests {
    #[test]
    fn integrates_known_functions() {
        let pi = super::integrate(|x| 4.0 / (1.0 + x * x), 0.0, 1.0, 1e-14);
        assert!((pi - std::f64::consts::PI).abs() < 1e-13);
        let s = super::integrate(|x: f64| x.sin(), 0.0, std::f64::consts::PI, 1e-14);
        assert!((s - 2.0).abs() < 1e-13);
    }
}
