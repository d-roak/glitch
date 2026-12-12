//! Metadata for the fixed operator strategy catalog.

#[derive(Clone, Copy)]
pub struct Strategy {
    pub name: &'static str,
    pub interval: &'static str,
    pub coin: Option<&'static str>,
    pub coverage: Coverage,
    pub verdict: Verdict,
}

#[derive(Clone, Copy)]
pub enum Coverage {
    Series,
    Latest,
}

#[derive(Clone, Copy)]
pub enum Verdict {
    Rejected { study: &'static str },
    Observing { study: &'static str },
    Unvalidated,
}

impl Strategy {
    const fn series(
        name: &'static str,
        interval: &'static str,
        coin: Option<&'static str>,
        verdict: Verdict,
    ) -> Self {
        Self {
            name,
            interval,
            coin,
            coverage: Coverage::Series,
            verdict,
        }
    }
}

const BATCH_STUDY: &str = "strategy-batch-001";
const BATCH_REJECTED: Verdict = Verdict::Rejected { study: BATCH_STUDY };
const REPLICATION_REJECTED: Verdict = Verdict::Rejected {
    study: "replication-001",
};

/// Fixed operator catalog in display order.
pub const STRATEGIES: &[Strategy] = &[
    Strategy::series("trend_8_32", "1h", None, BATCH_REJECTED),
    Strategy::series("trend_16_64", "1h", None, BATCH_REJECTED),
    Strategy::series("trend_24_96", "1h", None, BATCH_REJECTED),
    Strategy::series("reversion_24_1pct", "1h", None, BATCH_REJECTED),
    Strategy::series("reversion_48_2pct", "1h", None, BATCH_REJECTED),
    Strategy::series("breakout_24_12", "1h", None, BATCH_REJECTED),
    Strategy::series("breakout_72_24", "1h", None, BATCH_REJECTED),
    Strategy::series(
        "breakout_168_48",
        "1h",
        None,
        Verdict::Observing { study: BATCH_STUDY },
    ),
    Strategy::series("trend_filter_24_96", "1h", None, BATCH_REJECTED),
    Strategy::series("momentum_24_1pct", "1h", None, BATCH_REJECTED),
    Strategy::series("momentum_72_2pct", "1h", None, BATCH_REJECTED),
    Strategy::series("zscore_48_2", "1h", None, BATCH_REJECTED),
    Strategy::series("zscore_168_2", "1h", None, BATCH_REJECTED),
    Strategy::series("funding_carry_24", "1h", None, BATCH_REJECTED),
    Strategy::series("connors_r2_hourly", "1h", None, REPLICATION_REJECTED),
    Strategy::series("alvarez_rsi5_hourly", "1h", None, REPLICATION_REJECTED),
    Strategy::series("bollinger_squeeze_hourly", "1h", None, REPLICATION_REJECTED),
    Strategy::series(
        "btc_session_reversal",
        "1h",
        Some("BTC"),
        REPLICATION_REJECTED,
    ),
    Strategy::series(
        "eth_session_reversal",
        "1h",
        Some("ETH"),
        REPLICATION_REJECTED,
    ),
    Strategy::series("reversal_15m", "15m", None, REPLICATION_REJECTED),
    Strategy {
        name: "ema_vwap_3",
        interval: "3m",
        coin: Some("BTC"),
        coverage: Coverage::Latest,
        verdict: Verdict::Unvalidated,
    },
];
