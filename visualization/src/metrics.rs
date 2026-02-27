use glitch_core::MarketEvent;
use metrics::{counter, gauge};

pub fn record_event(event: &MarketEvent) {
    let venue = event.venue().to_string();
    let symbol = event.symbol().to_string();

    match event {
        MarketEvent::QuoteUpdate(q) => {
            gauge!("quote_bid_price", "venue" => venue.clone(), "symbol" => symbol.clone())
                .set(decimal_to_f64(q.bid_price));
            gauge!("quote_ask_price", "venue" => venue.clone(), "symbol" => symbol.clone())
                .set(decimal_to_f64(q.ask_price));
            gauge!("quote_bid_qty", "venue" => venue.clone(), "symbol" => symbol.clone())
                .set(decimal_to_f64(q.bid_qty));
            gauge!("quote_ask_qty", "venue" => venue, "symbol" => symbol)
                .set(decimal_to_f64(q.ask_qty));
        }
        MarketEvent::Trade(t) => {
            gauge!("trade_price", "venue" => venue.clone(), "symbol" => symbol.clone())
                .set(decimal_to_f64(t.price));
            counter!("trade_count", "venue" => venue, "symbol" => symbol).increment(1);
        }
    }
}

fn decimal_to_f64(d: rust_decimal::Decimal) -> f64 {
    use rust_decimal::prelude::ToPrimitive;
    d.to_f64().unwrap_or(0.0)
}
