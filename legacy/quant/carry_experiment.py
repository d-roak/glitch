"""Declared, bounded collection and offline testing of the HYPE carry mechanism."""

from __future__ import annotations

import hashlib
import json
from collections.abc import Sequence
from dataclasses import asdict, dataclass
from decimal import Decimal
from pathlib import Path

from quant.carry import CarryResult, simulate_carry
from quant.carry_data import collect_carry, load_carry
from quant.data import HOUR_MS, MAX_BYTES, Candle, Dataset

SOURCE = "https://forum.noon.capital/t/risk-assessment-basis-trading/101"
D = Decimal


@dataclass(frozen=True)
class CarryBlock:
    start_ms: int
    end_ms: int
    base: CarryResult
    stress: CarryResult


@dataclass(frozen=True)
class CarryEvaluation:
    status: str
    base: CarryResult
    stress: CarryResult
    zero_positive_funding: CarryResult | None
    zero_positive_funding_error: str | None
    blocks: tuple[CarryBlock, ...]
    reasons: tuple[str, ...]
    live_eligible: bool = False
    consistent_return_demonstrated: bool = False
    existing_strategy_gate_passed: bool = False


def evaluate_carry(spot: Sequence[Candle], perp: Dataset, *, sz_decimals: int) -> CarryEvaluation:
    """A separate one-position mechanism gate; never the 30-trade strategy gate."""
    if len(spot) != 4800 or len(perp.candles) != 4800 or perp.end_ms - perp.start_ms != 4800 * HOUR_MS:
        raise ValueError("Carry study requires exactly 4800 hourly candles covering 200 days")
    if perp.coin != "HYPE" or perp.network != "mainnet" or perp.interval != "1h":
        raise ValueError("Carry study requires mainnet HYPE hourly perpetual history")

    def run(start: int, end: int, *, stress: bool = False, credit_funding: bool = True) -> CarryResult:
        bars = perp.candles[start:end]
        events = tuple(event for event in perp.funding if bars[0].start_ms <= event.time_ms < bars[-1].end_ms)
        return simulate_carry(
            spot[start:end], bars, events, sz_decimals=sz_decimals, stress=stress, credit_funding=credit_funding
        )

    base = run(0, 4800)
    stress = run(0, 4800, stress=True)
    diagnostic_error = None
    try:
        diagnostic = run(0, 4800, credit_funding=False)
    except ValueError as error:
        diagnostic = None
        diagnostic_error = str(error)
    blocks = tuple(
        CarryBlock(
            perp.candles[start].start_ms,
            perp.candles[start + 959].end_ms,
            run(start, start + 960),
            run(start, start + 960, stress=True),
        )
        for start in range(0, 4800, 960)
    )
    reasons: list[str] = []
    if stress.return_pct <= 0:
        reasons.append("Full-period stressed net return is not positive")
    if any(block.stress.return_pct <= 0 for block in blocks):
        reasons.append("Not all five independently funded stressed blocks have positive returns")
    if stress.drawdown_pct < -5:
        reasons.append("Full-period stressed bar-close drawdown exceeds 5 percent")
    if min(stress.perp_min_buffer_usdc, *(block.stress.perp_min_buffer_usdc for block in blocks)) <= 0:
        reasons.append("Independent perpetual margin is unsafe")
    return CarryEvaluation(
        "rejected" if reasons else "historical_carry_lead_only",
        base,
        stress,
        diagnostic,
        diagnostic_error,
        blocks,
        tuple(reasons),
    )


def _encode(value: object) -> str:
    return json.dumps(value, default=str, sort_keys=True, indent=2, allow_nan=False) + "\n"


def _bytes(path: Path) -> bytes:
    if path.is_symlink() or not path.is_file():
        raise ValueError("Carry artifacts must be regular files, not symlinks")
    with path.open("rb") as handle:
        content = handle.read(MAX_BYTES + 1)
    if len(content) > MAX_BYTES:
        raise ValueError("Carry artifact exceeds the read size limit")
    return content


def _hash(path: Path) -> str:
    return hashlib.sha256(_bytes(path)).hexdigest()


def _declaration() -> str:
    source = {"url": SOURCE, "adaptation": "parameter_free_HYPE_spot_long_perp_short_fixed_quantity_hold"}
    return _encode(
        {
            "schema_version": 1,
            "source": source,
            "source_declaration_sha256": hashlib.sha256(_encode(source).encode()).hexdigest(),
            "source_digest_scope": "local_URL_and_adaptation_not_archived_webpage_body",
            "code_sha256": {
                name: _hash(Path(__file__).with_name(name))
                for name in ("carry_experiment.py", "carry.py", "carry_data.py", "data.py", "public_http.py")
            },
            "coin": "HYPE",
            "network": "mainnet",
            "days": 200,
            "interval": "1h",
            "request_attempt_budget": 20,
            "initial_usdc": "100",
            "spot_expenditure_cap_usdc": "25",
            "quantity": "equal_fixed_common_lot_rounded_down",
            "perp_collateral": "remaining_cash_only",
            "initial_perp_notional_cap": "1x_independent_collateral",
            "minimum_notional_usdc": "10_on_each_entry_and_spot_exit",
            "fee_accounting": "USDC_equivalent_proxy_token_fee_net_inventory_and_dust_not_modeled",
            "base_spot_perp_fees_bps": ["7", "4.5"],
            "base_slippage_bps_each_fill": "2",
            "stress_spot_perp_fees_bps": ["14", "9"],
            "stress_slippage_bps_each_fill": "10",
            "funding": "signed_actual_rates_with_perp_candle_open_oracle_proxy",
            "diagnostic": "base_costs_discard_positive_funding_keep_negative_not_acceptance_test",
            "perp_maintenance_proxy_fraction": "0.1",
            "blocks": 5,
            "block_days": 40,
            "gate": "all5_stress_blocks_positive_full_stress_positive_drawdown_at_least_minus5_margin_positive",
            "terminal": "last_covered_open_after_boundary_funding",
            "classification": "one_position_carry_mechanism_study_not_existing_strategy_gate",
            "live_eligible": False,
            "consistent_return_demonstrated": False,
        }
    )


def _data_hashes(output: Path) -> dict[str, str]:
    data = output / "data"
    if data.is_symlink() or not data.is_dir():
        raise ValueError("Carry data must be a regular directory")
    return {path.name: _hash(path) for path in sorted(data.iterdir())}


def _report(output: Path) -> dict[str, object]:
    try:
        data = load_carry(output / "data")
        evaluated = evaluate_carry(data.spot, data.perp, sz_decimals=data.sz_decimals)
    except ValueError as error:
        return {
            "status": "untestable",
            "reasons": [str(error)],
            "live_eligible": False,
            "consistent_return_demonstrated": False,
            "existing_strategy_gate_passed": False,
        }
    return {
        **asdict(evaluated),
        "coin": "HYPE",
        "spot_symbol": data.spot_symbol,
        "sz_decimals": data.sz_decimals,
        "source": SOURCE,
    }


def _ledger(report: dict[str, object]) -> str:
    return "\n".join(
        [
            "# HYPE carry mechanism study",
            "",
            f"Status: {report['status']}. Live eligibility: false. Consistency has not been demonstrated.",
            "",
            "This is one fixed-quantity spot-long/perpetual-short position, not a pass of the 30-trade strategy gate.",
            "Each 40-day block independently starts with 100 USDC and pays both entry and exit costs.",
            "Signed funding remains in base and stress. Zero-positive-funding is a diagnostic, not an acceptance gate.",
            "Spot fees use a USDC-equivalent proxy; token-denominated fees, net inventory and dust are not modeled.",
            "Candle opens proxy historical oracle prices. The 10% independent-margin check is not exact liquidation.",
            "Same-venue custody, basis changes, liquidity and settlement risk remain. No wallet or orders are used.",
            "",
            "Complete results and failure reasons are recorded in result.json.",
            "",
        ]
    )


def run_carry(output: Path, *, replay: bool = False) -> dict[str, object]:
    """Never resume a failed collector or overwrite a study; replay is network-free."""
    declaration = _declaration()
    expected = {"declaration.json", "data", "data-hashes.json", "result.json", "ledger.md"}
    if replay:
        if output.is_symlink() or not output.is_dir():
            raise ValueError("Replay requires an existing regular carry directory")
        if {path.name for path in output.iterdir()} != expected:
            raise ValueError("Replay artifact set differs; incomplete studies must be preserved")
        path = output / "declaration.json"
        if path.is_symlink() or not path.is_file() or _bytes(path) != declaration.encode():
            raise ValueError("Replay declaration differs: code, source or protocol changed")
        snapshot = output / "data-hashes.json"
        if (
            snapshot.is_symlink()
            or not snapshot.is_file()
            or _bytes(snapshot) != _encode(_data_hashes(output)).encode()
        ):
            raise ValueError("Replay data hashes differ")
    else:
        output.mkdir(parents=True, exist_ok=False)
        with (output / "declaration.json").open("x", encoding="utf-8") as handle:
            handle.write(declaration)
        collect_carry(output / "data")
        with (output / "data-hashes.json").open("x", encoding="utf-8") as handle:
            handle.write(_encode(_data_hashes(output)))
    hashes = _data_hashes(output)
    report = _report(output)
    if _declaration() != declaration or _data_hashes(output) != hashes:
        raise ValueError("Carry code or data changed during evaluation")
    artifacts = {"result.json": _encode(report), "ledger.md": _ledger(report)}
    for name, content in artifacts.items():
        path = output / name
        if replay:
            if path.is_symlink() or not path.is_file() or _bytes(path) != content.encode():
                raise ValueError(f"Replay artifact differs: {name}")
        else:
            with path.open("x", encoding="utf-8") as handle:
                handle.write(content)
    return report
