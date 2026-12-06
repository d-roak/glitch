//! Offline matched spot/short-perpetual carry under separate collateral.

use std::cmp::Ordering;
pub mod market;

use glitch_num::{Dec, NumError, RoundingMode, py_context::PyContext};

const HOUR_MS: u64 = 3_600_000;
const DECIMAL: PyContext = PyContext::default28();

#[derive(Debug, Clone, Copy)]
pub struct Candle {
    pub start_ms: u64,
    pub end_ms: u64,
    pub open: Dec,
    pub high: Dec,
    pub low: Dec,
    pub close: Dec,
    pub volume: Dec,
    pub trades: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct Funding {
    pub time_ms: u64,
    pub rate: Dec,
}

#[derive(Debug, Clone, Copy)]
pub enum FeeSchedule {
    Base,
    Stress,
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub sz_decimals: u8,
    pub fees: FeeSchedule,
    pub credit_funding: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CarryError {
    Precision,
    CandleWindow,
    CandlePrices,
    CandleLiquidity,
    FundingCoverage,
    EntryMinimum,
    PerpEntryCollateral,
    PerpMaintenance,
    CombinedInsolvency,
    SpotExitMinimum,
    PerpExitCollateral,
    Reconciliation,
    Decimal(NumError),
}

impl From<NumError> for CarryError {
    fn from(error: NumError) -> Self {
        Self::Decimal(error)
    }
}

#[derive(Debug)]
pub struct CarryResult {
    pub return_pct: Dec,
    pub drawdown_pct: Dec,
    pub basis_pnl_usdc: Dec,
    pub spot_pnl_usdc: Dec,
    pub perp_pnl_usdc: Dec,
    pub funding_received_usdc: Dec,
    pub fees_usdc: Dec,
    pub quantity: Dec,
    pub entry_ms: u64,
    pub exit_ms: u64,
    pub perp_min_buffer_usdc: Dec,
    pub equity: Vec<Dec>,
    pub final_equity_usdc: Dec,
    pub fee_accounting: &'static str,
    pub funding_accounting: &'static str,
}

impl CarryResult {
    /// Carry results are always research-only.
    ///
    /// ```compile_fail,E0560
    /// use glitch_engine::carry_v1::CarryResult;
    /// fn promote(result: CarryResult) -> CarryResult {
    ///     CarryResult { live_eligible: true, ..result }
    /// }
    /// ```
    pub const fn live_eligible(&self) -> bool {
        false
    }
}

fn lt(left: Dec, right: Dec) -> bool {
    left.compare(&right) == Ordering::Less
}

fn positive(value: Dec, zero: Dec) -> bool {
    // Decimal zero may carry either sign and any input exponent.
    value.compare(&zero) == Ordering::Greater
}

fn lower(left: Dec, right: Dec) -> Dec {
    if lt(right, left) { right } else { left }
}

fn validate_candle(bar: &Candle, zero: Dec) -> Result<(), CarryError> {
    if ![bar.open, bar.high, bar.low, bar.close]
        .into_iter()
        .all(|price| positive(price, zero))
        || lt(bar.open, bar.low)
        || lt(bar.close, bar.low)
        || lt(bar.high, bar.open)
        || lt(bar.high, bar.close)
    {
        return Err(CarryError::CandlePrices);
    }
    if !positive(bar.volume, zero) || bar.trades == 0 {
        return Err(CarryError::CandleLiquidity);
    }
    Ok(())
}

fn validate(spot: &[Candle], perp: &[Candle], funding: &[Funding]) -> Result<(), CarryError> {
    if !(2..=5000).contains(&spot.len()) || spot.len() != perp.len() {
        return Err(CarryError::CandleWindow);
    }
    if funding.len() != spot.len() {
        return Err(CarryError::FundingCoverage);
    }
    let zero = Dec::parse("0")?;
    let mut hour = spot.first().ok_or(CarryError::CandleWindow)?.start_ms;
    if !hour.is_multiple_of(HOUR_MS) {
        return Err(CarryError::CandleWindow);
    }
    for ((spot_bar, perp_bar), event) in spot.iter().zip(perp).zip(funding) {
        let end = hour.checked_add(HOUR_MS).ok_or(CarryError::CandleWindow)?;
        for bar in [spot_bar, perp_bar] {
            if bar.start_ms != hour || bar.end_ms != end {
                return Err(CarryError::CandleWindow);
            }
            validate_candle(bar, zero)?;
        }
        if !(hour..end).contains(&event.time_ms) {
            return Err(CarryError::FundingCoverage);
        }
        hour = end;
    }
    Ok(())
}

struct ShortAccount {
    quantity: Dec,
    entry: Dec,
    cash: Dec,
    min_buffer: Dec,
}

impl ShortAccount {
    fn pnl(&self, mark: Dec) -> Result<Dec, NumError> {
        DECIMAL.mul(&self.quantity, &DECIMAL.sub(&self.entry, &mark)?)
    }

    fn check_marks(&mut self, marks: &[Dec]) -> Result<(), CarryError> {
        let zero = Dec::parse("0")?;
        let maintenance_rate = Dec::parse("0.1")?;
        for mark in marks {
            let notional = DECIMAL.mul(&self.quantity, mark)?;
            let maintenance = DECIMAL.mul(&notional, &maintenance_rate)?;
            let marked_cash = DECIMAL.add(&self.cash, &self.pnl(*mark)?)?;
            let buffer = DECIMAL.sub(&marked_cash, &maintenance)?;
            if !positive(buffer, zero) {
                return Err(CarryError::PerpMaintenance);
            }
            self.min_buffer = lower(self.min_buffer, buffer);
        }
        Ok(())
    }

    fn combined_equity(&self, spot: Dec, perp: Dec) -> Result<Dec, CarryError> {
        let spot_value = DECIMAL.mul(&self.quantity, &spot)?;
        let equity = DECIMAL.add(&DECIMAL.add(&self.cash, &spot_value)?, &self.pnl(perp)?)?;
        if !positive(equity, Dec::parse("0")?) {
            return Err(CarryError::CombinedInsolvency);
        }
        Ok(equity)
    }
}

struct Costs {
    spot_rate: Dec,
    perp_rate: Dec,
    buy_multiplier: Dec,
    sell_multiplier: Dec,
}

impl Costs {
    fn new(schedule: FeeSchedule) -> Result<Self, NumError> {
        let (spot, perp, slippage) = match schedule {
            FeeSchedule::Base => ("0.0007", "0.00045", "0.0002"),
            FeeSchedule::Stress => ("0.0014", "0.0009", "0.001"),
        };
        let one = Dec::parse("1")?;
        let slippage = Dec::parse(slippage)?;
        Ok(Self {
            spot_rate: Dec::parse(spot)?,
            perp_rate: Dec::parse(perp)?,
            buy_multiplier: DECIMAL.add(&one, &slippage)?,
            sell_multiplier: DECIMAL.sub(&one, &slippage)?,
        })
    }
}

/// Evaluate one hourly window. The caller supplies normalized closed candles
/// and funding; market metadata and cached-file provenance belong at input.
pub fn simulate(
    spot: &[Candle],
    perp: &[Candle],
    funding: &[Funding],
    options: Options,
) -> Result<CarryResult, CarryError> {
    if options.sz_decimals > 6 {
        return Err(CarryError::Precision);
    }
    validate(spot, perp, funding)?;
    let (Some(first_spot), Some(first_perp), Some(last_spot), Some(last_perp)) =
        (spot.first(), perp.first(), spot.last(), perp.last())
    else {
        return Err(CarryError::CandleWindow);
    };
    let costs = Costs::new(options.fees)?;
    let zero = Dec::parse("0")?;
    let one = Dec::parse("1")?;
    let capital = Dec::parse("100")?;
    let minimum = Dec::parse("10")?;
    let spot_entry = DECIMAL.mul(&first_spot.open, &costs.buy_multiplier)?;
    let perp_entry = DECIMAL.mul(&first_perp.open, &costs.sell_multiplier)?;
    let unit_cost = DECIMAL.mul(&spot_entry, &DECIMAL.add(&one, &costs.spot_rate)?)?;
    let quantity = DECIMAL.quantize(
        &DECIMAL.div(&Dec::parse("25")?, &unit_cost)?,
        -i32::from(options.sz_decimals),
        RoundingMode::Down,
    )?;
    let spot_notional = DECIMAL.mul(&quantity, &spot_entry)?;
    let perp_notional = DECIMAL.mul(&quantity, &perp_entry)?;
    if !positive(quantity, zero) || lt(spot_notional, minimum) || lt(perp_notional, minimum) {
        return Err(CarryError::EntryMinimum);
    }
    let spot_fee = DECIMAL.mul(&spot_notional, &costs.spot_rate)?;
    let perp_fee = DECIMAL.mul(&perp_notional, &costs.perp_rate)?;
    let entry_fees = DECIMAL.add(&spot_fee, &perp_fee)?;
    let cash = DECIMAL.sub(&DECIMAL.sub(&capital, &spot_notional)?, &entry_fees)?;
    if lt(cash, perp_notional) {
        return Err(CarryError::PerpEntryCollateral);
    }
    let mut short = ShortAccount {
        quantity,
        entry: perp_entry,
        cash,
        min_buffer: cash,
    };
    let entry_ms = first_spot.start_ms;
    let exit_ms = last_spot.start_ms;
    let mut received = zero;
    let mut equity = vec![
        capital,
        short.combined_equity(first_spot.open, first_perp.open)?,
    ];
    for ((spot_bar, perp_bar), event) in spot.iter().zip(perp).zip(funding) {
        let terminal = spot_bar.start_ms == exit_ms;
        let marks: &[Dec] = if terminal {
            &[perp_bar.open]
        } else {
            &[perp_bar.open, perp_bar.high, perp_bar.close]
        };
        short.check_marks(marks)?;
        if entry_ms < event.time_ms && event.time_ms <= exit_ms {
            let notional = DECIMAL.mul(&quantity, &perp_bar.open)?;
            let payment = DECIMAL.mul(&notional, &event.rate)?;
            let payment = if options.credit_funding {
                payment
            } else {
                lower(zero, payment)
            };
            received = DECIMAL.add(&received, &payment)?;
            short.cash = DECIMAL.add(&short.cash, &payment)?;
            short.check_marks(marks)?;
        }
        if !terminal {
            equity.push(short.combined_equity(spot_bar.close, perp_bar.close)?);
        }
    }

    let spot_exit = DECIMAL.mul(&last_spot.open, &costs.sell_multiplier)?;
    let perp_exit = DECIMAL.mul(&last_perp.open, &costs.buy_multiplier)?;
    let spot_proceeds = DECIMAL.mul(&quantity, &spot_exit)?;
    if lt(spot_proceeds, minimum) {
        return Err(CarryError::SpotExitMinimum);
    }
    let spot_exit_fee = DECIMAL.mul(&spot_proceeds, &costs.spot_rate)?;
    let perp_exit_fee = DECIMAL.mul(&DECIMAL.mul(&quantity, &perp_exit)?, &costs.perp_rate)?;
    let spot_pnl = DECIMAL.mul(&quantity, &DECIMAL.sub(&spot_exit, &spot_entry)?)?;
    let perp_pnl = short.pnl(perp_exit)?;
    let perp_final_cash = DECIMAL.sub(&DECIMAL.add(&short.cash, &perp_pnl)?, &perp_exit_fee)?;
    if !positive(perp_final_cash, zero) {
        return Err(CarryError::PerpExitCollateral);
    }
    let final_equity = DECIMAL.sub(
        &DECIMAL.add(&perp_final_cash, &spot_proceeds)?,
        &spot_exit_fee,
    )?;
    let fees = DECIMAL.add(&entry_fees, &DECIMAL.add(&spot_exit_fee, &perp_exit_fee)?)?;
    let basis_pnl = DECIMAL.add(&spot_pnl, &perp_pnl)?;
    let reconciled = DECIMAL.sub(
        &DECIMAL.add(&DECIMAL.add(&capital, &basis_pnl)?, &received)?,
        &fees,
    )?;
    let difference = DECIMAL.sub(&final_equity, &reconciled)?;
    if lt(difference, Dec::parse("-1e-18")?) || lt(Dec::parse("1e-18")?, difference) {
        return Err(CarryError::Reconciliation);
    }
    if !positive(final_equity, zero) {
        return Err(CarryError::CombinedInsolvency);
    }
    equity.push(final_equity);
    let mut peak = capital;
    let mut drawdown = zero;
    for value in &equity {
        if lt(peak, *value) {
            peak = *value;
        }
        drawdown = lower(
            drawdown,
            DECIMAL.mul(&DECIMAL.sub(&DECIMAL.div(value, &peak)?, &one)?, &capital)?,
        );
    }
    Ok(CarryResult {
        return_pct: DECIMAL.mul(
            &DECIMAL.sub(&DECIMAL.div(&final_equity, &capital)?, &one)?,
            &capital,
        )?,
        drawdown_pct: drawdown,
        basis_pnl_usdc: basis_pnl,
        spot_pnl_usdc: spot_pnl,
        perp_pnl_usdc: perp_pnl,
        funding_received_usdc: received,
        fees_usdc: fees,
        quantity,
        entry_ms,
        exit_ms,
        perp_min_buffer_usdc: lower(short.min_buffer, perp_final_cash),
        equity,
        final_equity_usdc: final_equity,
        fee_accounting: "USDC_equivalent_proxy_not_feeToken_or_net_spot_inventory_reconstruction",
        funding_accounting: "perpetual_candle_open_oracle_price_proxy",
    })
}
