use serde::Deserialize;

use super::*;

#[derive(Deserialize)]
struct ProductStats {
    volume: String,
}

pub(super) struct Stats {
    received_ms: i64,
    volume: Dec,
}

impl Stats {
    pub(super) fn parse(bytes: &[u8], received_ms: i64) -> Result<Self> {
        let wire: ProductStats = serde_json::from_slice(bytes)?;
        let volume = decimal(&wire.volume)
            .filter(|_| !wire.volume.starts_with('-'))
            .ok_or("invalid Coinbase 24-hour base volume")?;
        Ok(Self {
            received_ms,
            volume,
        })
    }

    pub(super) fn record(self, cache: &mut Option<Self>) -> Result<()> {
        if cache
            .as_ref()
            .is_some_and(|last| self.received_ms < last.received_ms)
        {
            return Err("Coinbase stats receipt time regressed".into());
        }
        *cache = Some(self);
        Ok(())
    }

    pub(super) fn view(snapshot: Option<&Self>, now: i64) -> Value {
        let volume = snapshot
            .filter(|stats| (now - RETENTION..=now).contains(&stats.received_ms))
            .map_or_else(
                || json!({"status": "missing"}),
                |stats| {
                    json!({
                        "status": freshness(stats.received_ms, now),
                        "value": text(stats.volume), "unit": "BTC",
                        "source_time_ms": stats.received_ms, "time_basis": "receipt",
                    })
                },
            );
        json!({
            "mark": unsupported(), "oracle": unsupported(), "funding": unsupported(),
            "open_interest": unsupported(), "funding_countdown": unsupported(), "volume_24h": volume,
        })
    }
}
