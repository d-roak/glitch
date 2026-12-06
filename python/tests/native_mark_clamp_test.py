from decimal import Decimal

import pytest
from glitch.models.native_mark_clamp import (
    ClampBand,
    clamp_band,
    diagnose_snapshot,
    parse_native_snapshot,
)


@pytest.mark.parametrize(
    ("fraction", "expected"),
    [
        ("0", ("100", "100")),
        ("0.2", ("80", "120")),
        ("0.9", ("10", "190")),
        ("1.5", ("10", "250")),
        ("0.125", ("88", "112")),
    ],
)
def test_band_saturates_only_on_the_downside(fraction: str, expected: tuple[str, str]) -> None:
    assert clamp_band(Decimal("100"), Decimal(fraction), price_decimals=0, external_perp=True) == ClampBand(
        Decimal(expected[0]), Decimal(expected[1])
    )


def test_zero_reference_and_missing_fraction_have_no_band() -> None:
    assert clamp_band(Decimal("0"), Decimal("0.2"), price_decimals=0, external_perp=True) is None
    assert clamp_band(Decimal("100"), None, price_decimals=0, external_perp=True) is None


@pytest.mark.parametrize("fraction", ["NaN", "Infinity", "-0.01"])
def test_invalid_fraction_is_rejected(fraction: str) -> None:
    with pytest.raises(ValueError, match="fraction"):
        clamp_band(Decimal("100"), Decimal(fraction), price_decimals=0, external_perp=True)


def snapshot() -> dict[str, object]:
    return {
        "dex": "",
        "asset": "BTC",
        "oraclePx": "100",
        "markPx": "85",
        "fundingClamp": "0.1",
        "priceDecimals": 0,
    }


@pytest.mark.parametrize(
    "fields",
    [
        {"dex": "xyz"},
        {"asset": "xyz:XYZ"},
        {"oraclePx": 100},
        {"markPx": "0"},
        {"priceDecimals": True},
        {"extra": "unknown"},
    ],
)
def test_snapshot_rejects_invalid_or_unknown_fields(fields: dict[str, object]) -> None:
    with pytest.raises(ValueError):
        parse_native_snapshot(snapshot() | fields)


def test_absent_override_cannot_create_a_proxy_diagnostic() -> None:
    fields = snapshot()
    del fields["fundingClamp"]
    assert diagnose_snapshot(parse_native_snapshot(fields)) is None
    assert diagnose_snapshot(parse_native_snapshot(fields | {"fundingClamp": None})) is None


@pytest.mark.parametrize(
    ("mark", "outside_distance", "on_bound"),
    [("85", "-5", False), ("90", "0", True), ("100", "0", False), ("110", "0", True), ("113", "3", False)],
)
def test_proxy_divergence_and_touch_are_distinct(mark: str, outside_distance: str, on_bound: bool) -> None:
    result = diagnose_snapshot(parse_native_snapshot(snapshot() | {"markPx": mark}))
    assert result is not None
    assert result.band == ClampBand(Decimal("90"), Decimal("110"))
    assert result.mark_minus_oracle == Decimal(mark) - Decimal("100")
    assert result.mark_minus_band == Decimal(outside_distance)
    assert result.on_proxy_bound is on_bound


def test_other_oracle_kinds_have_no_band() -> None:
    assert clamp_band(Decimal("100"), Decimal("0.2"), price_decimals=0, external_perp=False) is None


def test_candidate_clips_to_either_edge_at_declared_precision() -> None:
    band = clamp_band(Decimal("10.55"), Decimal("1.2"), price_decimals=2, external_perp=True)
    assert band == ClampBand(Decimal("1.06"), Decimal("23.21"))
    assert band.clamp(Decimal("1")) == band.lower
    assert band.clamp(Decimal("12")) == Decimal("12")
    assert band.clamp(Decimal("24")) == band.upper
