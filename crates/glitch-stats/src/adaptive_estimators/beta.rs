use serde::{Deserialize, Serialize};

use super::{Error, finite};
use crate::adaptive_replay::Learner;
use crate::calibration::open_probability;

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BetaConfig {
    pub alpha: f64,
    pub beta: f64,
    pub discount: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiscountedBeta {
    config: BetaConfig,
    successes: f64,
    failures: f64,
}

impl DiscountedBeta {
    pub fn new(config: BetaConfig) -> Result<Self, Error> {
        if !config.alpha.is_finite()
            || config.alpha <= 0.0
            || !config.beta.is_finite()
            || config.beta <= 0.0
            || !(0.0 < config.discount && config.discount <= 1.0)
            || !(config.alpha + config.beta).is_finite()
        {
            return Err(Error::InvalidConfig);
        }
        Ok(Self {
            config,
            successes: 0.0,
            failures: 0.0,
        })
    }

    pub fn shapes(&self) -> (f64, f64) {
        (
            self.config.alpha + self.successes,
            self.config.beta + self.failures,
        )
    }

    pub fn lower_bound(&self, tail: f64) -> Result<f64, Error> {
        if !(0.0 < tail && tail < 1.0) {
            return Err(Error::InvalidTail);
        }
        let (alpha, beta) = self.shapes();
        let log_normalization = log_beta(alpha, beta)?;
        let mut low = 0.0;
        let mut high = 1.0;
        loop {
            let middle = f64::midpoint(low, high);
            if middle == low || middle == high {
                return Ok(low);
            }
            if beta_cdf(middle, alpha, beta, log_normalization)? <= tail {
                low = middle;
            } else {
                high = middle;
            }
        }
    }
}

impl Learner<(), bool> for DiscountedBeta {
    type Prediction = f64;
    type Error = Error;

    fn predict(&self, _: &()) -> Result<f64, Error> {
        let (alpha, beta) = self.shapes();
        Ok(open_probability(alpha / (alpha + beta)))
    }

    fn update(&mut self, _: &(), outcome: &bool) -> Result<(), Error> {
        let successes = self
            .config
            .discount
            .mul_add(self.successes, f64::from(*outcome));
        let failures = self
            .config
            .discount
            .mul_add(self.failures, f64::from(!outcome));
        finite((self.config.alpha + successes) + (self.config.beta + failures))?;
        self.successes = successes;
        self.failures = failures;
        Ok(())
    }
}

fn log_beta(mut a: f64, mut b: f64) -> Result<f64, Error> {
    let mut shift = 0.0;
    while a < 16.0 {
        shift += (a + b).ln() - a.ln();
        a += 1.0;
    }
    while b < 16.0 {
        shift += (a + b).ln() - b.ln();
        b += 1.0;
    }
    let sum = a + b;
    let (a, b) = (a.max(b), a.min(b));
    finite(
        shift - (a - 0.5) * (b / a).ln_1p() + (b - 0.5) * (b / sum).ln() + 0.918_938_533_204_672_7
            - 0.5 * sum.ln()
            + stirling_remainder(a)
            + stirling_remainder(b)
            - stirling_remainder(sum),
    )
}

fn stirling_remainder(x: f64) -> f64 {
    let inverse = x.recip();
    let square = inverse * inverse;
    inverse
        * (1.0 / 12.0
            + square
                * (-1.0 / 360.0
                    + square * (1.0 / 1260.0 + square * (-1.0 / 1680.0 + square / 1188.0))))
}

fn beta_cdf(x: f64, a: f64, b: f64, normalization: f64) -> Result<f64, Error> {
    let log_front = a * x.ln() + b * (-x).ln_1p() - normalization;
    let (fraction, shape, reflected) = if x <= (a + 1.0) / (a + b + 2.0) {
        (beta_fraction(x, a, b)?, a, false)
    } else {
        (beta_fraction(1.0 - x, b, a)?, b, true)
    };
    let log_tail = log_front + fraction.ln() - shape.ln();
    if log_tail.is_nan() || log_tail > 0.0 {
        return Err(Error::Numerical);
    }
    if reflected {
        Ok(-log_tail.exp_m1())
    } else {
        Ok(log_tail.exp())
    }
}

fn beta_fraction(x: f64, a: f64, b: f64) -> Result<f64, Error> {
    let mut numerator = 1.0;
    let mut denominator = away_from_zero(1.0 - ((a + b) / (a + 1.0)) * x).recip();
    let mut fraction = denominator;
    for iteration in 1..=512 {
        let m = f64::from(iteration);
        let twice = 2.0 * m;
        let even = (m / (a + twice)) * ((b - m) / (a + twice - 1.0)) * x;
        let odd = -((a + m) / (a + twice)) * ((a + b + m) / (a + twice + 1.0)) * x;
        for term in [even, odd] {
            denominator = away_from_zero(1.0 + term * denominator).recip();
            numerator = away_from_zero(1.0 + term / numerator);
            fraction *= denominator * numerator;
        }
        if (denominator * numerator - 1.0).abs() <= 8.0 * f64::EPSILON {
            return finite(fraction);
        }
    }
    Err(Error::Numerical)
}

fn away_from_zero(value: f64) -> f64 {
    if value.abs() < 1e-300 {
        1e-300_f64.copysign(value)
    } else {
        value
    }
}
