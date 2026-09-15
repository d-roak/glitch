from dataclasses import replace
from datetime import UTC, datetime, timedelta
from decimal import Decimal as D

import pytest

from quant.risk import (
    Account,
    Fill,
    Instrument,
    Ledger,
    Order,
    Quote,
    RiskError,
    RiskLimits,
    Side,
    check_order,
)

NOW = datetime(2026, 9, 16, 12, tzinfo=UTC)
ORDER = Order("0x" + "1" * 32, "BTC", "buy", D("0.001"), D("50000"))
INSTRUMENT = Instrument("BTC", 5)
QUOTE = Quote("BTC", D("49999"), D("50001"), NOW)
ACCOUNT = Account(D("1000"), {}, (), {}, D("0"), NOW)
LIMITS = RiskLimits(frozenset({"BTC"}), D("100"), D("200"), D("300"), D("50"), 10, 10, D("0.01"))


def test_accepts_order_within_limits() -> None:
    check_order(ORDER, INSTRUMENT, QUOTE, ACCOUNT, LIMITS, now=NOW)


@pytest.mark.parametrize("value", [D("0"), D("-1"), D("NaN"), D("Infinity")])
@pytest.mark.parametrize("field", ["quantity", "limit_price"])
def test_rejects_invalid_order_numbers(field: str, value: D) -> None:
    request = replace(ORDER, quantity=value) if field == "quantity" else replace(ORDER, limit_price=value)
    with pytest.raises(RiskError):
        check_order(request, INSTRUMENT, QUOTE, ACCOUNT, LIMITS, now=NOW)


@pytest.mark.parametrize("client_id", ["", "0x123", "0x" + "g" * 32, "1" * 32])
def test_rejects_invalid_client_id(client_id: str) -> None:
    with pytest.raises(RiskError, match="client_id"):
        check_order(replace(ORDER, client_id=client_id), INSTRUMENT, QUOTE, ACCOUNT, LIMITS, now=NOW)


def test_rejects_unknown_coin() -> None:
    with pytest.raises(RiskError, match="allowed"):
        check_order(replace(ORDER, coin="ETH"), INSTRUMENT, QUOTE, ACCOUNT, LIMITS, now=NOW)


@pytest.mark.parametrize("age", [-1, 11])
def test_rejects_future_or_stale_quote(age: int) -> None:
    with pytest.raises(RiskError, match="quote"):
        check_order(
            ORDER, INSTRUMENT, replace(QUOTE, observed_at=NOW - timedelta(seconds=age)), ACCOUNT, LIMITS, now=NOW
        )


def test_rejects_stale_account() -> None:
    with pytest.raises(RiskError, match="account"):
        check_order(
            ORDER, INSTRUMENT, QUOTE, replace(ACCOUNT, observed_at=NOW - timedelta(seconds=11)), LIMITS, now=NOW
        )


def test_rejects_naive_timestamp() -> None:
    with pytest.raises(RiskError, match="timezone"):
        check_order(ORDER, INSTRUMENT, QUOTE, ACCOUNT, LIMITS, now=NOW.replace(tzinfo=None))


@pytest.mark.parametrize("equity", [D("0"), D("-1"), D("NaN")])
def test_rejects_invalid_equity(equity: D) -> None:
    with pytest.raises(RiskError, match="equity"):
        check_order(ORDER, INSTRUMENT, QUOTE, replace(ACCOUNT, equity=equity), LIMITS, now=NOW)


def test_outstanding_orders_count_toward_position_cap() -> None:
    account = replace(ACCOUNT, open_orders=(replace(ORDER, client_id="0x" + "2" * 32, quantity=D("0.004")),))
    with pytest.raises(RiskError, match="position"):
        check_order(ORDER, INSTRUMENT, QUOTE, account, LIMITS, now=NOW)


def test_opposing_orders_do_not_net_away_exposure() -> None:
    account = replace(
        ACCOUNT, open_orders=(replace(ORDER, client_id="0x" + "2" * 32, side="sell", quantity=D("0.01")),)
    )
    with pytest.raises(RiskError, match="position"):
        check_order(ORDER, INSTRUMENT, QUOTE, account, LIMITS, now=NOW)


def test_other_positions_count_toward_gross_cap() -> None:
    account = replace(ACCOUNT, positions={"ETH": D("1")}, marks={"ETH": D("300")})
    with pytest.raises(RiskError, match="gross"):
        check_order(ORDER, INSTRUMENT, QUOTE, account, LIMITS, now=NOW)


def test_position_without_mark_is_rejected() -> None:
    with pytest.raises(RiskError, match="mark"):
        check_order(ORDER, INSTRUMENT, QUOTE, replace(ACCOUNT, positions={"ETH": D("1")}), LIMITS, now=NOW)


@pytest.mark.parametrize("account", [replace(ACCOUNT, halted=True), replace(ACCOUNT, daily_pnl=D("-50"))])
def test_halt_or_loss_blocks_new_exposure(account: Account) -> None:
    with pytest.raises(RiskError):
        check_order(ORDER, INSTRUMENT, QUOTE, account, LIMITS, now=NOW)


def test_reduce_only_exit_allowed_despite_halt_loss_and_caps() -> None:
    account = replace(ACCOUNT, positions={"BTC": D("0.1")}, marks={"BTC": D("50000")}, halted=True, daily_pnl=D("-100"))
    order = replace(ORDER, side="sell", quantity=D("0.1"), reduce_only=True)
    check_order(order, INSTRUMENT, QUOTE, account, LIMITS, now=NOW)


@pytest.mark.parametrize("side,quantity", [("buy", D("0.001")), ("sell", D("0.002"))])
def test_reduce_only_cannot_increase_or_flip_position(side: Side, quantity: D) -> None:
    account = replace(ACCOUNT, positions={"BTC": D("0.001")}, marks={"BTC": D("50000")})
    with pytest.raises(RiskError, match="reduce-only"):
        check_order(
            replace(ORDER, side=side, quantity=quantity, reduce_only=True), INSTRUMENT, QUOTE, account, LIMITS, now=NOW
        )


@pytest.mark.parametrize("price", [D("12345.6"), D("0.1234567"), D("1234.56")])
def test_rejects_invalid_perp_price_precision(price: D) -> None:
    quote = replace(QUOTE, bid=price, ask=price)
    with pytest.raises(RiskError, match="precision"):
        check_order(replace(ORDER, limit_price=price), Instrument("BTC", 0), quote, ACCOUNT, LIMITS, now=NOW)


def test_accepts_integer_price_with_more_than_five_digits() -> None:
    price = D("123456")
    check_order(
        replace(ORDER, limit_price=price, quantity=D("0.0001")),
        INSTRUMENT,
        replace(QUOTE, bid=price, ask=price),
        ACCOUNT,
        LIMITS,
        now=NOW,
    )


def test_rejects_invalid_size_precision() -> None:
    with pytest.raises(RiskError, match="quantity precision"):
        check_order(replace(ORDER, quantity=D("0.000001")), INSTRUMENT, QUOTE, ACCOUNT, LIMITS, now=NOW)


def test_rejects_price_far_from_quote() -> None:
    with pytest.raises(RiskError, match="deviation"):
        check_order(replace(ORDER, limit_price=D("52000")), INSTRUMENT, QUOTE, ACCOUNT, LIMITS, now=NOW)


def fill(identifier: str, side: str, quantity: str, price: str, fee: str = "0", timestamp: datetime = NOW) -> Fill:
    return Fill(identifier, "BTC", side, D(quantity), D(price), D(fee), timestamp)  # type: ignore[arg-type]


@pytest.mark.parametrize("opening,closing,expected", [("buy", "sell", D("10")), ("sell", "buy", D("-10"))])
def test_long_and_short_pnl(opening: str, closing: str, expected: D) -> None:
    ledger = Ledger()
    ledger.record_fill(fill("1", opening, "1", "100"))
    ledger.record_fill(fill("2", closing, "1", "110"))
    assert ledger.daily_pnl(NOW) == expected


def test_short_cover_realizes_profit_less_fees() -> None:
    ledger = Ledger()
    ledger.record_fill(fill("1", "sell", "1", "100", "1"))
    ledger.record_fill(fill("2", "buy", "1", "90", "1"))
    assert ledger.daily_pnl(NOW) == D("8")


def test_flip_resets_cost_basis_for_remainder() -> None:
    ledger = Ledger()
    ledger.record_fill(fill("1", "buy", "1", "100"))
    ledger.record_fill(fill("2", "sell", "2", "110"))
    ledger.record_fill(fill("3", "buy", "1", "105"))
    assert ledger.daily_pnl(NOW) == D("15")


def test_duplicate_fill_does_not_change_position() -> None:
    ledger = Ledger()
    trade = fill("1", "buy", "1", "100")
    ledger.record_fill(trade)
    assert ledger.record_fill(trade) is False
    assert ledger.positions["BTC"].quantity == D("1")


def test_conflicting_duplicate_fill_is_rejected() -> None:
    ledger = Ledger()
    ledger.record_fill(fill("1", "buy", "1", "100"))
    with pytest.raises(RiskError, match="conflicting"):
        ledger.record_fill(fill("1", "buy", "2", "100"))


def test_daily_pnl_rolls_over_without_a_new_fill() -> None:
    ledger = Ledger()
    ledger.record_fill(fill("1", "buy", "1", "100", "1"))
    assert ledger.daily_pnl(NOW + timedelta(days=1)) == D("0")


def test_rejects_out_of_order_fills() -> None:
    ledger = Ledger()
    ledger.record_fill(fill("1", "buy", "1", "100"))
    with pytest.raises(RiskError, match="chronological"):
        ledger.record_fill(fill("2", "sell", "1", "110", timestamp=NOW - timedelta(seconds=1)))
