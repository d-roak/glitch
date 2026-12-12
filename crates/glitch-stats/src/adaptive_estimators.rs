#![allow(clippy::disallowed_types, clippy::float_arithmetic)]

mod beta;

pub use beta::{BetaConfig, DiscountedBeta};
use serde::{Deserialize, Serialize};

use crate::adaptive_replay::Learner;
use crate::calibration::{logistic_residual, open_probability, sigmoid};

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("invalid estimator parameters")]
    InvalidConfig,
    #[error("features must match the declared coefficient dimension")]
    FeatureDimension,
    #[error("features and observations must be finite")]
    NonfiniteInput,
    #[error("the tail probability must lie strictly between zero and one")]
    InvalidTail,
    #[error("the estimator result could not be computed with finite precision")]
    Numerical,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GaussianForecast {
    pub mean: f64,
    pub variance: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LocalLevelConfig {
    pub mean: f64,
    pub variance: f64,
    pub process_variance: f64,
    pub measurement_variance: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LocalLevel {
    state: LocalLevelConfig,
}

impl LocalLevel {
    pub fn new(config: LocalLevelConfig) -> Result<Self, Error> {
        validate_variances(
            config.variance,
            config.process_variance,
            config.measurement_variance,
        )?;
        if !config.mean.is_finite() {
            return Err(Error::InvalidConfig);
        }
        Ok(Self { state: config })
    }

    pub fn mean(&self) -> f64 {
        self.state.mean
    }

    pub fn variance(&self) -> f64 {
        self.state.variance
    }
}

impl Learner<(), f64> for LocalLevel {
    type Prediction = GaussianForecast;
    type Error = Error;

    fn predict(&self, _: &()) -> Result<Self::Prediction, Error> {
        Ok(GaussianForecast {
            mean: self.state.mean,
            variance: finite(
                self.state.variance + self.state.process_variance + self.state.measurement_variance,
            )?,
        })
    }

    fn update(&mut self, _: &(), outcome: &f64) -> Result<(), Error> {
        validate_input(*outcome)?;
        let forecast = self.predict(&())?;
        let prior = self.state.variance + self.state.process_variance;
        let gain = prior / forecast.variance;
        let retained = self.state.measurement_variance / forecast.variance;
        let mean = finite(gain.mul_add(*outcome, retained * forecast.mean))?;
        let variance =
            finite(retained.powi(2) * prior + gain.powi(2) * self.state.measurement_variance)?;
        self.state.mean = mean;
        self.state.variance = variance;
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OnlineLogisticConfig {
    pub weights: Vec<f64>,
    pub step: f64,
    pub l2: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OnlineLogistic {
    config: OnlineLogisticConfig,
}

impl OnlineLogistic {
    pub fn new(config: OnlineLogisticConfig) -> Result<Self, Error> {
        if config.weights.is_empty()
            || !config.weights.iter().all(|weight| weight.is_finite())
            || !config.step.is_finite()
            || config.step <= 0.0
            || !config.l2.is_finite()
            || config.l2 < 0.0
            || config.step * config.l2 > 1.0
        {
            return Err(Error::InvalidConfig);
        }
        Ok(Self { config })
    }

    fn score(&self, feature: &[f64]) -> Result<f64, Error> {
        validate_feature(feature, self.config.weights.len())?;
        finite(dot(&self.config.weights, feature))
    }
}

impl Learner<Vec<f64>, bool> for OnlineLogistic {
    type Prediction = f64;
    type Error = Error;

    fn predict(&self, feature: &Vec<f64>) -> Result<f64, Error> {
        Ok(open_probability(sigmoid(self.score(feature)?)))
    }

    fn update(&mut self, feature: &Vec<f64>, outcome: &bool) -> Result<(), Error> {
        let residual = logistic_residual(self.score(feature)?, *outcome);
        let retained = 1.0 - self.config.step * self.config.l2;
        self.config.weights = self
            .config
            .weights
            .iter()
            .zip(feature)
            .map(|(&weight, &value)| {
                finite((-self.config.step * residual).mul_add(value, retained * weight))
            })
            .collect::<Result<_, _>>()?;
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TvpConfig {
    pub coefficients: Vec<f64>,
    pub variance: f64,
    pub process_variance: f64,
    pub measurement_variance: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TvpRegression {
    coefficients: Vec<f64>,
    covariance: Vec<Vec<f64>>,
    process_variance: f64,
    measurement_variance: f64,
}

impl TvpRegression {
    pub fn new(config: TvpConfig) -> Result<Self, Error> {
        let dimension = config.coefficients.len();
        validate_variances(
            config.variance,
            config.process_variance,
            config.measurement_variance,
        )?;
        if dimension == 0 || !config.coefficients.iter().all(|value| value.is_finite()) {
            return Err(Error::InvalidConfig);
        }
        Ok(Self {
            coefficients: config.coefficients,
            covariance: (0..dimension)
                .map(|row| {
                    (0..dimension)
                        .map(|column| if row == column { config.variance } else { 0.0 })
                        .collect()
                })
                .collect(),
            process_variance: config.process_variance,
            measurement_variance: config.measurement_variance,
        })
    }

    fn prior_covariance(&self) -> Vec<Vec<f64>> {
        self.covariance
            .iter()
            .enumerate()
            .map(|(i, row)| {
                row.iter()
                    .enumerate()
                    .map(|(j, &value)| {
                        if i == j {
                            value + self.process_variance
                        } else {
                            value
                        }
                    })
                    .collect()
            })
            .collect()
    }

    fn forecast(
        &self,
        feature: &[f64],
        cross_covariance: &[f64],
    ) -> Result<GaussianForecast, Error> {
        let variance = finite(dot(feature, cross_covariance) + self.measurement_variance)?;
        if variance < self.measurement_variance {
            return Err(Error::Numerical);
        }
        Ok(GaussianForecast {
            mean: finite(dot(feature, &self.coefficients))?,
            variance,
        })
    }
}

impl Learner<Vec<f64>, f64> for TvpRegression {
    type Prediction = GaussianForecast;
    type Error = Error;

    fn predict(&self, feature: &Vec<f64>) -> Result<GaussianForecast, Error> {
        validate_feature(feature, self.coefficients.len())?;
        let cross_covariance: Vec<_> = self
            .covariance
            .iter()
            .zip(feature)
            .map(|(row, value)| self.process_variance.mul_add(*value, dot(row, feature)))
            .collect();
        self.forecast(feature, &cross_covariance)
    }

    fn update(&mut self, feature: &Vec<f64>, outcome: &f64) -> Result<(), Error> {
        validate_feature(feature, self.coefficients.len())?;
        validate_input(*outcome)?;
        let prior = self.prior_covariance();
        let cross_covariance: Vec<_> = prior.iter().map(|row| dot(row, feature)).collect();
        let forecast = self.forecast(feature, &cross_covariance)?;
        let gains: Vec<_> = cross_covariance
            .iter()
            .map(|value| value / forecast.variance)
            .collect();
        let coefficients = self
            .coefficients
            .iter()
            .zip(&gains)
            .map(|(&coefficient, &gain)| {
                finite(gain.mul_add(*outcome - forecast.mean, coefficient))
            })
            .collect::<Result<_, _>>()?;

        let retained: Vec<Vec<_>> = gains
            .iter()
            .enumerate()
            .map(|(i, &gain)| {
                feature
                    .iter()
                    .enumerate()
                    .map(|(j, &value)| (-gain).mul_add(value, f64::from(i == j)))
                    .collect()
            })
            .collect();
        let mut lower_triangle = Vec::with_capacity(prior.len());
        for (i, (retained_row, &gain)) in retained.iter().zip(&gains).enumerate() {
            let projected: Vec<_> = prior.iter().map(|row| dot(row, retained_row)).collect();
            let row = retained
                .iter()
                .zip(&gains)
                .take(i + 1)
                .map(|(other_row, &other_gain)| {
                    finite(
                        other_gain
                            .mul_add(gain * self.measurement_variance, dot(other_row, &projected)),
                    )
                })
                .collect::<Result<Vec<_>, _>>()?;
            if row.last().is_some_and(|&diagonal| diagonal < 0.0) {
                return Err(Error::Numerical);
            }
            lower_triangle.push(row);
        }
        let mut covariance = lower_triangle.clone();
        for (i, row) in lower_triangle.iter().enumerate() {
            for (column, &entry) in covariance.iter_mut().zip(row).take(i) {
                column.push(entry);
            }
        }
        self.coefficients = coefficients;
        self.covariance = covariance;
        Ok(())
    }
}

fn dot(left: &[f64], right: &[f64]) -> f64 {
    left.iter()
        .zip(right)
        .fold(0.0, |sum, (&a, &b)| a.mul_add(b, sum))
}

fn finite(value: f64) -> Result<f64, Error> {
    if !value.is_finite() {
        return Err(Error::Numerical);
    }
    Ok(value)
}

fn validate_input(value: f64) -> Result<(), Error> {
    if !value.is_finite() {
        return Err(Error::NonfiniteInput);
    }
    Ok(())
}

fn validate_feature(feature: &[f64], dimension: usize) -> Result<(), Error> {
    if feature.len() != dimension {
        return Err(Error::FeatureDimension);
    }
    feature.iter().try_for_each(|&value| validate_input(value))
}

fn validate_variances(variance: f64, process: f64, measurement: f64) -> Result<(), Error> {
    if !variance.is_finite()
        || variance < 0.0
        || !process.is_finite()
        || process < 0.0
        || !measurement.is_finite()
        || measurement <= 0.0
    {
        return Err(Error::InvalidConfig);
    }
    Ok(())
}
