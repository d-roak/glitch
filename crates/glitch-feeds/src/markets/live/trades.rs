use std::collections::BTreeSet;

use glitch_collect::coinbase::PageResponse;

use super::*;

#[derive(Deserialize)]
struct ProductTrade {
    trade_id: i64,
    time: String,
    price: String,
    size: String,
    side: MakerSide,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum MakerSide {
    Buy,
    Sell,
}

pub(super) struct TradePage {
    received_ms: i64,
    newest: (i64, i64),
    trades: Vec<Trade>,
}

impl TradePage {
    pub(super) fn parse(response: PageResponse) -> Result<Self> {
        let received_ms = i64::try_from(response.received_ms)?;
        let rows: Vec<ProductTrade> = serde_json::from_slice(&response.bytes)?;
        if rows.is_empty() || rows.len() > CoinbaseClient::MARKET_TRADE_LIMIT {
            return Err("unexpected Coinbase trade page length".into());
        }
        let mut ids = BTreeSet::new();
        let mut trades = Vec::with_capacity(rows.len());
        for row in rows {
            let time = source_time(&row.time)?;
            if row.trade_id <= 0 || !ids.insert(row.trade_id) || time > received_ms {
                return Err("invalid Coinbase trade ID or timestamp".into());
            }
            trades.push(Trade {
                id: row.trade_id,
                source_time_ms: time,
                side: match row.side {
                    MakerSide::Buy => Side::Sell,
                    MakerSide::Sell => Side::Buy,
                },
                level: Level::parse(&row.price, &row.size)?,
            });
        }
        trades.sort_unstable_by_key(|row| (row.source_time_ms, row.id));
        let newest = trades.last().ok_or("missing Coinbase trade")?;
        Ok(Self {
            received_ms,
            newest: (newest.source_time_ms, newest.id),
            trades,
        })
    }

    pub(super) fn record(cache: &mut Option<Self>, page: Self) -> Result<()> {
        if cache
            .as_ref()
            .is_some_and(|last| page.received_ms < last.received_ms || page.newest < last.newest)
        {
            return Err("Coinbase trade page regressed".into());
        }
        *cache = Some(page);
        Ok(())
    }

    pub(super) fn view(page: Option<&Self>, now: i64) -> Value {
        let cutoff = now - RETENTION;
        let Some(page) = page.filter(|page| page.received_ms <= now && page.newest.0 >= cutoff)
        else {
            return json!({"status": "missing", "coverage": "latest_page", "trades": []});
        };
        let rows = page
            .trades
            .iter()
            .filter(|trade| trade.source_time_ms >= cutoff)
            .map(Trade::view)
            .collect::<Vec<_>>();
        json!({
            "status": freshness(page.newest.0, now),
            "coverage": "latest_page",
            "source_time_ms": page.newest.0,
            "time_basis": "venue",
            "received_at_ms": page.received_ms,
            "trades": rows,
        })
    }
}
