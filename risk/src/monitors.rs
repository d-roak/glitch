use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;

use glitch_core::{Side, Trade};

/// Snapshot of a single open position.
#[derive(Debug, Clone)]
pub struct Position {
    pub symbol: String,
    /// Signed net quantity: positive = long, negative = short.
    pub net_qty: Decimal,
    /// Average cost basis per unit.
    pub avg_cost: Decimal,
    /// Realized P&L accumulated for this symbol.
    pub realized_pnl: Decimal,
}

impl Position {
    fn new(symbol: impl Into<String>) -> Self {
        Self {
            symbol: symbol.into(),
            net_qty: Decimal::ZERO,
            avg_cost: Decimal::ZERO,
            realized_pnl: Decimal::ZERO,
        }
    }

    /// Record a fill against this position and update cost basis / realized P&L.
    fn apply_fill(&mut self, qty: Decimal, price: Decimal, fee: Decimal, side: Side) {
        match side {
            Side::Buy => {
                let new_qty = self.net_qty + qty;
                if new_qty == Decimal::ZERO {
                    self.avg_cost = Decimal::ZERO;
                } else {
                    // Weighted-average cost basis.
                    self.avg_cost =
                        (self.avg_cost * self.net_qty + price * qty) / new_qty;
                }
                self.net_qty = new_qty;
            }
            Side::Sell => {
                let closed = qty.min(self.net_qty.max(Decimal::ZERO));
                if closed > Decimal::ZERO {
                    self.realized_pnl += (price - self.avg_cost) * closed;
                }
                self.net_qty -= qty;
                if self.net_qty == Decimal::ZERO {
                    self.avg_cost = Decimal::ZERO;
                }
            }
        }
        self.realized_pnl -= fee;
    }
}

/// Tracks open positions and running P&L from live execution fills.
///
/// Call [`PositionMonitor::record_fill`] for every confirmed trade.
/// The monitor resets daily P&L at midnight UTC automatically on each call.
pub struct PositionMonitor {
    positions: HashMap<String, Position>,
    daily_pnl: Decimal,
    day: NaiveDate,
}

impl PositionMonitor {
    pub fn new() -> Self {
        Self {
            positions: HashMap::new(),
            daily_pnl: Decimal::ZERO,
            day: Utc::now().date_naive(),
        }
    }

    /// Record a confirmed fill from the exchange.
    pub fn record_fill(&mut self, trade: &Trade) {
        self.maybe_reset_day(trade.timestamp);

        let pos = self
            .positions
            .entry(trade.symbol.clone())
            .or_insert_with(|| Position::new(&trade.symbol));

        let pnl_before = pos.realized_pnl;
        pos.apply_fill(trade.quantity, trade.price, trade.fee, trade.side);
        let pnl_delta = pos.realized_pnl - pnl_before;
        self.daily_pnl += pnl_delta;

        tracing::info!(
            symbol = %trade.symbol,
            side = ?trade.side,
            qty = %trade.quantity,
            price = %trade.price,
            net_qty = %pos.net_qty,
            daily_pnl = %self.daily_pnl,
            "fill recorded"
        );
    }

    /// Number of symbols with a non-zero net position.
    pub fn open_position_count(&self) -> usize {
        self.positions
            .values()
            .filter(|p| p.net_qty != Decimal::ZERO)
            .count()
    }

    /// Net quantity for `symbol`, or zero if unknown.
    pub fn net_qty(&self, symbol: &str) -> Decimal {
        self.positions
            .get(symbol)
            .map(|p| p.net_qty)
            .unwrap_or(Decimal::ZERO)
    }

    /// Today's realized P&L (resets at midnight UTC).
    pub fn daily_pnl(&self) -> Decimal {
        self.daily_pnl
    }

    /// Immutable view of all tracked positions.
    pub fn positions(&self) -> &HashMap<String, Position> {
        &self.positions
    }

    fn maybe_reset_day(&mut self, ts: DateTime<Utc>) {
        let today = ts.date_naive();
        if today > self.day {
            self.daily_pnl = Decimal::ZERO;
            self.day = today;
        }
    }
}

impl Default for PositionMonitor {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn trade(symbol: &str, side: Side, qty: Decimal, price: Decimal) -> Trade {
        Trade {
            id: "t1".into(),
            order_id: "o1".into(),
            symbol: symbol.into(),
            side,
            quantity: qty,
            price,
            fee: Decimal::ZERO,
            timestamp: Utc::now(),
        }
    }

    #[test]
    fn buy_then_sell_realizes_pnl() {
        let mut m = PositionMonitor::new();
        m.record_fill(&trade("BTC/USD", Side::Buy, Decimal::ONE, Decimal::from(40000u32)));
        m.record_fill(&trade("BTC/USD", Side::Sell, Decimal::ONE, Decimal::from(41000u32)));
        assert_eq!(m.net_qty("BTC/USD"), Decimal::ZERO);
        assert_eq!(m.daily_pnl(), Decimal::from(1000u32));
    }

    #[test]
    fn open_position_count() {
        let mut m = PositionMonitor::new();
        m.record_fill(&trade("BTC/USD", Side::Buy, Decimal::ONE, Decimal::from(40000u32)));
        m.record_fill(&trade("ETH/USD", Side::Buy, Decimal::from(5u32), Decimal::from(2000u32)));
        assert_eq!(m.open_position_count(), 2);
    }
}
