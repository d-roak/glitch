use super::{
    BASIS, Dec, Observation, RETENTION, Result, Value, freshness, json, text, unsupported,
};

pub(super) enum Volume {
    Unsupported,
    Missing,
    Complete { amount: Dec, end: i64 },
}

impl Volume {
    pub(super) fn from_capture(history: &[Observation]) -> Result<Self> {
        if !history.iter().any(|row| row.trades.is_some())
            || !history.iter().any(|row| row.parent_hash.is_some())
        {
            return Ok(Self::Unsupported);
        }
        let end = history.last().ok_or("empty market replay")?.time;
        // The last block at or before the lower bound anchors a continuous
        // chain. Its swaps are outside the trailing window.
        let first = history.partition_point(|row| row.time <= end - RETENTION);
        let Some(anchor) = first.checked_sub(1) else {
            return Ok(Self::Missing);
        };
        let linked = history.get(anchor..).ok_or("invalid volume anchor")?;
        if !super::is_linked(linked) {
            return Ok(Self::Missing);
        }

        let mut amount = Dec::parse("0")?;
        for block in linked.iter().skip(1) {
            let Some(swaps) = block
                .trades
                .as_ref()
                .and_then(super::trades::BlockTrades::complete_prices)
            else {
                return Ok(Self::Missing);
            };
            for (_, size, _) in swaps {
                amount = amount.checked_add(&Dec::parse(size)?)?;
            }
        }
        Ok(Self::Complete { amount, end })
    }

    pub(super) fn response(&self, now: i64) -> Value {
        let volume = match *self {
            Self::Unsupported => return unsupported(),
            Self::Missing => json!({"status": "missing"}),
            Self::Complete { amount, end } => json!({
                "status": freshness(end, now), "value": text(amount), "unit": "WETH",
                "source_time_ms": end, "time_basis": BASIS,
            }),
        };
        json!({
            "mark": unsupported(), "oracle": unsupported(), "funding": unsupported(),
            "open_interest": unsupported(), "funding_countdown": unsupported(), "volume_24h": volume,
        })
    }
}
