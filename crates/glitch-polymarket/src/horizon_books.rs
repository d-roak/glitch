use super::{
    Book, BuyEstimate, Decimal, Error, HorizonCoherenceDiagnostic, MAX_TIME, Market,
    ProbabilityBounds, QuoteTime, Result, Side, context, estimate_buy, horizon_coherence, literal,
    one, round_up, validate_decimal,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TwapForecastSource {
    Synthetic,
    CallerVerifiedChainlink,
}

/// A point estimate supplied by the offline TWAP benchmark.
#[derive(Debug, Clone, Copy)]
pub struct TwapForecast<'a> {
    pub market: &'a Market,
    pub source: TwapForecastSource,
    pub as_of_ms: u64,
    pub available_ms: u64,
    pub probability: Decimal,
}

#[derive(Debug)]
pub struct TwapModelBookDiagnostic<'a> {
    pub label: &'static str,
    pub forecast: TwapForecast<'a>,
    pub decision_ms: u64,
    pub additional_cost_per_share: Decimal,
    pub fee_evidence_id: &'a str,
    pub up: BuyEstimate,
    pub down: BuyEstimate,
    pub book_lower: Decimal,
    pub book_upper: Decimal,
    pub diagnostic: HorizonCoherenceDiagnostic,
}

/// Compare a conditional TWAP point estimate with a synchronized archived book interval.
/// The caller verifies the forecast and books share a clock and binds their original evidence
/// to the supplied markets. The difference is descriptive and implies no executable price.
pub fn horizon_model_book_gap<'a>(
    books: DatedHorizonBooks<'a>,
    forecast: TwapForecast<'a>,
    shares: Decimal,
    time: QuoteTime,
    additional_cost_per_share: Decimal,
) -> Result<TwapModelBookDiagnostic<'a>> {
    let book = books.market.spec();
    let model = forecast.market.spec();
    if book.condition_id != model.condition_id
        || book.rule_hash != model.rule_hash
        || book.up_token != model.up_token
        || book.down_token != model.down_token
    {
        return Err(Error::Identity);
    }
    if book.oracle != "chainlink_twap60"
        || (book.asset.as_str(), book.oracle.as_str(), book.twap_seconds)
            != (
                model.asset.as_str(),
                model.oracle.as_str(),
                model.twap_seconds,
            )
        || (book.start_ms, book.end_ms, book.strike, book.up_inclusive)
            != (
                model.start_ms,
                model.end_ms,
                model.strike,
                model.up_inclusive,
            )
    {
        return Err(Error::Rules);
    }
    if forecast.as_of_ms != books.up.source_ms
        || !(forecast.as_of_ms..=time.now_ms).contains(&forecast.available_ms)
    {
        return Err(Error::Timing);
    }
    validate_decimal(forecast.probability, false)?;
    if forecast.probability > one() {
        return Err(Error::Probability);
    }
    validate_decimal(additional_cost_per_share, false)?;
    if additional_cost_per_share > one() {
        return Err(Error::Buffer);
    }
    let (interval, up, down) = book_bounds(books, shares, time, forecast.as_of_ms)?;
    let gap = if forecast.probability < interval.lower {
        let mut gap = interval.lower;
        context(60).sub(&mut gap, &forecast.probability);
        gap
    } else if forecast.probability > interval.upper {
        let mut gap = forecast.probability;
        context(60).sub(&mut gap, &interval.upper);
        gap
    } else {
        Decimal::from(0u8)
    };
    Ok(TwapModelBookDiagnostic {
        label: "twap_model_book_diagnostic",
        forecast,
        decision_ms: time.now_ms,
        additional_cost_per_share,
        fee_evidence_id: books.fee_evidence_id,
        up,
        down,
        book_lower: interval.lower,
        book_upper: interval.upper,
        diagnostic: HorizonCoherenceDiagnostic {
            gap,
            exceeds_cost: gap > additional_cost_per_share,
        },
    })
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
