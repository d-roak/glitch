use rand::rngs::StdRng;
use rand::SeedableRng;
use rand_distr::StandardNormal;

use super::{GbmParams, Shock};
use rand::Rng;

/// Simulate GBM under multiple stress scenarios.
///
/// Each shock produces an independent set of paths using the same seed,
/// so differences are due to the shock, not RNG variation.
/// Returns `[scenario][path][step]`.
pub fn simulate_gbm_stressed(
    base: &GbmParams,
    shocks: &[Shock],
    dt: f64,
    steps: usize,
    n_paths: usize,
    seed: u64,
) -> Vec<Vec<Vec<f64>>> {
    shocks
        .iter()
        .map(|shock| {
            let mu = base.mu + shock.mu_shift;
            let sigma = base.sigma * shock.sigma_factor;
            simulate_gbm_inner(base.s0, mu, sigma, dt, steps, n_paths, seed)
        })
        .collect()
}

/// Simulate correlated GBM paths for multiple assets via Cholesky decomposition.
///
/// `corr` is a row-major correlation matrix (n x n where n = assets.len()).
/// Returns `[asset][path][step]`, or `None` if Cholesky decomposition fails.
pub fn simulate_correlated_gbm(
    assets: &[GbmParams],
    corr: &[Vec<f64>],
    dt: f64,
    steps: usize,
    n_paths: usize,
    seed: u64,
) -> Option<Vec<Vec<Vec<f64>>>> {
    let n = assets.len();
    let chol = cholesky(corr, n)?;
    let mut rng = StdRng::seed_from_u64(seed);

    // result[asset][path][step]
    let mut result: Vec<Vec<Vec<f64>>> = assets
        .iter()
        .map(|a| {
            (0..n_paths)
                .map(|_| {
                    let mut path = Vec::with_capacity(steps + 1);
                    path.push(a.s0);
                    path
                })
                .collect()
        })
        .collect();

    for path_idx in 0..n_paths {
        for _ in 0..steps {
            // Draw independent normals
            let z: Vec<f64> = (0..n).map(|_| rng.sample(StandardNormal)).collect();

            // Correlate via Cholesky: correlated = L * z
            let correlated: Vec<f64> = (0..n)
                .map(|i| (0..=i).map(|j| chol[i][j] * z[j]).sum())
                .collect();

            for (asset_idx, asset) in assets.iter().enumerate() {
                let prev = *result[asset_idx][path_idx].last().unwrap();
                let drift = (asset.mu - 0.5 * asset.sigma * asset.sigma) * dt;
                let diffusion = asset.sigma * dt.sqrt() * correlated[asset_idx];
                let price = prev * (drift + diffusion).exp();
                result[asset_idx][path_idx].push(price);
            }
        }
    }

    Some(result)
}

/// Cholesky decomposition of a symmetric positive-definite matrix.
/// Returns the lower-triangular matrix L such that corr = L * L^T.
fn cholesky(matrix: &[Vec<f64>], n: usize) -> Option<Vec<Vec<f64>>> {
    let mut l = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..=i {
            let sum: f64 = (0..j).map(|k| l[i][k] * l[j][k]).sum();
            if i == j {
                let diag = matrix[i][i] - sum;
                if diag <= 0.0 {
                    return None;
                }
                l[i][j] = diag.sqrt();
            } else {
                l[i][j] = (matrix[i][j] - sum) / l[j][j];
            }
        }
    }
    Some(l)
}

fn simulate_gbm_inner(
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cholesky_identity() {
        let identity = vec![vec![1.0, 0.0], vec![0.0, 1.0]];
        let l = cholesky(&identity, 2).unwrap();
        assert!((l[0][0] - 1.0).abs() < 1e-10);
        assert!((l[1][1] - 1.0).abs() < 1e-10);
        assert!((l[1][0]).abs() < 1e-10);
    }

    #[test]
    fn cholesky_correlated() {
        let corr = vec![vec![1.0, 0.8], vec![0.8, 1.0]];
        let l = cholesky(&corr, 2).unwrap();
        // Verify L * L^T ≈ corr
        for i in 0..2 {
            for j in 0..2 {
                let reconstructed: f64 = (0..2).map(|k| l[i][k] * l[j][k]).sum();
                assert!(
                    (reconstructed - corr[i][j]).abs() < 1e-10,
                    "mismatch at [{i}][{j}]"
                );
            }
        }
    }

    #[test]
    fn cholesky_not_positive_definite() {
        let bad = vec![vec![1.0, 2.0], vec![2.0, 1.0]];
        assert!(cholesky(&bad, 2).is_none());
    }

    #[test]
    fn stressed_gbm_shape() {
        let base = GbmParams {
            s0: 100.0,
            mu: 0.05,
            sigma: 0.2,
        };
        let shocks = vec![
            Shock {
                mu_shift: -0.1,
                sigma_factor: 1.5,
            },
            Shock {
                mu_shift: 0.0,
                sigma_factor: 2.0,
            },
        ];
        let result = simulate_gbm_stressed(&base, &shocks, 1.0 / 252.0, 20, 5, 42);
        assert_eq!(result.len(), 2);
        for scenario in &result {
            assert_eq!(scenario.len(), 5);
            for path in scenario {
                assert_eq!(path.len(), 21);
                assert_eq!(path[0], 100.0);
            }
        }
    }

    #[test]
    fn stressed_gbm_same_seed_different_params() {
        let base = GbmParams {
            s0: 100.0,
            mu: 0.05,
            sigma: 0.2,
        };
        let shocks = vec![
            Shock {
                mu_shift: 0.0,
                sigma_factor: 1.0,
            },
            Shock {
                mu_shift: -0.2,
                sigma_factor: 2.0,
            },
        ];
        let result = simulate_gbm_stressed(&base, &shocks, 1.0 / 252.0, 10, 3, 42);
        // Same seed but different params → different paths
        assert_ne!(result[0], result[1]);
    }

    #[test]
    fn correlated_gbm_uncorrelated() {
        let assets = vec![
            GbmParams {
                s0: 100.0,
                mu: 0.05,
                sigma: 0.2,
            },
            GbmParams {
                s0: 50.0,
                mu: 0.03,
                sigma: 0.15,
            },
        ];
        let corr = vec![vec![1.0, 0.0], vec![0.0, 1.0]];
        let result =
            simulate_correlated_gbm(&assets, &corr, 1.0 / 252.0, 30, 10, 42).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].len(), 10);
        assert_eq!(result[0][0].len(), 31);
        assert_eq!(result[0][0][0], 100.0);
        assert_eq!(result[1][0][0], 50.0);
    }

    #[test]
    fn correlated_gbm_prices_positive() {
        let assets = vec![
            GbmParams {
                s0: 100.0,
                mu: 0.05,
                sigma: 0.3,
            },
            GbmParams {
                s0: 200.0,
                mu: 0.08,
                sigma: 0.25,
            },
        ];
        let corr = vec![vec![1.0, 0.7], vec![0.7, 1.0]];
        let result =
            simulate_correlated_gbm(&assets, &corr, 1.0 / 252.0, 100, 50, 7).unwrap();
        for asset_paths in &result {
            for path in asset_paths {
                for &price in path {
                    assert!(price > 0.0);
                }
            }
        }
    }

    #[test]
    fn correlated_gbm_bad_corr() {
        let assets = vec![
            GbmParams {
                s0: 100.0,
                mu: 0.05,
                sigma: 0.2,
            },
            GbmParams {
                s0: 50.0,
                mu: 0.03,
                sigma: 0.15,
            },
        ];
        let bad_corr = vec![vec![1.0, 2.0], vec![2.0, 1.0]];
        assert!(simulate_correlated_gbm(&assets, &bad_corr, 1.0 / 252.0, 10, 5, 42).is_none());
    }
}
