//! Desired quote prices for an offline binary-market study.
//!
//! Build prices against the current UP book and tick. Sizing, order lifetime,
//! inventory routing and fill simulation are separate concerns.

use super::{
    Book, Decimal, Error, Market, QuoteTime, Result, Side, aligned, context, one, validate_book,
    validate_decimal,
};
use dec::Context;

#[derive(Debug, Clone, Copy)]
pub struct QuoteModel {
    /// Point-in-time UP probability from the caller's model.
    pub fair_up: Decimal,
    /// Signed UP minus DOWN shares.
    pub net_up: Decimal,
    pub gamma: Decimal,
    /// Probability-price variance per minute, in the current expiry bucket.
    pub variance_per_minute: Decimal,
    /// Trade intensity decay per unit of probability price, in the current expiry bucket.
    pub k: Decimal,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuotePrices {
    pub reservation: Decimal,
    pub intended_width: Decimal,
    pub bid: Option<Decimal>,
    pub ask: Option<Decimal>,
    /// Defined when both sides have a feasible price.
    pub realized_width: Option<Decimal>,
}

fn zero() -> Decimal {
    Decimal::from(0u8)
}

fn snap_down(value: Decimal, tick: Decimal, arithmetic: &mut Context<Decimal>) -> Decimal {
    let mut ticks = value;
    arithmetic.div_integer(&mut ticks, &tick);
    arithmetic.mul(&mut ticks, &tick);
    ticks
}

/// Compute Avellaneda–Stoikov-style prices using a bounded probability-price
/// reservation and the exact milliseconds remaining, converted to minutes.
/// The caller supplies estimates and recreates the market and book on tick changes.
/// An absent price means the corresponding side has no feasible passive quote.
pub fn up_quotes(
    market: &Market,
    book: &Book,
    time: QuoteTime,
    model: QuoteModel,
) -> Result<QuotePrices> {
    validate_book(market, book, time)?;
    if book.token_id() != market.token_for(Side::Up) {
        return Err(Error::Identity);
    }
    let best_bid = book.bids.first().ok_or(Error::Book)?.price;
    let best_ask = book.asks.first().ok_or(Error::Book)?.price;
    validate_decimal(model.fair_up, true).map_err(|_| Error::Probability)?;
    if model.fair_up >= one() {
        return Err(Error::Probability);
    }
    validate_decimal(model.gamma, true)?;
    validate_decimal(model.k, true)?;
    validate_decimal(model.variance_per_minute, false)?;

    let mut arithmetic = context(60);
    let mut absolute_inventory = model.net_up;
    arithmetic.abs(&mut absolute_inventory);
    validate_decimal(absolute_inventory, false)?;

    let tick = market.spec().tick_size;
    let mut ceiling = one();
    arithmetic.sub(&mut ceiling, &tick);

    let mut risk = model.variance_per_minute;
    arithmetic.mul(&mut risk, &model.gamma);
    arithmetic.mul(
        &mut risk,
        &Decimal::from(market.spec().end_ms - time.now_ms),
    );
    arithmetic.div(&mut risk, &Decimal::from(60_000));

    let mut skew = risk;
    arithmetic.mul(&mut skew, &model.net_up);
    let mut reservation = model.fair_up;
    arithmetic.sub(&mut reservation, &skew);
    arithmetic.max(&mut reservation, &tick);
    arithmetic.min(&mut reservation, &ceiling);

    let mut arrival_term = model.gamma;
    arithmetic.div(&mut arrival_term, &model.k);
    arithmetic.add(&mut arrival_term, &one());
    // The decimal transcendental backend requires bounded context exponents.
    let mut logarithm = context(60);
    logarithm
        .set_max_exponent(999_999)
        .map_err(|_| Error::Decimal)?;
    logarithm
        .set_min_exponent(-999_999)
        .map_err(|_| Error::Decimal)?;
    logarithm.ln(&mut arrival_term);
    if !arrival_term.is_finite() || arrival_term <= zero() {
        return Err(Error::Decimal);
    }
    arithmetic.mul(&mut arrival_term, &Decimal::from(2));
    arithmetic.div(&mut arrival_term, &model.gamma);
    let mut intended_width = risk;
    arithmetic.add(&mut intended_width, &arrival_term);

    let mut half_width = intended_width;
    arithmetic.div(&mut half_width, &Decimal::from(2));
    let mut raw_bid = reservation;
    arithmetic.sub(&mut raw_bid, &half_width);
    let mut raw_ask = reservation;
    arithmetic.add(&mut raw_ask, &half_width);

    // Book prices are on the current grid. One tick of separation is enough
    // to keep a shifted price passive on this snapshot.
    let mut bid_limit = best_ask;
    arithmetic.sub(&mut bid_limit, &tick);
    arithmetic.min(&mut raw_bid, &bid_limit);
    arithmetic.min(&mut raw_bid, &ceiling);
    let bid = (raw_bid >= tick).then(|| snap_down(raw_bid, tick, &mut arithmetic));

    let mut ask_limit = best_bid;
    arithmetic.add(&mut ask_limit, &tick);
    arithmetic.max(&mut raw_ask, &ask_limit);
    arithmetic.max(&mut raw_ask, &tick);
    let ask = (raw_ask <= ceiling).then(|| {
        let mut snapped = snap_down(raw_ask, tick, &mut arithmetic);
        if !aligned(raw_ask, tick) {
            arithmetic.add(&mut snapped, &tick);
        }
        snapped
    });

    let realized_width = bid.zip(ask).map(|(bid, mut ask)| {
        arithmetic.sub(&mut ask, &bid);
        ask
    });
    if realized_width.is_some_and(|width| width <= zero()) {
        return Err(Error::Book);
    }
    Ok(QuotePrices {
        reservation,
        intended_width,
        bid,
        ask,
        realized_width,
    })
}

#[cfg(test)]
mod tests;
