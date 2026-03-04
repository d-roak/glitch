use super::sampling::percentile;

/// Sample mean.
///
/// Returns `None` if `samples` is empty.
pub fn expected_value(samples: &[f64]) -> Option<f64> {
    if samples.is_empty() {
        return None;
    }
    Some(samples.iter().sum::<f64>() / samples.len() as f64)
}

/// Sample variance (population, not Bessel-corrected).
///
/// Returns `None` if `samples` is empty.
pub fn variance(samples: &[f64]) -> Option<f64> {
    let mean = expected_value(samples)?;
    Some(samples.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / samples.len() as f64)
}

/// Ordinary least-squares fit result.
pub struct LinearFit {
    pub slope: f64,
    pub intercept: f64,
    pub r_squared: f64,
}

/// Ordinary least-squares linear regression: y = slope * x + intercept.
///
/// Returns `None` if slices differ in length, have fewer than 2 points,
/// or x has zero variance.
pub fn linear_regression(x: &[f64], y: &[f64]) -> Option<LinearFit> {
    let n = x.len();
    if n < 2 || n != y.len() {
        return None;
    }
    let nf = n as f64;
    let sum_x: f64 = x.iter().sum();
    let sum_y: f64 = y.iter().sum();
    let sum_xy: f64 = x.iter().zip(y).map(|(xi, yi)| xi * yi).sum();
    let sum_xx: f64 = x.iter().map(|xi| xi * xi).sum();

    let denom = nf * sum_xx - sum_x * sum_x;
    if denom.abs() < f64::EPSILON {
        return None;
    }

    let slope = (nf * sum_xy - sum_x * sum_y) / denom;
    let intercept = (sum_y - slope * sum_x) / nf;

    let mean_y = sum_y / nf;
    let ss_tot: f64 = y.iter().map(|yi| (yi - mean_y).powi(2)).sum();
    let ss_res: f64 = x
        .iter()
        .zip(y)
        .map(|(xi, yi)| (yi - (slope * xi + intercept)).powi(2))
        .sum();
    let r_squared = if ss_tot.abs() < f64::EPSILON {
        1.0
    } else {
        1.0 - ss_res / ss_tot
    };

    Some(LinearFit {
        slope,
        intercept,
        r_squared,
    })
}

/// Value at Risk from P&L samples (negative = loss).
///
/// Returns the positive loss magnitude at the given confidence level.
/// E.g. `confidence = 0.95` returns the 5th percentile loss magnitude.
/// Returns `None` if samples is empty.
pub fn var(samples: &[f64], confidence: f64) -> Option<f64> {
    let p = (1.0 - confidence) * 100.0;
    percentile(samples, p).map(|v| -v)
}

/// Conditional Value at Risk (Expected Shortfall).
///
/// Average of all P&L samples at or below the VaR threshold.
/// Returns the positive loss magnitude.
/// Returns `None` if no samples fall in the tail.
pub fn cvar(samples: &[f64], confidence: f64) -> Option<f64> {
    let var_val = var(samples, confidence)?;
    let threshold = -var_val;
    let tail: Vec<f64> = samples.iter().copied().filter(|&x| x <= threshold).collect();
    if tail.is_empty() {
        return Some(var_val);
    }
    let mean = tail.iter().sum::<f64>() / tail.len() as f64;
    Some(-mean)
}

/// Maximum peak-to-trough drawdown as a fraction in [0, 1].
pub fn max_drawdown(path: &[f64]) -> f64 {
    if path.len() < 2 {
        return 0.0;
    }
    let mut peak = path[0];
    let mut max_dd = 0.0f64;
    for &price in &path[1..] {
        if price > peak {
            peak = price;
        }
        let dd = (peak - price) / peak;
        max_dd = max_dd.max(dd);
    }
    max_dd
}

/// Compute max drawdown for each path.
pub fn max_drawdown_distribution(paths: &[Vec<f64>]) -> Vec<f64> {
    paths.iter().map(|p| max_drawdown(p)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expected_value_basic() {
        assert!((expected_value(&[1.0, 2.0, 3.0, 4.0, 5.0]).unwrap() - 3.0).abs() < 1e-10);
    }

    #[test]
    fn expected_value_empty() {
        assert!(expected_value(&[]).is_none());
    }

    #[test]
    fn variance_basic() {
        // Var([1,2,3,4,5]) = 2.0
        assert!((variance(&[1.0, 2.0, 3.0, 4.0, 5.0]).unwrap() - 2.0).abs() < 1e-10);
    }

    #[test]
    fn variance_constant() {
        assert!((variance(&[7.0, 7.0, 7.0]).unwrap()).abs() < 1e-10);
    }

    #[test]
    fn variance_empty() {
        assert!(variance(&[]).is_none());
    }

    #[test]
    fn linear_regression_perfect_fit() {
        let x = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        let y = vec![2.0, 4.0, 6.0, 8.0, 10.0]; // y = 2x
        let fit = linear_regression(&x, &y).unwrap();
        assert!((fit.slope - 2.0).abs() < 1e-10);
        assert!(fit.intercept.abs() < 1e-10);
        assert!((fit.r_squared - 1.0).abs() < 1e-10);
    }

    #[test]
    fn linear_regression_with_intercept() {
        let x = vec![0.0, 1.0, 2.0, 3.0];
        let y = vec![5.0, 7.0, 9.0, 11.0]; // y = 2x + 5
        let fit = linear_regression(&x, &y).unwrap();
        assert!((fit.slope - 2.0).abs() < 1e-10);
        assert!((fit.intercept - 5.0).abs() < 1e-10);
        assert!((fit.r_squared - 1.0).abs() < 1e-10);
    }

    #[test]
    fn linear_regression_noisy() {
        let x = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        let y = vec![2.1, 3.9, 6.2, 7.8, 10.1];
        let fit = linear_regression(&x, &y).unwrap();
        assert!(fit.r_squared > 0.99);
        assert!((fit.slope - 2.0).abs() < 0.15);
    }

    #[test]
    fn linear_regression_edge_cases() {
        assert!(linear_regression(&[1.0], &[2.0]).is_none()); // too few points
        assert!(linear_regression(&[1.0, 2.0], &[3.0]).is_none()); // length mismatch
        assert!(linear_regression(&[5.0, 5.0, 5.0], &[1.0, 2.0, 3.0]).is_none()); // zero x variance
    }

    #[test]
    fn var_basic() {
        // 100 samples: -99, -98, ..., -1, 0
        let samples: Vec<f64> = (-99..=0).map(|x| x as f64).collect();
        let v = var(&samples, 0.95).unwrap();
        // 5th percentile of [-99..0] should be around 94.05
        assert!(v > 90.0 && v < 99.0, "VaR = {v}");
    }

    #[test]
    fn cvar_gte_var() {
        let samples: Vec<f64> = (-100..=50).map(|x| x as f64).collect();
        let v = var(&samples, 0.95).unwrap();
        let cv = cvar(&samples, 0.95).unwrap();
        assert!(cv >= v, "CVaR {cv} should be >= VaR {v}");
    }

    #[test]
    fn max_drawdown_no_drawdown() {
        let path = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        assert_eq!(max_drawdown(&path), 0.0);
    }

    #[test]
    fn max_drawdown_known() {
        let path = vec![100.0, 120.0, 80.0, 90.0, 60.0];
        let dd = max_drawdown(&path);
        // Peak 120, trough 60 → dd = 60/120 = 0.5
        assert!((dd - 0.5).abs() < 1e-10);
    }

    #[test]
    fn max_drawdown_single() {
        assert_eq!(max_drawdown(&[100.0]), 0.0);
        assert_eq!(max_drawdown(&[]), 0.0);
    }

    #[test]
    fn max_drawdown_distribution_works() {
        let paths = vec![
            vec![100.0, 90.0, 80.0],  // dd = 20/100 = 0.2
            vec![100.0, 120.0, 60.0], // dd = 60/120 = 0.5
        ];
        let dds = max_drawdown_distribution(&paths);
        assert_eq!(dds.len(), 2);
        assert!((dds[0] - 0.2).abs() < 1e-10);
        assert!((dds[1] - 0.5).abs() < 1e-10);
    }
}
