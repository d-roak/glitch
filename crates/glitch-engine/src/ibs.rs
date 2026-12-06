//! Offline daily IBS accounting for pairs selected by the signal technique.
//! Each leg supplies 24 holding candles and the candle at the exit open.

use std::cmp::Ordering;

use glitch_num::{Dec, NumError, RoundingMode, py_context::PyContext};

const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Market {
    Btc,
    Eth,
    Sol,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scenario {
    Base,
    Stress,
}

#[derive(Clone, Copy, Debug)]
pub struct Bar {
    pub start_ms: u64,
    pub open: Dec,
    pub high: Dec,
    pub low: Dec,
    pub close: Dec,
    pub funding_ms: u64,
    pub funding_rate: Dec,
}

#[derive(Clone, Debug)]
pub struct Leg {
    pub market: Market,
    pub size_decimals: u8,
    pub bars: [Bar; 25],
}

/// A unique long and short selected from a completed UTC day. The caller
/// retains flat decisions (zero range or tied ranks) in its signal report.
#[derive(Clone, Debug)]
pub struct Day {
    pub decision_ms: u64,
    pub delay_hours: u8,
    pub long: Leg,
    pub short: Leg,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    InvalidDay,
    Insolvent,
    Numeric(NumError),
}

impl From<NumError> for Error {
    fn from(error: NumError) -> Self {
        Self::Numeric(error)
    }
}

#[derive(Debug)]
pub enum DayStatus {
    BelowMinimum,
    Imbalanced,
    Traded { net_pnl: Dec },
}

#[derive(Debug)]
pub struct DayRecord {
    pub decision_ms: u64,
    pub entry_ms: u64,
    pub exit_ms: u64,
    pub long: Market,
    pub short: Market,
    pub long_quantity: Dec,
    pub short_quantity: Dec,
    pub status: DayStatus,
}

#[derive(Debug)]
pub struct IbsResult {
    pub equity: Vec<Dec>,
    pub fees: Dec,
    pub funding_paid: Dec,
    pub days: Vec<DayRecord>,
}

/// Replay chronologically selected pairs with independent cash sleeves.
/// Only after both legs exit does their combined cash fund another day.
pub fn ibs_v1(days: &[Day], scenario: Scenario) -> Result<IbsResult, Error> {
    let ctx = PyContext::default28();
    let zero = Dec::parse("0")?;
    let one = Dec::parse("1")?;
    let mut capital = Dec::parse("100")?;
    let mut result = IbsResult {
        equity: vec![capital],
        fees: zero,
        funding_paid: zero,
        days: Vec::new(),
    };
    let (fee, slip) = match scenario {
        Scenario::Base => (Dec::parse(".00045")?, Dec::parse(".0002")?),
        Scenario::Stress => (Dec::parse(".0009")?, Dec::parse(".001")?),
    };
    let mut previous_exit = 0;
    for day in days {
        let (entry, exit) = validate_day(day, previous_exit, zero)?;
        previous_exit = exit;
        let sleeve = ctx.div(&capital, &Dec::parse("2")?)?;
        let budget = ctx.mul(&sleeve, &Dec::parse(".5")?)?;
        let long = Entry::price_and_size(&day.long, one, budget, fee, slip)?;
        let short = Entry::price_and_size(&day.short, Dec::parse("-1")?, budget, fee, slip)?;
        let mut record = DayRecord {
            decision_ms: day.decision_ms,
            entry_ms: entry,
            exit_ms: exit,
            long: day.long.market,
            short: day.short.market,
            long_quantity: long.quantity,
            short_quantity: short.quantity,
            status: DayStatus::BelowMinimum,
        };
        let (smaller, larger) = if long.notional.compare(&short.notional).is_lt() {
            (long.notional, short.notional)
        } else {
            (short.notional, long.notional)
        };
        if smaller.compare(&Dec::parse("10")?).is_lt() {
            result.days.push(record);
            continue;
        }
        let imbalance = ctx.div(&ctx.sub(&larger, &smaller)?, &larger)?;
        if imbalance.compare(&Dec::parse(".05")?).is_gt() {
            record.status = DayStatus::Imbalanced;
            result.days.push(record);
            continue;
        }

        let long = run_leg(&day.long, long, sleeve, fee, slip, scenario)?;
        let short = run_leg(&day.short, short, sleeve, fee, slip, scenario)?;
        for (left, right) in long.equity.iter().zip(short.equity.iter()) {
            result.equity.push(ctx.add(left, right)?);
        }
        let ending = ctx.add(&long.cash, &short.cash)?;
        record.status = DayStatus::Traded {
            net_pnl: ctx.sub(&ending, &capital)?,
        };
        capital = ending;
        let fees = [
            long.entry_fee,
            long.exit_fee,
            short.entry_fee,
            short.exit_fee,
        ]
        .iter()
        .try_fold(zero, |total, fee| ctx.add(&total, fee))?;
        result.fees = ctx.add(&result.fees, &fees)?;
        result.funding_paid = ctx.add(
            &result.funding_paid,
            &ctx.add(&long.funding, &short.funding)?,
        )?;
        result.days.push(record);
    }
    Ok(result)
}

fn validate_day(day: &Day, previous_exit: u64, zero: Dec) -> Result<(u64, u64), Error> {
    if day.decision_ms < DAY
        || !day.decision_ms.is_multiple_of(DAY)
        || day.delay_hours > 1
        || day.long.market == day.short.market
    {
        return Err(Error::InvalidDay);
    }
    let entry = day
        .decision_ms
        .checked_add(u64::from(day.delay_hours) * HOUR)
        .ok_or(Error::InvalidDay)?;
    let exit = entry.checked_add(DAY).ok_or(Error::InvalidDay)?;
    if entry < previous_exit || exit.checked_add(HOUR).is_none() {
        return Err(Error::InvalidDay);
    }
    for leg in [&day.long, &day.short] {
        if leg.size_decimals > 6 {
            return Err(Error::InvalidDay);
        }
        let mut start = entry;
        for bar in &leg.bars {
            let end = start + HOUR;
            if bar.start_ms != start
                || !(start..end).contains(&bar.funding_ms)
                || bar.low.compare(&zero) != Ordering::Greater
                || [bar.open, bar.close].iter().any(|price| {
                    price.compare(&bar.low).is_lt() || price.compare(&bar.high).is_gt()
                })
            {
                return Err(Error::InvalidDay);
            }
            start = end;
        }
    }
    Ok((entry, exit))
}

struct Entry {
    direction: Dec,
    price: Dec,
    quantity: Dec,
    notional: Dec,
}

impl Entry {
    fn price_and_size(
        leg: &Leg,
        direction: Dec,
        budget: Dec,
        fee: Dec,
        slip: Dec,
    ) -> Result<Self, Error> {
        let ctx = PyContext::default28();
        let mark = leg.bars.first().ok_or(Error::InvalidDay)?.open;
        let one = Dec::parse("1")?;
        let price = ctx.mul(&mark, &ctx.add(&one, &ctx.mul(&direction, &slip)?)?)?;
        let cost = ctx.mul(&price, &ctx.add(&one, &fee)?)?;
        let quantity = ctx.quantize(
            &ctx.div(&budget, &cost)?,
            -i32::from(leg.size_decimals),
            RoundingMode::Down,
        )?;
        let notional = ctx.mul(&quantity, &price)?;
        Ok(Self {
            direction,
            price,
            quantity,
            notional,
        })
    }
}

struct Sleeve {
    cash: Dec,
    position: Dec,
    entry_price: Dec,
    funding: Dec,
}

impl Sleeve {
    fn equity(&self, mark: Dec) -> Result<Dec, Error> {
        let ctx = PyContext::default28();
        let pnl = ctx.mul(&self.position, &ctx.sub(&mark, &self.entry_price)?)?;
        let equity = ctx.add(&self.cash, &pnl)?;
        if equity.compare(&Dec::parse("0")?).is_gt() {
            Ok(equity)
        } else {
            Err(Error::Insolvent)
        }
    }

    fn settle(&mut self, bar: &Bar, scenario: Scenario) -> Result<(), Error> {
        let ctx = PyContext::default28();
        let zero = Dec::parse("0")?;
        let mut payment = ctx.mul(&ctx.mul(&self.position, &bar.open)?, &bar.funding_rate)?;
        if scenario == Scenario::Stress && !payment.compare(&zero).is_gt() {
            payment = zero;
        }
        self.funding = ctx.add(&self.funding, &payment)?;
        self.cash = ctx.sub(&self.cash, &payment)?;
        self.equity(bar.open)?;
        Ok(())
    }
}

struct LegResult {
    cash: Dec,
    equity: Vec<Dec>,
    entry_fee: Dec,
    exit_fee: Dec,
    funding: Dec,
}

fn run_leg(
    leg: &Leg,
    entry: Entry,
    capital: Dec,
    fee: Dec,
    slip: Dec,
    scenario: Scenario,
) -> Result<LegResult, Error> {
    let ctx = PyContext::default28();
    let zero = Dec::parse("0")?;
    let one = Dec::parse("1")?;
    let entry_fee = ctx.mul(&entry.notional, &fee)?;
    let mut sleeve = Sleeve {
        cash: ctx.sub(&capital, &entry_fee)?,
        position: ctx.mul(&entry.direction, &entry.quantity)?,
        entry_price: entry.price,
        funding: zero,
    };
    let mut equity = Vec::with_capacity(leg.bars.len());
    let (exit, holding) = leg.bars.split_last().ok_or(Error::InvalidDay)?;
    for (index, bar) in holding.iter().enumerate() {
        sleeve.equity(bar.open)?;
        let boundary = bar.funding_ms == bar.start_ms;
        if boundary && index != 0 {
            sleeve.settle(bar, scenario)?;
        }
        let adverse = if entry.direction.compare(&zero).is_gt() {
            bar.low
        } else {
            bar.high
        };
        sleeve.equity(adverse)?;
        if !boundary {
            sleeve.settle(bar, scenario)?;
            sleeve.equity(adverse)?;
        }
        equity.push(sleeve.equity(bar.close)?);
    }
    sleeve.equity(exit.open)?;
    if exit.funding_ms == exit.start_ms {
        sleeve.settle(exit, scenario)?;
    }
    let price = ctx.mul(
        &exit.open,
        &ctx.sub(&one, &ctx.mul(&entry.direction, &slip)?)?,
    )?;
    let pnl = ctx.mul(&sleeve.position, &ctx.sub(&price, &entry.price)?)?;
    let exit_fee = ctx.mul(&ctx.mul(&entry.quantity, &price)?, &fee)?;
    let cash = ctx.sub(&ctx.add(&sleeve.cash, &pnl)?, &exit_fee)?;
    if !cash.compare(&zero).is_gt() {
        return Err(Error::Insolvent);
    }
    equity.push(cash);
    Ok(LegResult {
        cash,
        equity,
        entry_fee,
        exit_fee,
        funding: sleeve.funding,
    })
}
