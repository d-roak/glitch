//! Offline next-open accounting for the hourly directional batch techniques.

use glitch_num::{Dec, NumError, RoundingMode};

const HOUR: u64 = 3_600_000;
const SCALE: i32 = -24;
const ROUND: RoundingMode = RoundingMode::HalfEven;
/// Accounting identity for new study manifests.
pub const ENGINE_ID: &str = "hourly-paper-v1";

#[derive(Clone, Copy, Debug)]
pub struct Bar {
    pub start_ms: u64,
    pub open: Dec,
    pub high: Dec,
    pub low: Dec,
    pub close: Dec,
}

#[derive(Clone, Copy, Debug)]
pub struct Funding {
    pub time_ms: u64,
    pub rate: Dec,
}

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub initial_cash: Dec,
    pub exposure: Dec,
    pub min_notional: Dec,
    pub size_decimals: u8,
    pub fee_bps: Dec,
    pub slippage_bps: Dec,
    pub credit_funding: bool,
}

#[derive(Debug)]
pub struct Fill {
    pub time_ms: u64,
    pub direction: i8,
    pub quantity: Dec,
    pub price: Dec,
    pub fee: Dec,
    pub reduce_only: bool,
}

#[derive(Debug)]
pub struct Replay {
    pub equity: Vec<Dec>,
    pub fills: Vec<Fill>,
    /// Positive values are net debits.
    pub funding_paid: Dec,
    pub skipped_entries: usize,
    pub closed_pnl: Vec<Dec>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid hourly replay inputs")]
    InvalidInput,
    #[error("insolvent paper account")]
    Insolvent,
    #[error(transparent)]
    Numeric(#[from] NumError),
}

struct Position {
    direction: i8,
    quantity: Dec,
    entry: Dec,
    cash_before_entry: Dec,
}

struct Account {
    cash: Dec,
    position: Option<Position>,
    zero: Dec,
    one: Dec,
    fee: Dec,
    slip: Dec,
}

fn product(left: Dec, right: Dec) -> Result<Dec, NumError> {
    left.mul_round(&right, SCALE, ROUND)
}

impl Account {
    fn price(&self, mark: Dec, direction: i8) -> Result<Dec, NumError> {
        let factor = if direction > 0 {
            self.one.checked_add(&self.slip)?
        } else {
            self.one.checked_sub(&self.slip)?
        };
        product(mark, factor)
    }

    fn pnl(&self, position: &Position, mark: Dec) -> Result<Dec, NumError> {
        let delta = if position.direction > 0 {
            mark.checked_sub(&position.entry)?
        } else {
            position.entry.checked_sub(&mark)?
        };
        product(position.quantity, delta)
    }

    fn equity(&self, mark: Dec) -> Result<Dec, Error> {
        let mut equity = self.cash;
        if let Some(position) = &self.position {
            equity = equity.checked_add(&self.pnl(position, mark)?)?;
        }
        if equity.compare(&self.zero).is_le() {
            return Err(Error::Insolvent);
        }
        Ok(equity)
    }

    fn check_extreme(&self, bar: &Bar) -> Result<(), Error> {
        if let Some(position) = &self.position {
            self.equity(if position.direction > 0 {
                bar.low
            } else {
                bar.high
            })?;
        }
        Ok(())
    }

    fn settle(&mut self, mark: Dec, event: &Funding, credit: bool) -> Result<Dec, Error> {
        let Some(position) = &self.position else {
            return Ok(self.zero);
        };
        let signed_rate = if position.direction > 0 {
            event.rate
        } else {
            self.zero.checked_sub(&event.rate)?
        };
        let payment = product(product(position.quantity, mark)?, signed_rate)?;
        if !credit && payment.compare(&self.zero).is_lt() {
            return Ok(self.zero);
        }
        self.cash = self.cash.checked_sub(&payment)?;
        self.equity(mark)?;
        Ok(payment)
    }

    fn transition(
        &mut self,
        bar: &Bar,
        desired: i8,
        config: Config,
        result: &mut Replay,
    ) -> Result<(), Error> {
        if let Some(position) = self.position.take() {
            let direction = -position.direction;
            let price = self.price(bar.open, direction)?;
            let fee = product(product(position.quantity, price)?, self.fee)?;
            self.cash = self
                .cash
                .checked_add(&self.pnl(&position, price)?)?
                .checked_sub(&fee)?;
            self.equity(bar.open)?;
            result
                .closed_pnl
                .push(self.cash.checked_sub(&position.cash_before_entry)?);
            result.fills.push(Fill {
                time_ms: bar.start_ms,
                direction,
                quantity: position.quantity,
                price,
                fee,
                reduce_only: true,
            });
        }
        if desired == 0 {
            return Ok(());
        }
        let price = self.price(bar.open, desired)?;
        let budget = self
            .cash
            .mul_round(&config.exposure, SCALE, RoundingMode::Floor)?;
        let unit_cost = price.mul_round(
            &self.one.checked_add(&self.fee)?,
            SCALE,
            RoundingMode::Ceiling,
        )?;
        let quantity = budget.div_round(
            &unit_cost,
            -i32::from(config.size_decimals),
            RoundingMode::Down,
        )?;
        let notional = product(quantity, price)?;
        if quantity.compare(&self.zero).is_eq() || notional.compare(&config.min_notional).is_lt() {
            result.skipped_entries += 1;
            return Ok(());
        }
        let fee = product(notional, self.fee)?;
        let cash_before_entry = self.cash;
        self.cash = self.cash.checked_sub(&fee)?;
        self.position = Some(Position {
            direction: desired,
            quantity,
            entry: price,
            cash_before_entry,
        });
        self.equity(bar.open)?;
        result.fills.push(Fill {
            time_ms: bar.start_ms,
            direction: desired,
            quantity,
            price,
            fee,
            reduce_only: false,
        });
        Ok(())
    }
}

fn validate(
    bars: &[Bar],
    funding: &[Funding],
    signals: &[i8],
    config: Config,
    account: &Account,
    bps: Dec,
) -> Result<(), Error> {
    let (Some(first), Some(last)) = (bars.first(), bars.last()) else {
        return Err(Error::InvalidInput);
    };
    let end = last.start_ms.checked_add(HOUR).ok_or(Error::InvalidInput)?;
    let zero = account.zero;
    if bars.len() < 2
        || bars.len() != signals.len()
        || signals.iter().any(|signal| !(-1..=1).contains(signal))
        || config.size_decimals > 6
        || [config.initial_cash, config.exposure, config.min_notional]
            .iter()
            .any(|v| v.compare(&zero).is_le())
        || config.exposure.compare(&account.one).is_gt()
        || config.fee_bps.compare(&zero).is_lt()
        || config.slippage_bps.compare(&zero).is_lt()
        || config
            .fee_bps
            .checked_add(&config.slippage_bps)?
            .compare(&bps)
            .is_ge()
    {
        return Err(Error::InvalidInput);
    }

    let mut expected = first.start_ms;
    for bar in bars {
        if bar.start_ms != expected
            || bar.low.compare(&zero).is_le()
            || [bar.open, bar.close]
                .iter()
                .any(|v| v.compare(&bar.low).is_lt() || v.compare(&bar.high).is_gt())
        {
            return Err(Error::InvalidInput);
        }
        expected = expected.checked_add(HOUR).ok_or(Error::InvalidInput)?;
    }
    let mut next = first.start_ms;
    for event in funding {
        if event.time_ms < next || event.time_ms >= end {
            return Err(Error::InvalidInput);
        }
        next = event.time_ms + 1;
    }
    Ok(())
}

/// Replay completed-bar signals at the following open. Boundary funding settles
/// before fills, and the final open closes exposure without opening a new leg.
/// Funding uses the containing open as a mark proxy. This model has no brackets
/// or exchange margin and liquidation mechanics.
pub fn simulate(
    bars: &[Bar],
    funding: &[Funding],
    signals: &[i8],
    config: Config,
) -> Result<Replay, Error> {
    let zero = Dec::parse("0")?;
    let one = Dec::parse("1")?;
    let bps = Dec::parse("10000")?;
    let mut account = Account {
        cash: config.initial_cash,
        position: None,
        zero,
        one,
        fee: config.fee_bps.div_round(&bps, SCALE, ROUND)?,
        slip: config.slippage_bps.div_round(&bps, SCALE, ROUND)?,
    };
    validate(bars, funding, signals, config, &account, bps)?;
    let mut result = Replay {
        equity: vec![config.initial_cash],
        fills: Vec::new(),
        funding_paid: zero,
        skipped_entries: 0,
        closed_pnl: Vec::new(),
    };
    let mut previous = 0;
    let mut prior_signal = 0;
    let mut funding = funding.iter().peekable();
    let mut bars = bars.iter().zip(signals).peekable();
    while let Some((bar, signal)) = bars.next() {
        account.equity(bar.open)?;
        if let Some(event) = funding.next_if(|event| event.time_ms == bar.start_ms) {
            result.funding_paid = result.funding_paid.checked_add(&account.settle(
                bar.open,
                event,
                config.credit_funding,
            )?)?;
        }
        let desired = if bars.peek().is_some() {
            prior_signal
        } else {
            0
        };
        if desired != previous {
            account.transition(bar, desired, config, &mut result)?;
        }
        previous = desired;
        prior_signal = *signal;

        // Extreme prices have no timestamps. Test both before and after the
        // intrabar settlements, so a credit cannot mask prior insolvency.
        account.check_extreme(bar)?;
        while let Some(event) = funding.next_if(|event| event.time_ms < bar.start_ms + HOUR) {
            result.funding_paid = result.funding_paid.checked_add(&account.settle(
                bar.open,
                event,
                config.credit_funding,
            )?)?;
        }
        account.check_extreme(bar)?;
        result.equity.push(account.equity(bar.close)?);
    }
    Ok(result)
}
