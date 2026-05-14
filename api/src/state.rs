use std::sync::RwLock;

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::types::{Portfolio, Position, Strategy, StrategyStatus, Venue, VenueKind};
use crate::waitlist::{WaitlistClient, WaitlistConfig};

pub struct AppState {
    pub strategies: RwLock<Vec<Strategy>>,
    pub venues: RwLock<Vec<Venue>>,
    pub portfolio: RwLock<Portfolio>,
    pub waitlist: WaitlistClient,
}

impl AppState {
    pub fn new() -> Self {
        let config = WaitlistConfig::from_env();
        tracing::info!(
            waitlist_id = config.waitlist_id,
            base_url = %config.base_url,
            "waitlist client configured"
        );
        Self {
            strategies: RwLock::new(seed_strategies()),
            venues: RwLock::new(seed_venues()),
            portfolio: RwLock::new(seed_portfolio()),
            waitlist: WaitlistClient::new(config),
        }
    }

    /// Constructor for unit tests that pins the waitlist client at an
    /// unreachable URL so tests can't accidentally talk to the real
    /// getwaitlist.com.
    #[cfg(test)]
    pub fn new_for_tests() -> Self {
        Self {
            strategies: RwLock::new(seed_strategies()),
            venues: RwLock::new(seed_venues()),
            portfolio: RwLock::new(seed_portfolio()),
            waitlist: WaitlistClient::new(WaitlistConfig {
                waitlist_id: WaitlistConfig::default().waitlist_id,
                base_url: "http://127.0.0.1:1".into(),
            }),
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

fn seed_strategies() -> Vec<Strategy> {
    vec![
        Strategy {
            id: Uuid::new_v4(),
            name: "BTC drawdown buy".into(),
            description: "Buy BTC perp 10x when spot drops 10% from 1h high.".into(),
            status: StrategyStatus::Draft,
            graph: serde_json::json!({
                "version": "0.1",
                "name": "BTC drawdown buy",
                "nodes": []
            }),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        },
        Strategy {
            id: Uuid::new_v4(),
            name: "Polymarket BTC under 80k".into(),
            description: "Buy NO on the matching 10m Polymarket market when BTC < $80k.".into(),
            status: StrategyStatus::Backtesting,
            graph: serde_json::json!({
                "version": "0.1",
                "name": "Polymarket BTC under 80k",
                "nodes": []
            }),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        },
    ]
}

fn seed_venues() -> Vec<Venue> {
    vec![
        Venue {
            id: Uuid::new_v4(),
            kind: VenueKind::Binance,
            label: "Binance — Read-only".into(),
            connected: true,
        },
        Venue {
            id: Uuid::new_v4(),
            kind: VenueKind::Polymarket,
            label: "Polymarket — Demo proxy".into(),
            connected: true,
        },
        Venue {
            id: Uuid::new_v4(),
            kind: VenueKind::Uniswap,
            label: "Uniswap V3 (Ethereum)".into(),
            connected: false,
        },
    ]
}

fn seed_portfolio() -> Portfolio {
    Portfolio {
        as_of: Utc::now(),
        equity_usd: Decimal::new(125_430_00, 2),
        cash_usd: Decimal::new(40_100_00, 2),
        unrealized_pnl_usd: Decimal::new(1_245_00, 2),
        positions: vec![
            Position {
                asset: "BTC".into(),
                venue: VenueKind::Binance,
                size: Decimal::new(125, 4),
                notional_usd: Decimal::new(7_823_00, 2),
                avg_entry_usd: Decimal::new(62_584_00, 2),
                mark_usd: Decimal::new(62_584_00, 2),
            },
            Position {
                asset: "ETH".into(),
                venue: VenueKind::Binance,
                size: Decimal::new(45, 1),
                notional_usd: Decimal::new(13_120_00, 2),
                avg_entry_usd: Decimal::new(2_900_00, 2),
                mark_usd: Decimal::new(2_915_00, 2),
            },
        ],
    }
}

#[allow(dead_code)]
pub fn now() -> DateTime<Utc> {
    Utc::now()
}
