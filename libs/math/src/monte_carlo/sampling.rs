use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use rand_distr::StandardNormal;

/// Simulate Geometric Brownian Motion paths using exact log-normal steps.
///
/// Returns `n_paths` price paths, each with `steps + 1` points (including s0).
pub fn simulate_gbm(
    s0: f64,
    mu: f64,
    sigma: f64,
    dt: f64,
    steps: usize,
    n_paths: usize,
    seed: u64,
) -> Vec<Vec<f64>> {
    let mut rng = StdRng::seed_from_u64(seed);
    let drift = (mu - 0.5 * sigma * sigma) * dt;
    let diffusion = sigma * dt.sqrt();

    (0..n_paths)
        .map(|_| {
            let mut path = Vec::with_capacity(steps + 1);
            path.push(s0);
            let mut price = s0;
            for _ in 0..steps {
                let z: f64 = rng.sample(StandardNormal);
                price *= (drift + diffusion * z).exp();
                path.push(price);
            }
            path
        })
        .collect()
}

/// Build cumulative return paths by sampling historical returns with replacement.
///
/// Each path starts at 1.0 and has `path_len + 1` points.
/// Returns `None` if `returns` is empty.
pub fn bootstrap_returns(
    returns: &[f64],
    n_paths: usize,
    path_len: usize,
    seed: u64,
) -> Option<Vec<Vec<f64>>> {
    if returns.is_empty() {
        return None;
    }
    let mut rng = StdRng::seed_from_u64(seed);
    let n = returns.len();

    Some(
        (0..n_paths)
            .map(|_| {
                let mut path = Vec::with_capacity(path_len + 1);
                path.push(1.0);
                let mut cumulative = 1.0;
                for _ in 0..path_len {
                    let idx = rng.random_range(0..n);
                    cumulative *= 1.0 + returns[idx];
                    path.push(cumulative);
                }
                path
            })
            .collect(),
    )
}

/// Compute the p-th percentile of `samples` using linear interpolation.
///
/// `p` must be in [0, 100]. Returns `None` if `samples` is empty or `p` is out of range.
pub fn percentile(samples: &[f64], p: f64) -> Option<f64> {
    if samples.is_empty() || !(0.0..=100.0).contains(&p) {
        return None;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());

    let n = sorted.len();
    if n == 1 {
        return Some(sorted[0]);
    }

    let rank = p / 100.0 * (n - 1) as f64;
    let lo = rank.floor() as usize;
    let hi = lo + 1;
    let frac = rank - lo as f64;

    if hi >= n {
        Some(sorted[n - 1])
    } else {
        Some(sorted[lo] + frac * (sorted[hi] - sorted[lo]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gbm_deterministic() {
        let paths_a = simulate_gbm(100.0, 0.05, 0.2, 1.0 / 252.0, 10, 3, 42);
        let paths_b = simulate_gbm(100.0, 0.05, 0.2, 1.0 / 252.0, 10, 3, 42);
        assert_eq!(paths_a, paths_b);
    }

    #[test]
    fn gbm_shape() {
        let paths = simulate_gbm(100.0, 0.05, 0.2, 1.0 / 252.0, 50, 10, 1);
        assert_eq!(paths.len(), 10);
        for p in &paths {
            assert_eq!(p.len(), 51);
            assert_eq!(p[0], 100.0);
        }
    }

    #[test]
    fn gbm_prices_positive() {
        let paths = simulate_gbm(100.0, 0.05, 0.2, 1.0 / 252.0, 252, 100, 7);
        for path in &paths {
            for &price in path {
                assert!(price > 0.0);
            }
        }
    }

    #[test]
    fn bootstrap_empty_returns_none() {
        assert!(bootstrap_returns(&[], 10, 20, 0).is_none());
    }

    #[test]
    fn bootstrap_shape() {
        let returns = vec![0.01, -0.005, 0.002, 0.003, -0.001];
        let paths = bootstrap_returns(&returns, 5, 20, 42).unwrap();
        assert_eq!(paths.len(), 5);
        for p in &paths {
            assert_eq!(p.len(), 21);
            assert_eq!(p[0], 1.0);
        }
    }

    #[test]
    fn bootstrap_deterministic() {
        let returns = vec![0.01, -0.005, 0.002];
        let a = bootstrap_returns(&returns, 5, 20, 42).unwrap();
        let b = bootstrap_returns(&returns, 5, 20, 42).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn percentile_basic() {
        let data = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        assert_eq!(percentile(&data, 0.0), Some(1.0));
        assert_eq!(percentile(&data, 100.0), Some(5.0));
        assert_eq!(percentile(&data, 50.0), Some(3.0));
    }

    #[test]
    fn percentile_interpolation() {
        let data = vec![10.0, 20.0, 30.0, 40.0];
        let p25 = percentile(&data, 25.0).unwrap();
        assert!((p25 - 17.5).abs() < 1e-10);
    }

    #[test]
    fn percentile_edge_cases() {
        assert!(percentile(&[], 50.0).is_none());
        assert!(percentile(&[1.0], 50.0).is_some());
        assert!(percentile(&[1.0, 2.0], -1.0).is_none());
        assert!(percentile(&[1.0, 2.0], 101.0).is_none());
    }
}
