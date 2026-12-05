from dataclasses import replace
from decimal import Decimal as D

import pytest

from quant.polymarket import estimate_buy, fee_for
from quant.polymarket_regime import ContractEvidence, StudyDeclaration, assert_single_regime, regime_for
from quant.polymarket_research import _book, _market, synthetic_regime

AFTER_REFORM = 1795219200000  # 2026-11-21 00:00 UTC


@pytest.mark.parametrize(
    ("rate", "ask", "fee", "rounded", "total"),
    [
        ("0.07", "0.50", "0.0175", "0.01750", "0.51750"),
        ("0.05", "0.50", "0.0125", "0.01250", "0.51250"),
        ("0.01", "0.50", "0.0025", "0.00250", "0.50250"),
        ("0.07", "0.95", "0.003325", "0.00333", "0.95333"),
        ("0.05", "0.95", "0.002375", "0.00238", "0.95238"),
        ("0.01", "0.95", "0.000475", "0.00048", "0.95048"),
    ],
)
def test_fee_and_cost(rate: str, ask: str, fee: str, rounded: str, total: str) -> None:
    market = replace(_market("BTC", 300, 1, synthetic_regime(300, D(rate))), min_shares=D(1))
    # A 100-share level makes the unrounded per-share amount observable.
    assert fee_for(market, D(100), D(ask)) / 100 == D(fee)
    assert fee_for(market, D(1), D(ask)) == D(rounded)
    assert estimate_buy(market, _book(market, "up", ask), D(1), now_ms=20_000).total_cost == D(total)


def test_pooling_requires_a_declared_covariate_and_all_tags() -> None:
    low = synthetic_regime(300, D("0.01"))
    high = synthetic_regime(300, D("0.07"))
    assert_single_regime((low, low), StudyDeclaration((low,), ()))
    with pytest.raises(ValueError, match="covariate"):
        assert_single_regime((low, high), StudyDeclaration((low, high), ()))
    assert_single_regime((low, high), StudyDeclaration((low, high), ("regime",)))
    with pytest.raises(ValueError, match="undeclared"):
        assert_single_regime((low, high), StudyDeclaration((low,), ("regime",)))
    with pytest.raises(ValueError, match="regime"):
        StudyDeclaration((), ())


def test_observed_regime_requires_dated_condition_evidence() -> None:
    market = _market("ETH", 300, 1, synthetic_regime(300, D("0.01")))
    market = replace(market, start_ms=AFTER_REFORM, end_ms=AFTER_REFORM + 300_000)
    evidence = ContractEvidence(
        condition_id=market.condition_id,
        fee_rate=D("0.01"),
        fee_exponent=1,
        protocol_generation="ctf_v1",
        effective_from_ms=AFTER_REFORM,
        effective_until_ms=AFTER_REFORM + 300_000,
        source_url="https://docs.polymarket.com/market-data/market-details",
    )
    tag = regime_for(market, AFTER_REFORM, evidence=evidence)
    assert (tag.fee_rate, tag.fee_exponent, tag.taker_delay_ms) == (D("0.01"), 1, 150)
    assert tag.exchange_generation == "clob_v2/ctf_v1"
    with pytest.raises(ValueError, match="fee"):
        regime_for(market, AFTER_REFORM)
    with pytest.raises(ValueError, match="timestamp"):
        regime_for(market, AFTER_REFORM - 1, evidence=evidence)
    with pytest.raises(ValueError, match="timestamp"):
        regime_for(market, AFTER_REFORM + 300_000, evidence=evidence)
    with pytest.raises(ValueError, match="fee"):
        regime_for(market, AFTER_REFORM, evidence=replace(evidence, fee_rate=D("0.05")))
    with pytest.raises(ValueError, match="condition"):
        regime_for(market, AFTER_REFORM, evidence=replace(evidence, condition_id="0x" + "0" * 64))
    with pytest.raises(ValueError, match="interval"):
        replace(market, end_ms=market.start_ms + 60_000)
    with pytest.raises(ValueError, match="asset"):
        replace(market, asset="DOGE")


def test_scenario_rejects_lossy_decimal_input_at_float_boundary() -> None:
    from quant.polymarket import scenario_up

    market = _market("BTC", 300, 1, synthetic_regime(300, D("0.07")))
    with pytest.raises(ValueError, match="round-trip"):
        scenario_up(
            market,
            futures_price=D("100.5"),
            oracle_price=D("100.4"),
            futures_source_ms=20_000,
            oracle_source_ms=20_000,
            now_ms=20_000,
            volatility_per_sqrt_second=D("0.0300000000000000000001"),
            basis_uncertainty=D("0.2"),
            twap_uncertainty=D("0.1"),
            probability_uncertainty=D("0.05"),
        )
