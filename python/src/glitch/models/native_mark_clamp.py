"""Offline proxy diagnostic for the native Hyperliquid mark-price clamp."""

from collections.abc import Mapping
from dataclasses import dataclass
from decimal import ROUND_HALF_EVEN, Context, Decimal, InvalidOperation, localcontext

TECHNIQUE_ID = "hyperliquid.native_mark_clamp.oracle_px_proxy@1"
ZERO = Decimal(0)
ONE = Decimal(1)
DOWNSIDE_CAP = Decimal("0.9")
REQUIRED_FIELDS = frozenset({"dex", "asset", "oraclePx", "markPx", "priceDecimals"})


def _decimal(value: Decimal, name: str) -> None:
    if not isinstance(value, Decimal) or not value.is_finite() or value < ZERO:
        raise ValueError(f"{name} must be a finite nonnegative Decimal")
    if len(value.as_tuple().digits) > 24 or not -24 <= value.adjusted() <= 18:
        raise ValueError(f"{name} exceeds supported precision or magnitude")


def _parse_decimal(value: object, name: str) -> Decimal:
    if not isinstance(value, str) or not value or len(value) > 64:
        raise ValueError(f"{name} must be a decimal string")
    with localcontext(Context(prec=120)):
        if not value.isascii() or any(char not in "0123456789.+-eE" for char in value):
            raise ValueError(f"{name} must be a decimal string")
        try:
            result = Decimal(value)
        except InvalidOperation as error:
            raise ValueError(f"{name} must be a decimal string") from error
    _decimal(result, name)
    return result


@dataclass(frozen=True)
class ClampBand:
    lower: Decimal
    upper: Decimal

    def clamp(self, candidate_mark: Decimal) -> Decimal:
        _decimal(candidate_mark, "candidate_mark")
        return max(self.lower, min(candidate_mark, self.upper))


def clamp_band(
    reference: Decimal, fraction: Decimal | None, *, price_decimals: int, external_perp: bool
) -> ClampBand | None:
    """Return no band for an ineligible reference or an unavailable override."""
    _decimal(reference, "reference")
    if fraction is not None:
        _decimal(fraction, "fraction")
    if type(price_decimals) is not int or not 0 <= price_decimals <= 18:
        raise ValueError("price_decimals must be an integer in [0, 18]")
    if not external_perp or reference == ZERO or fraction is None:
        return None

    with localcontext(Context(prec=120, rounding=ROUND_HALF_EVEN)):
        quantum = ONE.scaleb(-price_decimals)
        lower = ((ONE - min(fraction, DOWNSIDE_CAP)) * reference).quantize(quantum)
        upper = ((ONE + fraction) * reference).quantize(quantum)
    return ClampBand(lower, upper)


@dataclass(frozen=True)
class NativeSnapshot:
    asset: str
    oracle: Decimal
    mark: Decimal
    fraction: Decimal | None
    price_decimals: int


def parse_native_snapshot(fields: Mapping[str, object]) -> NativeSnapshot:
    """Read one normalized public snapshot with an explicitly joined native override."""
    if not REQUIRED_FIELDS <= fields.keys() or fields.keys() - REQUIRED_FIELDS - {"fundingClamp"}:
        raise ValueError("unexpected or missing native snapshot fields")
    asset = fields["asset"]
    if fields["dex"] != "" or not isinstance(asset, str) or not asset.isascii() or not asset.isalnum():
        raise ValueError("native dex and unqualified asset are required")
    price_decimals = fields["priceDecimals"]
    if type(price_decimals) is not int or not 0 <= price_decimals <= 18:
        raise ValueError("priceDecimals must be an integer in [0, 18]")
    oracle = _parse_decimal(fields["oraclePx"], "oraclePx")
    mark = _parse_decimal(fields["markPx"], "markPx")
    if mark == ZERO:
        raise ValueError("markPx must be positive")
    override = fields.get("fundingClamp")
    fraction = None if override is None else _parse_decimal(override, "fundingClamp")
    return NativeSnapshot(asset, oracle, mark, fraction, price_decimals)


@dataclass(frozen=True)
class ProxyDiagnostic:
    band: ClampBand
    mark_minus_oracle: Decimal
    mark_minus_band: Decimal
    on_proxy_bound: bool
    technique_id: str = TECHNIQUE_ID


def diagnose_snapshot(snapshot: NativeSnapshot) -> ProxyDiagnostic | None:
    """Compare an observed mark with the band obtained by substituting oraclePx for P."""
    _decimal(snapshot.mark, "mark")
    if snapshot.mark == ZERO:
        raise ValueError("mark must be positive")
    band = clamp_band(snapshot.oracle, snapshot.fraction, price_decimals=snapshot.price_decimals, external_perp=True)
    if band is None:
        return None
    with localcontext(Context(prec=120)):
        return ProxyDiagnostic(
            band,
            snapshot.mark - snapshot.oracle,
            snapshot.mark - band.clamp(snapshot.mark),
            snapshot.mark in (band.lower, band.upper),
        )
