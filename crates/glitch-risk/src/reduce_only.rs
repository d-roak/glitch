//! Exposure check for a single exit with no competing open orders.

use glitch_num::{Dec, Qty};

use crate::account::{AccountError, AccountSnapshot, Side, check_bounded};

/// Require a real position, an opposing side and no possibility of crossing zero.
/// Competing open orders make this narrow preflight ineligible.
pub fn check(
    snapshot: &AccountSnapshot,
    symbol: &str,
    side: Side,
    quantity: Qty,
) -> Result<(), AccountError> {
    let invalid =
        || AccountError("exit must reduce an existing position without flipping it".into());
    if !snapshot.orders.is_empty() {
        return Err(AccountError(
            "exit preflight requires no open orders".into(),
        ));
    }
    let position = check_bounded(
        *snapshot.positions.get(symbol).ok_or_else(invalid)?,
        "position",
        false,
    )?;
    let zero = Dec::parse("0")?;
    let available = match side {
        Side::Sell => position,
        Side::Buy => zero.checked_sub(&position)?,
    };
    if quantity.as_dec().compare(&available).is_gt() {
        return Err(invalid());
    }
    Ok(())
}
