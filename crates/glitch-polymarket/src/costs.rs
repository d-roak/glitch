use super::{
    Decimal, Error, Market, MarketSpec, Result, context, fee_for, literal, one, validate_decimal,
};

/// Identifies the accounting convention used by this research grid.
pub const COST_GRID_ENGINE_ID: &str = "polymarket-cost-grid-v1";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CostRole {
    Taker,
    /// Explicit collateral amounts per share, conditional on a maker fill.
    MakerAssumption {
        fee_per_share: Decimal,
        adverse_selection: Decimal,
    },
}

impl CostRole {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Taker => "taker",
            Self::MakerAssumption { .. } => "assumption",
        }
    }
}

/// A single-regime declaration covering every interior market tick at each expiry.
/// The caller supplies the identifier from its regime evidence.
#[derive(Debug)]
pub struct CostGrid<'a> {
    market: &'a Market,
    regime_tag: &'a str,
    expiries_ms: Vec<u64>,
    half_spread: Decimal,
    buffer: Decimal,
    role: CostRole,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CostRow {
    pub expiry_ms: u64,
    pub price: Decimal,
    pub role: CostRole,
    pub outcome: Result<CostMetrics>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CostMetrics {
    pub fee_per_share: Decimal,
    pub minimum_calibration_edge: Decimal,
    pub break_even: Decimal,
    pub positive_edge_possible: bool,
}

#[derive(Debug)]
pub struct CostReport<'a> {
    pub engine_id: &'static str,
    pub regime_tag: &'a str,
    pub market: &'a MarketSpec,
    pub half_spread: Decimal,
    pub buffer: Decimal,
    pub rows: Vec<CostRow>,
}

impl<'a> CostGrid<'a> {
    /// Expiries are in ascending milliseconds remaining, within the contract duration.
    /// The reference price is the hypothetical execution price on either path.
    pub fn new(
        market: &'a Market,
        regime_tag: &'a str,
        expiries_ms: Vec<u64>,
        half_spread: Decimal,
        buffer: Decimal,
        role: CostRole,
    ) -> Result<Self> {
        if regime_tag.trim().is_empty() {
            return Err(Error::Rules);
        }
        let duration = market.spec().end_ms - market.spec().start_ms;
        if expiries_ms.is_empty()
            || expiries_ms.len() > 32
            || expiries_ms.first() == Some(&0)
            || expiries_ms
                .iter()
                .zip(expiries_ms.iter().skip(1))
                .any(|(left, right)| left >= right)
            || expiries_ms.last().is_some_and(|&expiry| expiry > duration)
        {
            return Err(Error::Timing);
        }
        validate_decimal(half_spread, false)?;
        if half_spread > literal("0.5") {
            return Err(Error::Book);
        }
        validate_buffer(buffer)?;
        if let CostRole::MakerAssumption {
            fee_per_share,
            adverse_selection,
        } = role
        {
            for charge in [fee_per_share, adverse_selection] {
                validate_decimal(charge, false)?;
                if charge > one() {
                    return Err(Error::Rules);
                }
            }
        }
        Ok(Self {
            market,
            regime_tag,
            expiries_ms,
            half_spread,
            buffer,
            role,
        })
    }

    pub fn evaluate(&self) -> CostReport<'a> {
        let tick = self.market.spec().tick_size;
        let mut arithmetic = context(60);
        let mut rows = Vec::new();
        for &expiry_ms in &self.expiries_ms {
            let mut price = tick;
            while price < one() {
                rows.push(CostRow {
                    expiry_ms,
                    price,
                    role: self.role,
                    outcome: self.metrics(price),
                });
                arithmetic.add(&mut price, &tick);
            }
        }
        CostReport {
            engine_id: COST_GRID_ENGINE_ID,
            regime_tag: self.regime_tag,
            market: self.market.spec(),
            half_spread: self.half_spread,
            buffer: self.buffer,
            rows,
        }
    }

    fn metrics(&self, price: Decimal) -> Result<CostMetrics> {
        let (fee_per_share, adverse_selection) = match self.role {
            CostRole::Taker => (fee_for(self.market, one(), price)?, Decimal::from(0u8)),
            CostRole::MakerAssumption {
                fee_per_share,
                adverse_selection,
            } => (fee_per_share, adverse_selection),
        };
        let mut arithmetic = context(60);
        let mut break_even = price;
        for charge in [fee_per_share, adverse_selection, self.buffer] {
            arithmetic.add(&mut break_even, &charge);
        }
        let mut minimum_calibration_edge = fee_per_share;
        arithmetic.add(&mut minimum_calibration_edge, &self.half_spread);
        Ok(CostMetrics {
            fee_per_share,
            minimum_calibration_edge,
            break_even,
            positive_edge_possible: break_even < one(),
        })
    }
}

pub(super) fn validate_buffer(buffer: Decimal) -> Result<()> {
    validate_decimal(buffer, false)?;
    if buffer > one() {
        return Err(Error::Buffer);
    }
    Ok(())
}
