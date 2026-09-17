"""Fixed Unit spot/perpetual carry research; no wallets or execution."""

from __future__ import annotations

import hashlib
import time
from dataclasses import asdict, dataclass
from pathlib import Path
from urllib.error import HTTPError, URLError

from quant import data
from quant.carry import CarryResult, simulate_carry
from quant.carry_data import parse_spot_candles, parse_spot_metadata
from quant.carry_experiment import CarryBlock, CarryEvaluation, _bytes, _encode, _hash
from quant.data import Candle, Dataset
from quant.pair_experiment import _precision
from quant.public_http import PublicRequestBudgetError, public_request_budget

MAX_REQUESTS = 4
SPOT_METADATA = "reports/carry-001/data/spot-metadata.json"
PERP_METADATA = "reports/pairs-001/native-metadata.json"
SOURCES = {
    "mechanism": "https://docs.neutral.trade/for-capital-allocators/market-neutral/hyperliquid-funding-arb",
    "identity": "https://docs.hyperunit.xyz/developers/key-addresses/mainnet/token-metadata",
}
FLAGS = {"live_eligible": False, "consistent_return_demonstrated": False, "existing_strategy_gate_passed": False}
CLASSIFICATION = "adaptive_extension_after_HYPE_rejection_not_untouched_holdout"
CUSTODY = "Unit_wrapping_redemption_depeg_custody_risk_equal_token_count_is_nominal_hedge_only"


@dataclass(frozen=True)
class UnitSpec:
    coin: str
    token: str
    token_id: str
    perp_file: str


TRIALS = (
    UnitSpec("BTC", "UBTC", "0x8f254b963e8468305d409b33aa137c67", "datasets/btc-initial-4800h.json"),
    UnitSpec("ETH", "UETH", "0xe1edd30daaf5caac3fe63569e24748da", "datasets/eth-initial-4800h.json"),
)
SOL_TRIALS = (UnitSpec("SOL", "USOL", "0x49b67c39f5566535de22b29b0e51e685", "datasets/sol-initial-4800h.json"),)


@dataclass(frozen=True)
class UnitInput:
    perp: Dataset
    spot_symbol: str
    sz_decimals: int


def resolve_unit_market(value: object, coin: str) -> tuple[str, int]:
    """Use the already frozen carry metadata schema, then verify Unit identity."""
    matches = [spec for spec in TRIALS + SOL_TRIALS if spec.coin == coin]
    if len(matches) != 1:
        raise ValueError("Unit carry supports exactly BTC, ETH and SOL")
    spec = matches[0]
    # This exact cache was collected for HYPE; reuse its complete schema checks.
    # The HYPE parser validates all token IDs, indexes, precision and pair rows.
    parse_spot_metadata(value)
    meta = data._object(value, "tokens universe")
    tokens = [row for row in data._list(meta["tokens"]) if isinstance(row, dict) and row.get("name") == spec.token]
    if len(tokens) != 1 or not isinstance(tokens[0], dict):
        raise ValueError(f"Expected unique {spec.token} token with official Unit identity")
    token = tokens[0]
    token_id = token.get("tokenId")
    if not isinstance(token_id, str) or token_id.lower() != spec.token_id:
        raise ValueError(f"{spec.token} token ID differs from official Unit identity")
    index = data._integer(token.get("index"), "token index")
    pairs = [row for row in data._list(meta["universe"]) if isinstance(row, dict) and row.get("tokens") == [index, 0]]
    if len(pairs) != 1 or not isinstance(pairs[0], dict) or not isinstance(pairs[0].get("name"), str):
        raise ValueError(f"Expected unique {spec.token}/USDC token-0 market")
    return str(pairs[0]["name"]), data._integer(token.get("szDecimals"), "szDecimals")


def _input_hashes(data_root: Path, trials: tuple[UnitSpec, ...]) -> dict[str, str | None]:
    names = (SPOT_METADATA, PERP_METADATA, *(spec.perp_file for spec in trials))
    hashes: dict[str, str | None] = {}
    for name in names:
        path = data_root / name
        if path.is_symlink():
            raise ValueError("Unit input files must not be symlinks")
        hashes[name] = _hash(path) if path.exists() else None
    return hashes


def _prepare(data_root: Path, trials: tuple[UnitSpec, ...]) -> tuple[dict[str, UnitInput], dict[str, str]]:
    inputs: dict[str, UnitInput] = {}
    errors: dict[str, str] = {}
    for spec in trials:
        try:
            symbol, spot_precision = resolve_unit_market(data._decode(_bytes(data_root / SPOT_METADATA)), spec.coin)
            native = _precision(data._decode(_bytes(data_root / PERP_METADATA)), "native")
            if spec.coin not in native:
                raise ValueError(f"Missing active USDC {spec.coin} perpetual metadata")
            _bytes(data_root / spec.perp_file)
            perp = data.load_dataset(data_root / spec.perp_file)
            _closed_history(perp)
            if (
                (perp.coin, perp.network, perp.interval) != (spec.coin, "mainnet", "1h")
                or len(perp.candles) != 4800
                or perp.end_ms - perp.start_ms != 4800 * data.HOUR_MS
            ):
                raise ValueError(f"Expected cached 4800-hour mainnet {spec.coin} perpetual history")
            if any(bar.volume <= 0 or bar.trades <= 0 for bar in perp.candles):
                raise ValueError("Cached perpetual liquidity must be observed")
            inputs[spec.coin] = UnitInput(perp, symbol, min(spot_precision, native[spec.coin]))
        except ValueError as error:
            errors[spec.coin] = str(error)
    return inputs, errors


def _closed_history(perp: Dataset) -> None:
    now_ms = time.time_ns() // 1_000_000
    if perp.end_ms > now_ms // data.HOUR_MS * data.HOUR_MS or perp.fetched_at_ms > now_ms:
        raise ValueError("Cached Unit history includes future timestamps or an incomplete UTC hour")


def evaluate_unit_carry(spot: tuple[Candle, ...], perp: Dataset, *, sz_decimals: int) -> CarryEvaluation:
    """Keep the HYPE study's gate and costs, without relabeling BTC/ETH data."""
    data.validate_dataset(perp)
    _closed_history(perp)
    if len(spot) != 4800 or len(perp.candles) != 4800 or perp.end_ms - perp.start_ms != 4800 * data.HOUR_MS:
        raise ValueError("Unit carry requires exactly 4800 hourly candles")
    if (
        perp.coin not in {spec.coin for spec in TRIALS + SOL_TRIALS}
        or perp.network != "mainnet"
        or perp.interval != "1h"
    ):
        raise ValueError("Unit carry requires mainnet BTC, ETH or SOL hourly perpetual history")

    def run(start: int, end: int, *, stress: bool = False, credit_funding: bool = True) -> CarryResult:
        bars = perp.candles[start:end]
        funding = tuple(event for event in perp.funding if bars[0].start_ms <= event.time_ms < bars[-1].end_ms)
        return simulate_carry(
            spot[start:end], bars, funding, sz_decimals=sz_decimals, stress=stress, credit_funding=credit_funding
        )

    base, stress = run(0, 4800), run(0, 4800, stress=True)
    diagnostic_error = None
    try:
        diagnostic = run(0, 4800, credit_funding=False)
    except ValueError as error:
        diagnostic, diagnostic_error = None, str(error)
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


def _classification(trials: tuple[UnitSpec, ...]) -> str:
    return (
        "adaptive_extension_after_HYPE_BTC_ETH_rejections_not_untouched_holdout"
        if trials == SOL_TRIALS
        else CLASSIFICATION
    )


def _declaration(
    data_root: Path, inputs: dict[str, UnitInput], errors: dict[str, str], trials: tuple[UnitSpec, ...]
) -> str:
    return _encode(
        {
            "schema_version": 2,
            "study_mode": "sol_only" if trials == SOL_TRIALS else "btc_eth",
            "sources": SOURCES,
            "source_declaration_sha256": hashlib.sha256(_encode(SOURCES).encode()).hexdigest(),
            "source_digest_scope": "local_URL_mapping_not_archived_webpage_body",
            "inputs": _input_hashes(data_root, trials),
            "input_errors": errors,
            "trials": [asdict(spec) for spec in trials],
            "resolved": {
                coin: {
                    "spot_symbol": value.spot_symbol,
                    "sz_decimals": value.sz_decimals,
                    "start_ms": value.perp.start_ms,
                    "end_ms": value.perp.end_ms,
                }
                for coin, value in inputs.items()
            },
            "code_sha256": {
                name: _hash(Path(__file__).with_name(name))
                for name in (
                    "unit_carry.py",
                    "carry.py",
                    "carry_data.py",
                    "carry_experiment.py",
                    "pair_experiment.py",
                    "data.py",
                    "public_http.py",
                )
            },
            "classification": _classification(trials),
            "adaptation": "fixed_quantity_hold_omits_provider_HLP_sleeve_discretionary_entries_and_rebalancing",
            "custody": CUSTODY,
            "network": "mainnet",
            "interval": "1h",
            "hours": 4800,
            "request_attempt_budget": MAX_REQUESTS,
            "retry_429": False,
            "stop_all_on_429_or_budget_exhaustion": True,
            "initial_usdc_per_trial": "100",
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
            "block_hours": 960,
            "gate": "all5_stress_blocks_positive_full_stress_positive_drawdown_at_least_minus5_margin_positive",
            "terminal": "last_covered_open_after_boundary_funding",
            **FLAGS,
        }
    )


def _write(output: Path, name: str, content: str) -> None:
    encoded = content.encode()
    if len(encoded) > data.MAX_BYTES:
        raise ValueError("Unit artifact exceeds 16 MiB")
    with (output / name).open("xb") as handle:
        handle.write(encoded)


def _collect(output: Path, inputs: dict[str, UnitInput], errors: dict[str, str], trials: tuple[UnitSpec, ...]) -> None:
    rows: list[dict[str, object]] = []
    stopped: str | None = None
    with public_request_budget(max_requests=MAX_REQUESTS, retry_429=False) as budget:
        for spec in trials:
            reason = errors.get(spec.coin) or stopped
            status, filename = "untestable", f"{spec.coin}-spot-candles.json"
            if reason is None:
                value = inputs[spec.coin]
                try:
                    raw = data._post(
                        "mainnet",
                        {
                            "type": "candleSnapshot",
                            "req": {
                                "coin": value.spot_symbol,
                                "interval": "1h",
                                "startTime": value.perp.start_ms,
                                "endTime": value.perp.end_ms - 1,
                            },
                        },
                    )
                    _write(output, filename, _encode(raw))
                    parse_spot_candles(
                        raw, symbol=value.spot_symbol, start_ms=value.perp.start_ms, end_ms=value.perp.end_ms
                    )
                    status = "saved"
                except (ValueError, URLError, TimeoutError, PublicRequestBudgetError) as error:
                    reason = str(error)
                    if (
                        isinstance(error, PublicRequestBudgetError)
                        or isinstance(error, HTTPError)
                        and error.code == 429
                    ):
                        stopped = f"Collection stopped after rate limit or request budget: {reason}"
            rows.append(
                {
                    "coin": spec.coin,
                    "status": status,
                    "reason": reason,
                    "spot_file": filename if (output / filename).exists() else None,
                }
            )
    _write(
        output, "collection.json", _encode({"schema_version": 1, "request_attempts": budget.requests, "trials": rows})
    )


def _collection(output: Path, trials: tuple[UnitSpec, ...]) -> tuple[int, dict[str, dict[str, object]]]:
    value = data._object(data._decode(_bytes(output / "collection.json")), "schema_version request_attempts trials")
    if type(value["schema_version"]) is not int or value["schema_version"] != 1:
        raise ValueError("Unsupported Unit collection schema")
    attempts = data._integer(value["request_attempts"], "request_attempts")
    if attempts > MAX_REQUESTS:
        raise ValueError("Unit collection exceeds declared request budget")
    rows = data._list(value["trials"])
    if len(rows) != len(trials):
        raise ValueError("Unit collection must retain every declared trial")
    entries: dict[str, dict[str, object]] = {}
    for raw, spec in zip(rows, trials, strict=True):
        row = data._object(raw, "coin status reason spot_file")
        if row["coin"] != spec.coin or row["status"] not in ("saved", "untestable"):
            raise ValueError("Unexpected Unit collection market or status")
        if row["status"] == "saved" and (row["reason"] is not None or row["spot_file"] is None):
            raise ValueError("Saved Unit collection requires a file and no failure reason")
        if row["status"] == "untestable" and (not isinstance(row["reason"], str) or not row["reason"]):
            raise ValueError("Untestable Unit collection requires an explicit failure reason")
        if row["spot_file"] not in (None, f"{spec.coin}-spot-candles.json"):
            raise ValueError("Unexpected Unit spot artifact filename")
        expected_file = (
            f"{spec.coin}-spot-candles.json" if (output / f"{spec.coin}-spot-candles.json").exists() else None
        )
        if row["spot_file"] != expected_file:
            raise ValueError("Unit collection file declaration differs from saved artifacts")
        entries[spec.coin] = row
    return attempts, entries


def _data_hashes(output: Path, trials: tuple[UnitSpec, ...]) -> dict[str, str]:
    return {
        name: _hash(output / name)
        for name in ("collection.json", *(f"{spec.coin}-spot-candles.json" for spec in trials))
        if (output / name).exists()
    }


def _reports(
    output: Path, inputs: dict[str, UnitInput], errors: dict[str, str], trials: tuple[UnitSpec, ...]
) -> tuple[dict[str, str], dict[str, object]]:
    attempts, entries = _collection(output, trials)
    artifacts: dict[str, str] = {}
    rows: list[dict[str, object]] = []
    complete = True
    ledger = [
        "# Unit spot/perpetual carry",
        "",
        "Adaptive research after HYPE rejection; no untouched holdout or live eligibility.",
        "Each market and block uses independent 100 USDC. Equal token count is only a nominal hedge.",
        "Unit custody, redemption and depeg risks remain. Oracle and fee-token accounting use declared proxies.",
        "",
    ]
    for spec in trials:
        entry = entries[spec.coin]
        report: dict[str, object] = {
            **asdict(spec),
            "classification": _classification(trials),
            "custody": CUSTODY,
            "sources": SOURCES,
            **FLAGS,
        }
        if spec.coin in errors and (
            entry["status"] != "untestable" or entry["reason"] != errors[spec.coin] or entry["spot_file"] is not None
        ):
            raise ValueError("Collection differs from declared unavailable input")
        try:
            if spec.coin in errors:
                raise ValueError(errors[spec.coin])
            if entry["status"] != "saved":
                raise ValueError(str(entry["reason"]))
            value = inputs[spec.coin]
            spot = parse_spot_candles(
                data._decode(_bytes(output / f"{spec.coin}-spot-candles.json")),
                symbol=value.spot_symbol,
                start_ms=value.perp.start_ms,
                end_ms=value.perp.end_ms,
            )
            result = evaluate_unit_carry(spot, value.perp, sz_decimals=value.sz_decimals)
        except ValueError as error:
            complete = False
            reason_text = str(error)
            report.update(status="untestable", reasons=[reason_text])
        else:
            report.update(
                asdict(result),
                spot_symbol=value.spot_symbol,
                sz_decimals=value.sz_decimals,
                start_ms=value.perp.start_ms,
                end_ms=value.perp.end_ms,
            )
            reason_text = "; ".join(result.reasons) or "Historical carry screen only; prospective evidence required"
            ledger.append(f"## {spec.coin} / {spec.token}")
            ledger.extend(
                [
                    "",
                    f"Base {result.base.return_pct:.4f}%; stress {result.stress.return_pct:.4f}%; "
                    f"stress drawdown {result.stress.drawdown_pct:.4f}%.",
                    "Stress blocks: " + ", ".join(f"{block.stress.return_pct:.4f}%" for block in result.blocks) + ".",
                    "",
                ]
            )
        filename = f"{spec.coin}-result.json"
        artifacts[filename] = _encode(report)
        rows.append(
            {"coin": spec.coin, "status": report["status"], "result_file": filename, "reasons": report["reasons"]}
        )
        ledger.append(f"{spec.coin}: {report['status']}. {reason_text}.")
    summary: dict[str, object] = {
        "complete": complete,
        "request_attempts": attempts,
        "trials": rows,
        "classification": _classification(trials),
        **FLAGS,
    }
    artifacts.update({"summary.json": _encode(summary), "ledger.md": "\n".join(ledger) + "\n"})
    return artifacts, summary


def run_unit_carry(data_root: Path, output: Path, *, replay: bool = False, sol_only: bool = False) -> dict[str, object]:
    """Make at most two spot requests; exact replay reads immutable local artifacts."""
    if type(sol_only) is not bool or type(replay) is not bool:
        raise ValueError("Unit study modes must be boolean")
    if not data_root.is_dir():
        raise ValueError("Unit carry data root must be an existing directory")
    trials = SOL_TRIALS if sol_only else TRIALS
    initial_hashes = _input_hashes(data_root, trials)
    inputs, errors = _prepare(data_root, trials)
    declaration = _declaration(data_root, inputs, errors, trials)
    if _input_hashes(data_root, trials) != initial_hashes:
        raise ValueError("Cached Unit inputs changed during declaration")
    if replay:
        if output.is_symlink() or not output.is_dir():
            raise ValueError("Replay requires an existing regular Unit carry directory")
        if _bytes(output / "declaration.json") != declaration.encode():
            raise ValueError("Unit replay declaration differs: code, inputs, sources or protocol changed")
        if _bytes(output / "data-hashes.json") != _encode(_data_hashes(output, trials)).encode():
            raise ValueError("Unit replay data hashes differ")
    else:
        output.mkdir(parents=True, exist_ok=False)
        _write(output, "declaration.json", declaration)
        _collect(output, inputs, errors, trials)
        _write(output, "data-hashes.json", _encode(_data_hashes(output, trials)))
    hashes = _data_hashes(output, trials)
    artifacts, summary = _reports(output, inputs, errors, trials)
    if _declaration(data_root, inputs, errors, trials) != declaration or _data_hashes(output, trials) != hashes:
        raise ValueError("Unit code or inputs changed during evaluation")
    expected = set(artifacts) | set(hashes) | {"declaration.json", "data-hashes.json"}
    if replay and {path.name for path in output.iterdir()} != expected:
        raise ValueError("Unit replay artifact set differs")
    for name, content in artifacts.items():
        if replay:
            if _bytes(output / name) != content.encode():
                raise ValueError(f"Unit replay artifact differs: {name}")
        else:
            _write(output, name, content)
    return summary
