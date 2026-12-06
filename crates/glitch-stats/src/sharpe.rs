//! Report-only Sharpe diagnostics for net returns at a common observation frequency.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)]

/// Sample Sharpe with Bessel-corrected standard deviation, and standardized
/// central moments with divisor T (kurtosis includes the Gaussian baseline of 3).
pub struct SharpeSample {
    sharpe: f64,
    periods: u32,
    skewness: f64,
    kurtosis: f64,
}

impl SharpeSample {
    pub fn new(periods: u32, sharpe: f64, skewness: f64, kurtosis: f64) -> Option<Self> {
        let sample = Self {
            periods,
            sharpe,
            skewness,
            kurtosis,
        };
        let variance = sample.variance_factor();
        (periods >= 4
            && sharpe.is_finite()
            && skewness.is_finite()
            && kurtosis >= 1.0
            && variance.is_finite()
            && variance > 0.0)
            .then_some(sample)
    }

    pub fn from_returns(returns: &[f64]) -> Option<Self> {
        let periods = u32::try_from(returns.len()).ok()?;
        let (mean, sum_squares) = centered(returns)?;
        let n = f64::from(periods);
        let population_sd = (sum_squares / n).sqrt();
        let (third, fourth) = returns
            .iter()
            .map(|value| {
                let z = (value - mean) / population_sd;
                (z.powi(3), z.powi(4))
            })
            .fold((0.0, 0.0), |(third, fourth), (cube, fourth_power)| {
                (third + cube, fourth + fourth_power)
            });
        Self::new(
            periods,
            mean / (sum_squares / (n - 1.0)).sqrt(),
            third / n,
            fourth / n,
        )
    }

    pub fn sharpe(&self) -> f64 {
        self.sharpe
    }

    fn variance_factor(&self) -> f64 {
        1.0 - self.skewness * self.sharpe + (self.kurtosis - 1.0) * self.sharpe.powi(2) / 4.0
    }

    /// Bailey and López de Prado (2012), Eq. 11.
    pub fn psr(&self, benchmark: f64) -> Option<f64> {
        benchmark.is_finite().then(|| {
            normal_cdf(
                (self.sharpe - benchmark) * f64::from(self.periods - 1).sqrt()
                    / self.variance_factor().sqrt(),
            )
        })
    }

    /// IID mean-return t statistic with a zero null.
    pub fn t_statistic(&self) -> f64 {
        self.sharpe * f64::from(self.periods).sqrt()
    }
}

/// Bailey and López de Prado (2014), Eqs. 1–2. The single-trial null is
/// zero. Interpolate up to two trials to avoid the asymptotic formula's
/// singularity at one when using a fractional effective count.
pub fn deflation_benchmark(sharpe_variance: f64, trials: f64) -> Option<f64> {
    if !sharpe_variance.is_finite() || sharpe_variance < 0.0 || !trials.is_finite() || trials < 1.0
    {
        return None;
    }
    let gamma = std::f64::consts::EULER_GAMMA;
    let n = trials.max(2.0);
    let extreme = (1.0 - gamma) * normal_quantile(1.0 - 1.0 / n)
        + gamma * normal_quantile(1.0 - (-1.0_f64).exp() / n);
    Some(sharpe_variance.sqrt() * extreme * (trials - 1.0).min(1.0))
}

/// Bailey and López de Prado (2014), Eqs. 8–9, with negative average
/// correlations floored at zero. Series must cover the same ordered days.
/// Sum the unit-norm centered rows before taking the squared norm, which
/// gives the sum of all pairwise correlations in O(trials × days).
pub fn effective_trial_count(returns: &[&[f64]]) -> Option<f64> {
    let n = f64::from(u32::try_from(returns.len()).ok()?);
    let mut totals = vec![0.0; returns.first()?.len()];
    for series in returns {
        if series.len() != totals.len() {
            return None;
        }
        let (mean, sum_squares) = centered(series)?;
        let norm = sum_squares.sqrt();
        for (total, value) in totals.iter_mut().zip(*series) {
            *total += (value - mean) / norm;
        }
    }
    let off_diagonal = totals.iter().map(|total| total.powi(2)).sum::<f64>() - n;
    let average = if n > 1.0 {
        off_diagonal / (n * (n - 1.0))
    } else {
        0.0
    };
    let effective = n - (n - 1.0) * average.clamp(0.0, 1.0);
    // Cancel roundoff at the identical-series endpoint.
    Some(if effective - 1.0 <= 8.0 * f64::EPSILON * n {
        1.0
    } else {
        effective
    })
}

fn centered(values: &[f64]) -> Option<(f64, f64)> {
    let first = values.first()?;
    if !values.iter().any(|value| (value - first).abs() > 0.0) {
        return None;
    }
    let count = u32::try_from(values.len()).ok()?;
    let mean = values.iter().sum::<f64>() / f64::from(count);
    let sum_squares = values
        .iter()
        .map(|value| (value - mean).powi(2))
        .sum::<f64>();
    (sum_squares.is_finite() && sum_squares > 0.0).then_some((mean, sum_squares))
}

fn normal_quantile(probability: f64) -> f64 {
    let (mut low, mut high) = (0.0, 9.0);
    for _ in 0..55 {
        let midpoint = f64::midpoint(low, high);
        if normal_cdf(midpoint) < probability {
            low = midpoint;
        } else {
            high = midpoint;
        }
    }
    f64::midpoint(low, high)
}

fn normal_cdf(value: f64) -> f64 {
    let x = value.abs();
    if x >= 9.0 {
        return f64::from(value.is_sign_positive());
    }
    // Expand the integral of the normal density about its upper endpoint:
    // Phi(x) - 1/2 = phi(x) * (x + x³/3 + x⁵/(3*5) + …).
    let mut term = x;
    let mut sum = term;
    for denominator in (3..=401).step_by(2) {
        term *= x * x / f64::from(denominator);
        sum += term;
    }
    let area = sum * (-0.5 * x * x).exp() / (2.0 * std::f64::consts::PI).sqrt();
    (0.5 + area.copysign(value)).clamp(0.0, 1.0)
}
