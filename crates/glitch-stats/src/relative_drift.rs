//! Offline BTC/ETH/SOL relative-return challengers.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)]

use serde::{Deserialize, Serialize};

const BAR_MS: u64 = 300_000;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Asset {
    Btc,
    Eth,
    Sol,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Trial {
    #[serde(rename = "relative_bars_1_positive")]
    Bars1Positive,
    #[serde(rename = "relative_bars_1_negative")]
    Bars1Negative,
    #[serde(rename = "relative_bars_3_positive")]
    Bars3Positive,
    #[serde(rename = "relative_bars_3_negative")]
    Bars3Negative,
    #[serde(rename = "relative_bars_6_positive")]
    Bars6Positive,
    #[serde(rename = "relative_bars_6_negative")]
    Bars6Negative,
    #[serde(rename = "relative_bars_12_positive")]
    Bars12Positive,
    #[serde(rename = "relative_bars_12_negative")]
    Bars12Negative,
}

/// Fixed grid for a study to register before evaluation.
pub const TRIALS: [Trial; 8] = [
    Trial::Bars1Positive,
    Trial::Bars1Negative,
    Trial::Bars3Positive,
    Trial::Bars3Negative,
    Trial::Bars6Positive,
    Trial::Bars6Negative,
    Trial::Bars12Positive,
    Trial::Bars12Negative,
];

impl Trial {
    fn parameters(self) -> (u64, f64) {
        match self {
            Self::Bars1Positive => (1, 1.0),
            Self::Bars1Negative => (1, -1.0),
            Self::Bars3Positive => (3, 1.0),
            Self::Bars3Negative => (3, -1.0),
            Self::Bars6Positive => (6, 1.0),
            Self::Bars6Negative => (6, -1.0),
            Self::Bars12Positive => (12, 1.0),
            Self::Bars12Negative => (12, -1.0),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReturnWindow {
    pub start_ms: u64,
    pub end_ms: u64,
    /// Time at which the whole return was observable, including feed delay.
    pub available_ms: u64,
    pub log_return: f64,
}

/// Trailing returns from one source, built by the caller from completed bars.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Panel {
    pub btc: ReturnWindow,
    pub eth: ReturnWindow,
    pub sol: ReturnWindow,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Feature {
    pub centered_log_return: f64,
    /// Ascending midrank of the original return, independent of trial sign.
    pub rank: f64,
}

#[derive(Debug, thiserror::Error, Eq, PartialEq)]
pub enum RelativeError {
    #[error(
        "need finite returns for all three assets over the declared trailing window, available by decision"
    )]
    InvalidPanel,
    #[error("centered return exceeds finite floating-point range")]
    NonFiniteFeature,
}

impl Panel {
    /// Score the latest completed five-minute boundary as of the decision.
    pub fn feature(
        self,
        decision_ms: u64,
        asset: Asset,
        trial: Trial,
    ) -> Result<Feature, RelativeError> {
        let (bars, sign) = trial.parameters();
        let end_ms = decision_ms - decision_ms % BAR_MS;
        let start_ms = end_ms
            .checked_sub(bars * BAR_MS)
            .ok_or(RelativeError::InvalidPanel)?;
        if [self.btc, self.eth, self.sol].iter().any(|row| {
            row.start_ms != start_ms
                || row.end_ms != end_ms
                || !(end_ms..=decision_ms).contains(&row.available_ms)
                || !row.log_return.is_finite()
        }) {
            return Err(RelativeError::InvalidPanel);
        }

        let btc = self.btc.log_return;
        let eth = self.eth.log_return;
        let sol = self.sol.log_return;
        let (own, peers) = match asset {
            Asset::Btc => (btc, [eth, sol]),
            Asset::Eth => (eth, [btc, sol]),
            Asset::Sol => (sol, [btc, eth]),
        };
        // r_i - mean(r) = sum over peers of (r_i - r_j) / 3.
        // Scale first to avoid overflowing the intermediate differences.
        let centered = peers.iter().map(|peer| own / 3.0 - peer / 3.0).sum::<f64>();
        if !centered.is_finite() {
            return Err(RelativeError::NonFiniteFeature);
        }
        let rank = 1.0
            + peers
                .iter()
                .map(|&peer| {
                    if peer < own {
                        1.0
                    } else if peer > own {
                        0.0
                    } else {
                        0.5
                    }
                })
                .sum::<f64>();
        Ok(Feature {
            centered_log_return: sign * centered,
            rank,
        })
    }
}
