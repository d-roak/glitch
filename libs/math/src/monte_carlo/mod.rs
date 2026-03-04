mod estimators;
mod sampling;
mod scenarios;

pub use estimators::{
    cvar, expected_value, linear_regression, max_drawdown, max_drawdown_distribution, var,
    variance, LinearFit,
};
pub use sampling::{bootstrap_returns, percentile, simulate_gbm};
pub use scenarios::{simulate_correlated_gbm, simulate_gbm_stressed};

pub struct GbmParams {
    pub s0: f64,
    pub mu: f64,
    pub sigma: f64,
}

pub struct Shock {
    pub mu_shift: f64,
    pub sigma_factor: f64,
}
