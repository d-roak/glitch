use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::symbol::Symbol;
use crate::venue::Venue;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Quote {
    pub venue: Venue,
    pub symbol: Symbol,
    pub bid_price: Decimal,
    pub bid_qty: Decimal,
    pub ask_price: Decimal,
    pub ask_qty: Decimal,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeUpdate {
    pub venue: Venue,
    pub symbol: Symbol,
    pub price: Decimal,
    pub qty: Decimal,
    pub is_buyer_maker: bool,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MarketEvent {
    QuoteUpdate(Quote),
    Trade(TradeUpdate),
}

impl MarketEvent {
    pub fn venue(&self) -> Venue {
        match self {
            MarketEvent::QuoteUpdate(q) => q.venue,
            MarketEvent::Trade(t) => t.venue,
        }
    }

    pub fn symbol(&self) -> &Symbol {
        match self {
            MarketEvent::QuoteUpdate(q) => &q.symbol,
            MarketEvent::Trade(t) => &t.symbol,
        }
    }

    pub fn timestamp(&self) -> DateTime<Utc> {
        match self {
            MarketEvent::QuoteUpdate(q) => q.timestamp,
            MarketEvent::Trade(t) => t.timestamp,
        }
    }
}
