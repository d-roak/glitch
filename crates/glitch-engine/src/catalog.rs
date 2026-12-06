//! Metadata for the fixed operator strategy catalog.

#[derive(Clone, Copy)]
pub struct Strategy {
    pub name: &'static str,
    pub interval: &'static str,
    pub coin: Option<&'static str>,
    pub coverage: Coverage,
}

#[derive(Clone, Copy)]
pub enum Coverage {
    Series,
    Latest,
}

impl Strategy {
    const fn series(
        name: &'static str,
        interval: &'static str,
        coin: Option<&'static str>,
    ) -> Self {
        Self {
            name,
            interval,
            coin,
            coverage: Coverage::Series,
        }
    }
}

/// Catalog order is part of the legacy operator transcript.
pub const STRATEGIES: &[Strategy] = &[
    Strategy::series("trend_8_32", "1h", None),
    Strategy::series("trend_16_64", "1h", None),
    Strategy::series("trend_24_96", "1h", None),
    Strategy::series("reversion_24_1pct", "1h", None),
    Strategy::series("reversion_48_2pct", "1h", None),
    Strategy::series("breakout_24_12", "1h", None),
    Strategy::series("breakout_72_24", "1h", None),
    Strategy::series("breakout_168_48", "1h", None),
    Strategy::series("trend_filter_24_96", "1h", None),
    Strategy::series("momentum_24_1pct", "1h", None),
    Strategy::series("momentum_72_2pct", "1h", None),
    Strategy::series("zscore_48_2", "1h", None),
    Strategy::series("zscore_168_2", "1h", None),
    Strategy::series("funding_carry_24", "1h", None),
    Strategy::series("connors_r2_hourly", "1h", None),
    Strategy::series("alvarez_rsi5_hourly", "1h", None),
    Strategy::series("bollinger_squeeze_hourly", "1h", None),
    Strategy::series("btc_session_reversal", "1h", Some("BTC")),
    Strategy::series("eth_session_reversal", "1h", Some("ETH")),
    Strategy::series("reversal_15m", "15m", None),
    Strategy {
        name: "ema_vwap_3",
        interval: "3m",
        coin: Some("BTC"),
        coverage: Coverage::Latest,
    },
];
