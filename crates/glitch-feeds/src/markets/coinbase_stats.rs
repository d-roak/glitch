use glitch_collect::coinbase::Product;
use serde::Deserialize;

use super::*;

#[derive(Deserialize)]
struct ProductStats {
    volume: String,
}

pub(super) struct Stats {
    received_ms: i64,
    volume: Dec,
    product: Product,
}

impl Stats {
    pub(super) fn parse(bytes: &[u8], received_ms: i64, product: Product) -> Result<Self> {
        let wire: ProductStats = serde_json::from_slice(bytes)?;
        let volume = decimal(&wire.volume)
            .filter(|_| !wire.volume.starts_with('-'))
            .ok_or("invalid Coinbase 24-hour base volume")?;
        Ok(Self {
            received_ms,
            volume,
            product,
        })
    }

    fn volume(&self, now: i64) -> Value {
        json!({
            "status": freshness(self.received_ms, now),
            "value": text(self.volume), "unit": self.product.base(),
            "source_time_ms": self.received_ms, "time_basis": "receipt",
        })
    }

    pub(super) fn view(snapshot: Option<&Self>, now: i64) -> Value {
        let volume = snapshot
            .filter(|stats| (now - RETENTION..=now).contains(&stats.received_ms))
            .map_or_else(|| json!({"status": "missing"}), |stats| stats.volume(now));
        json!({
            "mark": unsupported(), "oracle": unsupported(), "funding": unsupported(),
            "open_interest": unsupported(), "funding_countdown": unsupported(), "volume_24h": volume,
        })
    }

    pub(super) fn record(self, cache: &mut StatsHistory) -> Result<()> {
        if cache
            .0
            .last_key_value()
            .is_some_and(|(_, last)| self.received_ms < last.received_ms)
        {
            return Err("market stats receipt time regressed".into());
        }
        let minute = self.received_ms.div_euclid(MINUTE) * MINUTE;
        // Keep the edge bucket for the exact 24-hour latest-value expiry.
        cache.0.retain(|sample, _| *sample >= minute - RETENTION);
        cache.0.insert(minute, self);
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct StatsHistory(BTreeMap<i64, Stats>);

impl StatsHistory {
    pub(super) fn latest(&self, now: i64) -> Value {
        let snapshot = self.0.values().rev().find(|stats| stats.received_ms <= now);
        Stats::view(snapshot, now)
    }

    pub(super) fn sampled(&self, now: i64, window: i64) -> Value {
        let minute = now.div_euclid(MINUTE) * MINUTE;
        let points = sample_times(minute, window)
            .map(|sample| {
                let stat = self.0.get(&sample).filter(|stat| stat.received_ms <= now);
                let volume = stat.map_or_else(
                    || json!({"status": "missing"}),
                    |stat| stat.volume(stat.received_ms),
                );
                json!({"sample_time_ms": sample, "volume_24h": volume})
            })
            .collect::<Vec<_>>();
        json!({"window_ms": window, "sample_interval_ms": MINUTE, "points": points})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_keeps_only_the_window_and_latest_value_edge_bucket() -> Result<()> {
        let mut history = StatsHistory::default();
        for index in 0..=1_441 {
            Stats::parse(br#"{"volume":"1"}"#, index * MINUTE + 123, Product::Btc)?
                .record(&mut history)?;
        }
        assert_eq!(history.0.len(), 1_441);
        assert_eq!(
            history.0.first_key_value().map(|(time, _)| *time),
            Some(MINUTE)
        );
        Ok(())
    }
}
