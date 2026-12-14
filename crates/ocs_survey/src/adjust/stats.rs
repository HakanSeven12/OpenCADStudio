//! The probability distributions the adjustment's tests need: chi-square
//! (the variance factor test, the error ellipse scale) and Student's t
//! (the tau criterion for outliers).
//!
//! The incomplete gamma and beta functions follow Press et al., Numerical
//! Recipes (3rd ed., 2007), §6.2 and §6.4; quantiles are found by
//! bisection, which is plenty fast for a handful of calls per adjustment.

/// ln Γ(x) for x > 0 (Lanczos approximation, g = 7, n = 9).
fn ln_gamma(x: f64) -> f64 {
    const C: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if x < 0.5 {
        // Reflection.
        let pi = std::f64::consts::PI;
        return (pi / (pi * x).sin()).ln() - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let mut sum = C[0];
    for (i, c) in C.iter().enumerate().skip(1) {
        sum += c / (x + i as f64);
    }
    let t = x + 7.5;
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + sum.ln()
}

/// The regularized lower incomplete gamma function P(a, x).
fn gamma_p(a: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    let ln_front = a * x.ln() - x - ln_gamma(a);
    if x < a + 1.0 {
        // Series.
        let (mut term, mut sum, mut n) = (1.0 / a, 1.0 / a, a);
        for _ in 0..1000 {
            n += 1.0;
            term *= x / n;
            sum += term;
            if term.abs() < sum.abs() * 1e-16 {
                break;
            }
        }
        (sum.ln() + ln_front).exp().min(1.0)
    } else {
        // Continued fraction for Q, by the modified Lentz method.
        let tiny = 1e-300;
        let mut b = x + 1.0 - a;
        let mut c = 1.0 / tiny;
        let mut d = 1.0 / b;
        let mut h = d;
        for i in 1..1000 {
            let an = -(i as f64) * (i as f64 - a);
            b += 2.0;
            d = an * d + b;
            if d.abs() < tiny {
                d = tiny;
            }
            c = b + an / c;
            if c.abs() < tiny {
                c = tiny;
            }
            d = 1.0 / d;
            let delta = d * c;
            h *= delta;
            if (delta - 1.0).abs() < 1e-16 {
                break;
            }
        }
        1.0 - (ln_front.exp() * h).min(1.0)
    }
}

/// The regularized incomplete beta function I_x(a, b).
fn beta_inc(a: f64, b: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let front =
        (ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln()).exp();
    // The continued fraction converges fast for x < (a + 1) / (a + b + 2).
    if x < (a + 1.0) / (a + b + 2.0) {
        front * beta_cf(a, b, x) / a
    } else {
        1.0 - front * beta_cf(b, a, 1.0 - x) / b
    }
}

fn beta_cf(a: f64, b: f64, x: f64) -> f64 {
    let tiny = 1e-300;
    let (qab, qap, qam) = (a + b, a + 1.0, a - 1.0);
    let mut c = 1.0;
    let mut d = 1.0 - qab * x / qap;
    if d.abs() < tiny {
        d = tiny;
    }
    d = 1.0 / d;
    let mut h = d;
    for m in 1..1000 {
        let m = m as f64;
        let m2 = 2.0 * m;
        let aa = m * (b - m) * x / ((qam + m2) * (a + m2));
        d = 1.0 + aa * d;
        if d.abs() < tiny {
            d = tiny;
        }
        c = 1.0 + aa / c;
        if c.abs() < tiny {
            c = tiny;
        }
        d = 1.0 / d;
        h *= d * c;
        let aa = -(a + m) * (qab + m) * x / ((a + m2) * (qap + m2));
        d = 1.0 + aa * d;
        if d.abs() < tiny {
            d = tiny;
        }
        c = 1.0 + aa / c;
        if c.abs() < tiny {
            c = tiny;
        }
        d = 1.0 / d;
        let delta = d * c;
        h *= delta;
        if (delta - 1.0).abs() < 1e-16 {
            break;
        }
    }
    h
}

/// P(X ≤ x) for chi-square with `dof` degrees of freedom.
pub fn chi_square_cdf(x: f64, dof: f64) -> f64 {
    gamma_p(dof / 2.0, x / 2.0)
}

/// P(T ≤ t) for Student's t with `dof` degrees of freedom.
pub fn t_cdf(t: f64, dof: f64) -> f64 {
    let tail = 0.5 * beta_inc(dof / 2.0, 0.5, dof / (dof + t * t));
    if t >= 0.0 {
        1.0 - tail
    } else {
        tail
    }
}

/// The x with `cdf(x) = p`, for an increasing `cdf` on [lo, ∞).
fn bisect(cdf: impl Fn(f64) -> f64, p: f64, lo: f64) -> f64 {
    let (mut lo, mut hi) = (lo, 1.0_f64.max(lo + 1.0));
    while cdf(hi) < p {
        lo = hi;
        hi *= 2.0;
    }
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if cdf(mid) < p {
            lo = mid;
        } else {
            hi = mid;
        }
        if hi - lo <= 1e-12 * hi.abs().max(1.0) {
            break;
        }
    }
    0.5 * (lo + hi)
}

/// The chi-square quantile: the x with P(X ≤ x) = `p`.
pub fn chi_square_quantile(p: f64, dof: f64) -> f64 {
    bisect(|x| chi_square_cdf(x, dof), p, 0.0)
}

/// Student's t quantile: the t with P(T ≤ t) = `p` (p ≥ 0.5).
pub fn t_quantile(p: f64, dof: f64) -> f64 {
    bisect(|t| t_cdf(t, dof), p, 0.0)
}

/// The two-sided standard normal quantile for `confidence` (1.96 for 95%).
pub fn normal_two_sided(confidence: f64) -> f64 {
    chi_square_quantile(confidence, 1.0).sqrt()
}

/// The critical value of Pope's tau criterion (Pope, A. J., 1976, The
/// statistics of residuals and the detection of outliers, NOAA Technical
/// Report NOS 65 NGS 1): `n` observations tested, `dof` degrees of freedom,
/// overall significance `alpha` shared out among the observations.
/// `None` with fewer than two degrees of freedom.
pub fn tau_critical(n: usize, dof: usize, alpha: f64) -> Option<f64> {
    if dof < 2 || n == 0 {
        return None;
    }
    let r = dof as f64;
    let t = t_quantile(1.0 - alpha / (2.0 * n as f64), r - 1.0);
    Some(t * r.sqrt() / (r - 1.0 + t * t).sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Table values from the NIST/SEMATECH e-Handbook of Statistical
    // Methods, §1.3.6.7.2 (t) and §1.3.6.7.4 (chi-square), printed to three
    // decimals.
    #[test]
    fn chi_square_matches_the_nist_table() {
        assert!((chi_square_quantile(0.975, 10.0) - 20.483).abs() < 5e-4);
        assert!((chi_square_quantile(0.025, 10.0) - 3.247).abs() < 5e-4);
        assert!((chi_square_quantile(0.95, 1.0) - 3.841).abs() < 5e-4);
        assert!((chi_square_quantile(0.95, 2.0) - 5.991).abs() < 5e-4);
        assert!((chi_square_quantile(0.975, 100.0) - 129.561).abs() < 5e-4);
    }

    #[test]
    fn t_matches_the_nist_table() {
        assert!((t_quantile(0.975, 10.0) - 2.228).abs() < 5e-4);
        assert!((t_quantile(0.995, 5.0) - 4.032).abs() < 5e-4);
        assert!((t_quantile(0.95, 1.0) - 6.314).abs() < 5e-4);
        assert!((normal_two_sided(0.95) - 1.960).abs() < 5e-4);
    }

    #[test]
    fn tau_tends_to_the_t_value_and_is_bounded() {
        // τ ≤ √r always; for one observation and many degrees of freedom it
        // is the two-sided t (normal) value.
        let tau = tau_critical(1, 10_000, 0.05).unwrap();
        assert!((tau - 1.960).abs() < 2e-3);
        let tau = tau_critical(50, 3, 0.05).unwrap();
        assert!(tau < 3.0_f64.sqrt());
        assert!(tau_critical(5, 1, 0.05).is_none());
    }

    #[test]
    fn tau_at_one_percent_is_what_tbc_reports() {
        // Trimble Business Center's network adjustment reports print the
        // critical tau to one decimal: 3.8 for 147 observations tested with
        // 89 degrees of freedom, 3.9 with 115 (Pope's formula at α = 1%:
        // 3.842 and 3.873; at 5% it would be 3.485 and 3.507).
        assert!((tau_critical(147, 89, 0.01).unwrap() - 3.842).abs() < 5e-4);
        assert!((tau_critical(147, 115, 0.01).unwrap() - 3.873).abs() < 5e-4);
        assert!((tau_critical(147, 89, 0.05).unwrap() - 3.485).abs() < 5e-4);
    }
}
