use dec::Rounding;

use crate::{
    ArbitragePlan, Book, BuyEstimate, Decimal, Error, Market, PlanKind, QuoteTime, Result,
    complete_set, context, fee_for, literal, one, threshold_dominance, validate_decimal,
};

pub const EXECUTION_RISK_ENGINE_ID: &str = "polymarket_pair_execution_risk_v1";

/// Unconditional outcome probabilities for a single paired attempt.
/// The three settled outcomes are exclusive. A revert can overlap either
/// one-leg outcome, charging both the unwind loss and the incremental revert
/// cost. Attempts with no settlement and no revert contribute zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RiskPoint {
    pub both_settled: Decimal,
    pub first_only: Decimal,
    pub second_only: Decimal,
    pub reverted: Decimal,
}

impl RiskPoint {
    fn probabilities(self) -> [Decimal; 4] {
        [
            self.both_settled,
            self.first_only,
            self.second_only,
            self.reverted,
        ]
    }
}

/// Each book supplies the ask side for entry and the bid side for unwind.
pub enum PairedBooks<'a> {
    CompleteSet(&'a Market, &'a Book, &'a Book),
    ThresholdDominance((&'a Market, &'a Book), (&'a Market, &'a Book)),
}

pub struct ExecutionRiskGrid {
    points: Vec<RiskPoint>,
    revert_cost: Decimal,
}

#[derive(Debug)]
pub struct ExecutionRiskReport {
    pub engine_id: &'static str,
    pub kind: PlanKind,
    pub condition_ids: [String; 2],
    pub token_ids: [String; 2],
    pub time: QuoteTime,
    pub shares: Decimal,
    pub buffer: Decimal,
    pub revert_cost: Decimal,
    pub pricing: Result<Option<ExecutionRiskPricing>>,
    pub rows: Vec<ExecutionRiskRow>,
}

#[derive(Debug)]
pub struct ExecutionRiskPricing {
    pub plan: ArbitragePlan,
    pub stranded_loss: [Decimal; 2],
}

#[derive(Debug)]
pub struct ExecutionRiskRow {
    pub point: RiskPoint,
    /// None means the underlying plan failed its payout floor or buffer gate.
    pub expected_value: Result<Option<Decimal>>,
}

impl ExecutionRiskRow {
    pub fn candidate(&self) -> bool {
        matches!(self.expected_value, Ok(Some(value)) if value > Decimal::from(0u8))
    }
}

impl ExecutionRiskGrid {
    /// Declare every sensitivity point and the collateral cost of a
    /// revert before evaluating a book. All inputs and outputs use decimals.
    pub fn new(points: Vec<RiskPoint>, revert_cost: Decimal) -> Result<Self> {
        validate_decimal(revert_cost, false)?;
        if points.is_empty() {
            return Err(Error::Probability);
        }
        let mut keys = std::collections::BTreeSet::new();
        let mut arithmetic = context(60);
        for point in &points {
            let probabilities = point.probabilities();
            for probability in probabilities {
                validate_decimal(probability, false).map_err(|_| Error::Probability)?;
            }
            let mut settled = point.both_settled;
            arithmetic.add(&mut settled, &point.first_only);
            arithmetic.add(&mut settled, &point.second_only);
            let mut both_or_revert = point.both_settled;
            arithmetic.add(&mut both_or_revert, &point.reverted);
            if settled > one()
                || both_or_revert > one()
                || !keys.insert(probabilities.map(dec::OrderedDecimal))
            {
                return Err(Error::Probability);
            }
        }
        Ok(Self {
            points,
            revert_cost,
        })
    }

    /// Keep a row for every declared point, including unavailable and
    /// non-positive outcomes. This evaluates the existing offline pair gate first.
    pub fn evaluate(
        &self,
        books: PairedBooks<'_>,
        shares: Decimal,
        buffer: Decimal,
        time: QuoteTime,
    ) -> ExecutionRiskReport {
        let (kind, markets_and_books, plan) = match books {
            PairedBooks::CompleteSet(market, up, down) => (
                PlanKind::CompleteSet,
                [(market, up), (market, down)],
                complete_set(market, up, down, shares, buffer, time),
            ),
            PairedBooks::ThresholdDominance(low, high) => (
                PlanKind::ThresholdDominance,
                [low, high],
                threshold_dominance(low, high, shares, buffer, time),
            ),
        };
        let [(first_market, first_book), (second_market, second_book)] = markets_and_books;
        let pricing = plan.and_then(|plan| {
            let Some(plan) = plan else { return Ok(None) };
            let [first_buy, second_buy] = &plan.legs;
            let stranded_loss = [
                stranded_loss(first_market, first_book, first_buy)?,
                stranded_loss(second_market, second_book, second_buy)?,
            ];
            Ok(Some(ExecutionRiskPricing {
                plan,
                stranded_loss,
            }))
        });
        let rows = self
            .points
            .iter()
            .map(|&point| ExecutionRiskRow {
                point,
                expected_value: match &pricing {
                    Ok(Some(priced)) => expected_value(point, priced, self.revert_cost).map(Some),
                    Ok(None) => Ok(None),
                    Err(error) => Err(*error),
                },
            })
            .collect();
        ExecutionRiskReport {
            engine_id: EXECUTION_RISK_ENGINE_ID,
            kind,
            condition_ids: markets_and_books.map(|(market, _)| market.spec().condition_id.clone()),
            token_ids: markets_and_books.map(|(_, book)| book.token_id().to_owned()),
            time,
            shares,
            buffer,
            revert_cost: self.revert_cost,
            pricing,
            rows,
        }
    }
}

fn stranded_loss(market: &Market, book: &Book, buy: &BuyEstimate) -> Result<Decimal> {
    let mut remaining = buy.shares;
    let mut loss = buy.total_cost;
    let mut arithmetic = context(60);
    let mut rounding = context(60);
    rounding.set_rounding(Rounding::Floor);
    for level in &book.bids {
        let quantity = if remaining <= level.size {
            remaining
        } else {
            level.size
        };
        let mut proceeds = quantity;
        arithmetic.mul(&mut proceeds, &level.price);
        rounding.quantize(&mut proceeds, &literal("0.000001"));
        arithmetic.sub(&mut loss, &proceeds);
        arithmetic.add(&mut loss, &fee_for(market, quantity, level.price)?);
        arithmetic.sub(&mut remaining, &quantity);
        if remaining.is_zero() {
            return Ok(if loss > Decimal::from(0u8) {
                loss
            } else {
                Decimal::from(0u8)
            });
        }
    }
    Err(Error::ExitDepth)
}

fn expected_value(
    point: RiskPoint,
    pricing: &ExecutionRiskPricing,
    revert_cost: Decimal,
) -> Result<Decimal> {
    let mut arithmetic = context(60);
    let mut value = pricing.plan.net_floor;
    arithmetic.mul(&mut value, &point.both_settled);
    let [first_loss, second_loss] = pricing.stranded_loss;
    for (mut cost, probability) in [
        (first_loss, point.first_only),
        (second_loss, point.second_only),
        (revert_cost, point.reverted),
    ] {
        arithmetic.mul(&mut cost, &probability);
        arithmetic.sub(&mut value, &cost);
    }
    if !value.is_finite() || arithmetic.status().inexact() {
        return Err(Error::Decimal);
    }
    Ok(value)
}
