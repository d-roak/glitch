use std::collections::HashMap;

use super::{
    Book, BuyEstimate, Decimal, Error, MAX_AGE_MS, MAX_LEVELS, MAX_TIME, Market, QuoteTime, Result,
    Side, condition_id, context, estimate_buy, hex_hash, literal, one, validate_decimal,
};

const COOLDOWN_MS: u64 = 60_000;
const MINIMUM_EDGE: [&str; 3] = ["0.04", "0.06", "0.08"];

fn clip() -> Decimal {
    Decimal::from(5u8)
}

#[derive(Debug, Clone)]
pub struct ProbabilityBounds {
    condition: String,
    rule_hash: String,
    as_of_ms: u64,
    lower: Decimal,
    upper: Decimal,
}

impl ProbabilityBounds {
    pub fn new(
        condition: String,
        rule_hash: String,
        as_of_ms: u64,
        lower: Decimal,
        upper: Decimal,
    ) -> Result<Self> {
        if !condition_id(&condition) || !hex_hash(&rule_hash) {
            return Err(Error::Identity);
        }
        if as_of_ms > MAX_TIME {
            return Err(Error::Timing);
        }
        validate_decimal(lower, false)?;
        validate_decimal(upper, false)?;
        if lower > upper || upper > one() {
            return Err(Error::Probability);
        }
        Ok(Self {
            condition,
            rule_hash,
            as_of_ms,
            lower,
            upper,
        })
    }
}

#[derive(Debug, Clone)]
pub struct PaperEntry {
    condition: String,
    rule_hash: String,
    side: Side,
    entered_ms: u64,
    cost: Decimal,
    net_edge: Option<Decimal>,
}

impl PaperEntry {
    pub fn new(
        condition: String,
        rule_hash: String,
        side: Side,
        entered_ms: u64,
        cost: Decimal,
        shares: Decimal,
        net_edge: Option<Decimal>,
    ) -> Result<Self> {
        if !condition_id(&condition) || !hex_hash(&rule_hash) {
            return Err(Error::Identity);
        }
        if entered_ms > MAX_TIME {
            return Err(Error::Timing);
        }
        validate_decimal(shares, true)?;
        validate_decimal(cost, true)?;
        if shares != clip() {
            return Err(Error::Portfolio);
        }
        if let Some(edge) = net_edge {
            validate_decimal(edge, true)?;
            let mut arithmetic = context(28);
            let mut implied_probability = cost;
            arithmetic.div(&mut implied_probability, &clip());
            arithmetic.add(&mut implied_probability, &edge);
            if implied_probability > one() {
                return Err(Error::Portfolio);
            }
        }
        Ok(Self {
            condition,
            rule_hash,
            side,
            entered_ms,
            cost,
            net_edge,
        })
    }

    pub fn net_edge(&self) -> Option<Decimal> {
        self.net_edge
    }
}

fn widens(edge: Decimal, prior: &PaperEntry) -> bool {
    prior.net_edge.is_some_and(|previous| edge > previous)
}

#[derive(Debug, Clone)]
pub struct PaperPortfolio {
    cash_budget: Decimal,
    entries: Vec<PaperEntry>,
    pending: bool,
    spent: Decimal,
}

impl PaperPortfolio {
    pub fn new(cash_budget: Decimal, entries: Vec<PaperEntry>, pending: bool) -> Result<Self> {
        validate_decimal(cash_budget, true)?;
        if entries.len() > MAX_LEVELS {
            return Err(Error::Portfolio);
        }
        let mut group = HashMap::<&str, (usize, &PaperEntry)>::new();
        let mut last_time = 0;
        let mut spent = Decimal::from(0u8);
        let mut arithmetic = context(28);
        for entry in &entries {
            if entry.entered_ms < last_time {
                return Err(Error::Portfolio);
            }
            last_time = entry.entered_ms;
            let previous = group.get(entry.condition.as_str());
            let count = previous.map_or(0, |&(count, _)| count);
            let minimum = MINIMUM_EDGE.get(count).ok_or(Error::Portfolio)?;
            if previous.is_some_and(|&(_, prior)| {
                entry.side != prior.side
                    || entry.rule_hash != prior.rule_hash
                    || entry.entered_ms - prior.entered_ms < COOLDOWN_MS
            }) {
                return Err(Error::Portfolio);
            }
            if entry.net_edge.is_some_and(|edge| {
                edge < literal(minimum) || previous.is_some_and(|&(_, prior)| !widens(edge, prior))
            }) {
                return Err(Error::Portfolio);
            }
            arithmetic.add(&mut spent, &entry.cost);
            group.insert(&entry.condition, (count + 1, entry));
        }
        if spent > cash_budget {
            return Err(Error::Portfolio);
        }
        Ok(Self {
            cash_budget,
            entries,
            pending,
            spent,
        })
    }

    pub fn spent(&self) -> Decimal {
        self.spent
    }

    pub fn entries(&self) -> &[PaperEntry] {
        &self.entries
    }
}

/// Conservative probability minus executable collateral cost and an explicit per-share buffer.
pub fn net_buy_edge(
    market: &Market,
    book: &Book,
    bounds: &ProbabilityBounds,
    side: Side,
    shares: Decimal,
    buffer: Decimal,
    time: QuoteTime,
) -> Result<Decimal> {
    time.check(bounds.as_of_ms)?;
    if bounds.condition != market.spec().condition_id
        || bounds.rule_hash != market.spec().rule_hash
        || book.token != market.token_for(side)
    {
        return Err(Error::Identity);
    }
    super::costs::validate_buffer(buffer)?;
    let estimate = estimate_buy(market, book, shares, time)?;
    Ok(edge_after_cost(bounds, side, &estimate, buffer))
}

fn edge_after_cost(
    bounds: &ProbabilityBounds,
    side: Side,
    estimate: &BuyEstimate,
    buffer: Decimal,
) -> Decimal {
    let mut arithmetic = context(28);
    let mut edge = bounds.lower;
    if side == Side::Down {
        edge = one();
        arithmetic.sub(&mut edge, &bounds.upper);
    }
    let mut cost_per_share = estimate.total_cost;
    arithmetic.div(&mut cost_per_share, &estimate.shares);
    arithmetic.add(&mut cost_per_share, &buffer);
    arithmetic.sub(&mut edge, &cost_per_share);
    edge
}

/// Reserve the full worst-case collateral for a five-share paper tranche.
pub fn incremental_entry(
    market: &Market,
    book: &Book,
    bounds: &ProbabilityBounds,
    portfolio: &PaperPortfolio,
    side: Side,
    now_ms: u64,
) -> Result<(PaperPortfolio, Option<BuyEstimate>)> {
    market.check_open(now_ms)?;
    let time = QuoteTime {
        now_ms,
        max_age_ms: MAX_AGE_MS,
    };
    time.check(bounds.as_of_ms)?;
    let spec = market.spec();
    if bounds.condition != spec.condition_id
        || bounds.rule_hash != spec.rule_hash
        || book.token != market.token_for(side)
    {
        return Err(Error::Identity);
    }
    let mut previous = portfolio
        .entries
        .iter()
        .filter(|entry| entry.condition == spec.condition_id);
    let count = previous.clone().count();
    let prior = previous.next_back();
    if prior.is_some_and(|entry| entry.side != side || entry.rule_hash != spec.rule_hash) {
        return Err(Error::Identity);
    }
    if portfolio
        .entries
        .last()
        .is_some_and(|entry| now_ms < entry.entered_ms)
    {
        return Err(Error::Timing);
    }
    let Some(minimum) = MINIMUM_EDGE.get(count) else {
        return Ok((portfolio.clone(), None));
    };
    if portfolio.pending
        || prior.is_some_and(|entry| now_ms - entry.entered_ms < COOLDOWN_MS)
        || spec.end_ms - now_ms <= spec.twap_seconds * 1_000
    {
        return Ok((portfolio.clone(), None));
    }

    let estimate = estimate_buy(market, book, clip(), time)?;
    let edge = edge_after_cost(bounds, side, &estimate, Decimal::from(0u8));
    let mut arithmetic = context(28);
    let mut spent = portfolio.spent;
    arithmetic.add(&mut spent, &estimate.total_cost);
    if edge < literal(minimum)
        || prior.is_some_and(|entry| !widens(edge, entry))
        || spent > portfolio.cash_budget
    {
        return Ok((portfolio.clone(), None));
    }

    let entry = PaperEntry::new(
        spec.condition_id.clone(),
        spec.rule_hash.clone(),
        side,
        now_ms,
        estimate.total_cost,
        clip(),
        Some(edge),
    )?;
    let mut updated = portfolio.clone();
    if updated.entries.len() >= MAX_LEVELS {
        return Err(Error::Portfolio);
    }
    updated.entries.push(entry);
    updated.spent = spent;
    Ok((updated, Some(estimate)))
}
