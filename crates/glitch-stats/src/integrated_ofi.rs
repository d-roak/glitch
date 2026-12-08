//! Past-only statistical projection of five-rank snapshot order flow.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)]

use std::{fmt::Display, str::FromStr};

use glitch_data::tick::order_flow::OrderFlow;

const RANKS: usize = 5;
const EIGEN_TOLERANCE: f64 = 1e-12;
const MAX_ROTATIONS: usize = 128;

type Vector = [f64; RANKS];
type Matrix = [Vector; RANKS];

#[derive(Debug, Clone, Copy)]
pub struct Observation<'a> {
    /// Decision time from the delayed replay row, in receipt-clock milliseconds.
    pub decision_ms: u64,
    pub flow: &'a OrderFlow<RANKS>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error(
        "training decisions must be strictly increasing and precede the evaluation boundary, and projection decisions must be at or after it"
    )]
    Chronology,
    #[error("at least two covered training windows are required")]
    InsufficientTraining,
    #[error("depth denominator must be positive")]
    InvalidDepth,
    #[error("OFI term cannot round-trip through statistical float or the result is out of range")]
    NumericRange,
    #[error("training covariance has no distinct leading component")]
    DegenerateCovariance,
    #[error("training covariance eigensolver did not converge")]
    NonConvergence,
}

#[derive(Debug, Clone, Copy)]
pub struct IntegratedOfi {
    evaluation_start_ms: u64,
    weights: Vector,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projection {
    /// Dimensionless dot product with the uncentered normalized OFI vector.
    pub value: f64,
    /// Snapshot features omit intervening book events.
    pub approximate: bool,
}

impl IntegratedOfi {
    /// Fit a single market's covered training windows from a frozen split.
    /// The caller supplies windows from the same delayed feature definition.
    /// The fit uses centered covariance, without standardizing each level.
    pub fn fit(training: &[Observation<'_>], evaluation_start_ms: u64) -> Result<Self, Error> {
        if training.len() < 2 {
            return Err(Error::InsufficientTraining);
        }
        if training
            .last()
            .is_some_and(|row| row.decision_ms >= evaluation_start_ms)
            || !training
                .iter()
                .zip(training.iter().skip(1))
                .all(|(earlier, later)| earlier.decision_ms < later.decision_ms)
        {
            return Err(Error::Chronology);
        }
        let rows = training
            .iter()
            .map(|row| normalized_levels(row.flow))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            evaluation_start_ms,
            weights: principal_weights(covariance(&rows)?)?,
        })
    }

    pub fn weights(&self) -> Vector {
        self.weights
    }

    /// Apply the frozen fit to a held-out delayed observation.
    pub fn project(&self, observation: Observation<'_>) -> Result<Projection, Error> {
        if observation.decision_ms < self.evaluation_start_ms {
            return Err(Error::Chronology);
        }
        let value: f64 = normalized_levels(observation.flow)?
            .into_iter()
            .zip(self.weights)
            .map(|(level, weight)| level * weight)
            .sum();
        if !value.is_finite() {
            return Err(Error::NumericRange);
        }
        Ok(Projection {
            value,
            approximate: observation.flow.approximate,
        })
    }
}

pub(crate) fn round_trip_float<T: Display + FromStr + PartialEq>(term: &T) -> Result<f64, Error> {
    let value: f64 = term.to_string().parse().map_err(|_| Error::NumericRange)?;
    if !value.is_finite() {
        return Err(Error::NumericRange);
    }
    let reconstructed = value
        .to_string()
        .parse::<T>()
        .map_err(|_| Error::NumericRange)?;
    if &reconstructed != term {
        return Err(Error::NumericRange);
    }
    Ok(value)
}

fn normalized_levels(flow: &OrderFlow<RANKS>) -> Result<Vector, Error> {
    if &flow.depth_denominator <= 0i64 {
        return Err(Error::InvalidDepth);
    }
    let depth = round_trip_float(&flow.depth_denominator)?;
    let mut levels = [0.0; RANKS];
    for (level, numerator) in levels.iter_mut().zip(&flow.normalized_numerators) {
        let term = round_trip_float(numerator)?;
        *level = term / depth;
        if !level.is_finite() || (*level == 0.0 && term != 0.0) {
            return Err(Error::NumericRange);
        }
    }
    Ok(levels)
}

#[allow(clippy::indexing_slicing)] // All rank indices come from the fixed matrix dimensions.
fn covariance(rows: &[Vector]) -> Result<Matrix, Error> {
    // A common scale keeps products in range and preserves the eigenvectors.
    let scale = rows
        .iter()
        .flatten()
        .map(|value| value.abs())
        .fold(0.0, f64::max);
    if scale == 0.0 {
        return Err(Error::DegenerateCovariance);
    }
    let base = rows
        .first()
        .ok_or(Error::InsufficientTraining)?
        .map(|value| value / scale);
    // Subtract a reference before averaging so constant levels stay exactly zero.
    let offsets =
        |row: &Vector| std::array::from_fn::<_, RANKS, _>(|rank| row[rank] / scale - base[rank]);
    let mut mean = [0.0; RANKS];
    for row in rows {
        for (total, offset) in mean.iter_mut().zip(offsets(row)) {
            *total += offset;
        }
    }
    let mean = mean.map(|sum| sum / rows.len() as f64);
    let mut covariance = [[0.0; RANKS]; RANKS];
    for row in rows {
        let offset = offsets(row);
        let centered = std::array::from_fn::<_, RANKS, _>(|rank| offset[rank] - mean[rank]);
        for (left, covariances) in covariance.iter_mut().enumerate() {
            for (right, entry) in covariances.iter_mut().enumerate() {
                *entry += centered[left] * centered[right];
            }
        }
    }
    // The sample covariance divisor is common to the entire matrix.
    Ok(covariance)
}

#[allow(clippy::indexing_slicing)] // Pivots, sorted ranks and axes share the fixed matrix dimensions.
fn principal_weights(mut covariance: Matrix) -> Result<Vector, Error> {
    let trace: f64 = (0..RANKS).map(|rank| covariance[rank][rank]).sum();
    if trace <= 0.0 {
        return Err(Error::DegenerateCovariance);
    }
    let tolerance = trace * EIGEN_TOLERANCE;
    let mut axes = [[0.0; RANKS]; RANKS];
    for (rank, axis) in axes.iter_mut().enumerate() {
        axis[rank] = 1.0;
    }
    for _ in 0..MAX_ROTATIONS {
        let (left, right) = largest_off_diagonal(&covariance);
        if covariance[left][right].abs() <= tolerance {
            let mut ranks = [0, 1, 2, 3, 4];
            ranks.sort_by(|&a, &b| covariance[b][b].total_cmp(&covariance[a][a]));
            if covariance[ranks[0]][ranks[0]] - covariance[ranks[1]][ranks[1]] <= tolerance {
                return Err(Error::DegenerateCovariance);
            }
            return Ok(unit_l1(axes[ranks[0]]));
        }
        jacobi_rotate(&mut covariance, &mut axes, left, right);
    }
    Err(Error::NonConvergence)
}

#[allow(clippy::indexing_slicing)] // Pivots are initialized in bounds and then drawn from matrix indices.
fn largest_off_diagonal(matrix: &Matrix) -> (usize, usize) {
    let mut pivot = (0, 1);
    for (left, row) in matrix.iter().enumerate() {
        for (right, value) in row.iter().enumerate().skip(left + 1) {
            if value.abs() > matrix[pivot.0][pivot.1].abs() {
                pivot = (left, right);
            }
        }
    }
    pivot
}

#[allow(clippy::indexing_slicing)] // Pivots come from the same five-by-five matrix as the axes.
fn jacobi_rotate(matrix: &mut Matrix, axes: &mut Matrix, left: usize, right: usize) {
    let off = matrix[left][right];
    let half_difference = (matrix[right][right] - matrix[left][left]) / 2.0;
    let tangent =
        half_difference.signum() * off / (half_difference.hypot(off) + half_difference.abs());
    let cosine = 1.0 / tangent.hypot(1.0);
    let sine = tangent * cosine;
    matrix[left][left] -= tangent * off;
    matrix[right][right] += tangent * off;
    matrix[left][right] = 0.0;
    matrix[right][left] = 0.0;
    for rank in (0..RANKS).filter(|&rank| rank != left && rank != right) {
        let previous_left = matrix[left][rank];
        let previous_right = matrix[right][rank];
        let next_left = cosine * previous_left - sine * previous_right;
        let next_right = sine * previous_left + cosine * previous_right;
        matrix[left][rank] = next_left;
        matrix[rank][left] = next_left;
        matrix[right][rank] = next_right;
        matrix[rank][right] = next_right;
    }
    let previous_left = axes[left];
    let previous_right = axes[right];
    axes[left] =
        std::array::from_fn(|rank| cosine * previous_left[rank] - sine * previous_right[rank]);
    axes[right] =
        std::array::from_fn(|rank| sine * previous_left[rank] + cosine * previous_right[rank]);
}

fn unit_l1(axis: Vector) -> Vector {
    // Orient the largest absolute loading positively. Prefer the earlier rank
    // for ties to make the arbitrary PCA sign reproducible.
    let anchor = axis.into_iter().fold(0.0_f64, |largest, loading| {
        if loading.abs() > largest.abs() {
            loading
        } else {
            largest
        }
    });
    let norm: f64 = axis.into_iter().map(f64::abs).sum();
    axis.map(|loading| loading * anchor.signum() / norm)
}
