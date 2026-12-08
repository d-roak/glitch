use super::{
    Book, BuyEstimate, Decimal, Error, HorizonCoherenceDiagnostic, MAX_TIME, Market,
    ProbabilityBounds, QuoteTime, Result, Side, context, estimate_buy, horizon_coherence, literal,
    one, round_up,
};

/// An archived Up and Down ask snapshot and the caller's fee evidence.
/// The market's fee parameters must come from the cited evidence.
#[derive(Debug, Clone, Copy)]
pub struct DatedHorizonBooks<'a> {
    pub market: &'a Market,
    pub up: &'a Book,
    pub down: &'a Book,
    pub fee_evidence_id: &'a str,
    pub fee_from_ms: u64,
    pub fee_until_ms: u64,
}

#[derive(Debug)]
pub struct HorizonBookDiagnostic<'a> {
    pub label: &'static str,
    pub source_ms: u64,
    pub decision_ms: u64,
    pub additional_cost_per_share: Decimal,
    pub fee_evidence_ids: [&'a str; 2],
    pub left_up: BuyEstimate,
    pub left_down: BuyEstimate,
    pub right_up: BuyEstimate,
    pub right_down: BuyEstimate,
    pub diagnostic: HorizonCoherenceDiagnostic,
}

/// Compare two same-close horizons at a common clip using archived ask depth.
/// The caller verifies settlement rules, opening strikes, synchronization and fee provenance.
/// Additional cost covers separately declared friction beyond observed depth and taker fees.
pub fn horizon_book_coherence<'a>(
    left: DatedHorizonBooks<'a>,
    right: DatedHorizonBooks<'a>,
    shares: Decimal,
    time: QuoteTime,
    additional_cost_per_share: Decimal,
) -> Result<HorizonBookDiagnostic<'a>> {
    let source_ms = left.up.source_ms;
    let (a, left_up, left_down) = book_bounds(left, shares, time, source_ms)?;
    let (b, right_up, right_down) = book_bounds(right, shares, time, source_ms)?;
    let diagnostic = horizon_coherence(
        (left.market, &a),
        (right.market, &b),
        additional_cost_per_share,
    )?;
    Ok(HorizonBookDiagnostic {
        label: "same_close_book_diagnostic",
        source_ms,
        decision_ms: time.now_ms,
        additional_cost_per_share,
        fee_evidence_ids: [left.fee_evidence_id, right.fee_evidence_id],
        left_up,
        left_down,
        right_up,
        right_down,
        diagnostic,
    })
}

fn book_bounds(
    snapshot: DatedHorizonBooks<'_>,
    shares: Decimal,
    time: QuoteTime,
    source_ms: u64,
) -> Result<(ProbabilityBounds, BuyEstimate, BuyEstimate)> {
    let DatedHorizonBooks {
        market,
        up,
        down,
        fee_evidence_id,
        fee_from_ms,
        fee_until_ms,
    } = snapshot;
    if fee_evidence_id.trim().is_empty() {
        return Err(Error::Rules);
    }
    let regime = fee_from_ms..fee_until_ms;
    if fee_until_ms > MAX_TIME
        || !regime.contains(&source_ms)
        || !regime.contains(&time.now_ms)
        || up.source_ms != source_ms
        || down.source_ms != source_ms
    {
        return Err(Error::Timing);
    }
    if up.token_id() != market.token_for(Side::Up)
        || down.token_id() != market.token_for(Side::Down)
    {
        return Err(Error::Identity);
    }
    market.check_open(source_ms)?;
    let up = estimate_buy(market, up, shares, time)?;
    let down = estimate_buy(market, down, shares, time)?;
    let upper = unit_cost(&up);
    let upper = if upper > one() { one() } else { upper };
    let mut lower = one();
    context(60).sub(&mut lower, &unit_cost(&down));
    let zero = Decimal::from(0u8);
    let lower = if lower < zero { zero } else { lower };
    let bounds = ProbabilityBounds::new(
        market.spec().condition_id.clone(),
        market.spec().rule_hash.clone(),
        time.now_ms,
        lower,
        upper,
    )?;
    Ok((bounds, up, down))
}

fn unit_cost(estimate: &BuyEstimate) -> Decimal {
    let mut cost = estimate.total_cost;
    context(60).div(&mut cost, &estimate.shares);
    round_up(cost, literal("0.000000000000000001"))
}
