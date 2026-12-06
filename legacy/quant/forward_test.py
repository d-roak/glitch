from __future__ import annotations

import hashlib
import json
import time
from decimal import Decimal
from pathlib import Path
from typing import cast

import pytest

from quant import data
from quant.batch import MARKETS
from quant.forward import evaluate_study
from quant.observe import collect_observation

HOUR = data.HOUR_MS


def collect(
    path: Path,
    monkeypatch: pytest.MonkeyPatch,
    hours: tuple[int, ...],
    *,
    funding: str = "0.001",
    exit_hour: int | None = None,
) -> list[Path]:
    clock = [2000 * HOUR + 123_456]

    def response(network: str, payload: dict[str, object]) -> object:
        names = [market.coin for market in MARKETS if (":" in market.coin) == (payload.get("dex", "") == "xyz")]
        meta = {
            "universe": [{"name": name, "szDecimals": 3, "maxLeverage": 10} for name in names],
            "collateralToken": 0,
        }
        match payload["type"]:
            case "meta":
                return meta
            case "metaAndAssetCtxs":
                return [
                    meta,
                    [{"oraclePx": "100", "markPx": "100", "funding": funding, "openInterest": "30"} for _ in names],
                ]
            case "l2Book":
                return {
                    "coin": payload["coin"],
                    "time": clock[0] - 500,
                    "levels": [[{"px": "99", "sz": "2", "n": 1}], [{"px": "101", "sz": "2", "n": 1}]],
                }
            case "candleSnapshot":
                request = cast(dict[str, object], payload["req"])
                result: list[dict[str, object]] = []
                for timestamp in range(cast(int, request["startTime"]), cast(int, request["endTime"]) + 1, HOUR):
                    close = "112" if timestamp == 1999 * HOUR else "110" if timestamp >= 2000 * HOUR else "100"
                    if exit_hour is not None and timestamp >= exit_hour * HOUR:
                        close = "90"
                    result.append(
                        {
                            "t": timestamp,
                            "T": timestamp + HOUR - 1,
                            "s": request["coin"],
                            "i": "1h",
                            "o": close,
                            "h": str(Decimal(close) + 1),
                            "l": str(Decimal(close) - 1),
                            "c": close,
                            "v": "3",
                            "n": 8,
                        }
                    )
                return result
            case "fundingHistory":
                return [
                    {"coin": payload["coin"], "time": timestamp, "fundingRate": funding, "premium": "0"}
                    for timestamp in range(cast(int, payload["startTime"]), cast(int, payload["endTime"]) + 1, HOUR)
                ]
            case _:
                raise AssertionError("Unexpected network request")

    monkeypatch.setattr(data, "_post", response)
    monkeypatch.setattr(time, "time_ns", lambda: clock[0] * 1_000_000)
    paths: list[Path] = []
    for hour in hours:
        clock[0] = hour * HOUR + 123_456
        result = collect_observation(path)
        paths.append(Path(cast(str, result["snapshot_file"])))
    return paths


def read(path: Path) -> dict[str, object]:
    return cast(dict[str, object], json.loads(path.read_text()))


def write(path: Path, row: dict[str, object]) -> None:
    path.write_text(json.dumps(row))


def market(row: dict[str, object], coin: str = "BTC") -> dict[str, object]:
    return next(value for value in cast(list[dict[str, object]], row["markets"]) if value["coin"] == coin)


def account(report: dict[str, object], name: str = "breakout_168_48", case: str = "base") -> dict[str, object]:
    return cast(dict[str, dict[str, dict[str, object]]], market(report)["cases"])[case][name]


def test_empty_study_is_rejected(tmp_path: Path) -> None:
    with pytest.raises(ValueError, match="declaration"):
        evaluate_study(tmp_path)


def test_first_snapshot_never_infers_warmup_fills(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    collect(tmp_path, monkeypatch, (2000,))
    report = evaluate_study(tmp_path)
    assert account(report)["fills"] == []
    assert account(report)["cash_usdc"] == "100"
    assert report["live_eligible"] is False
    assert report["minimum_horizon_met"] is False
    assert report["evidence_sufficient"] is False


def test_next_observed_book_is_used_and_open_positions_are_censored(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    paths = collect(tmp_path, monkeypatch, (2000, 2001))
    report = evaluate_study(tmp_path)
    fills = cast(list[dict[str, object]], account(report)["fills"])
    assert len(fills) == 1
    assert fills[0]["time_ms"] == 2001 * HOUR + 122_956
    assert Decimal(cast(str, fills[0]["price"])) > 101
    assert account(report)["closed_positions"] == 0
    assert account(report)["open_position_censored"] is True
    assert account(report, "flat")["cash_usdc"] == "100"
    assert report["snapshot_hashes"] == [
        {"file": path.name, "sha256": hashlib.sha256(path.read_bytes()).hexdigest()} for path in paths
    ]


def test_missing_hour_cancels_pending_and_never_backdates_fill(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    collect(tmp_path, monkeypatch, (2000, 2002, 2003))
    report = evaluate_study(tmp_path)
    fills = cast(list[dict[str, object]], account(report)["fills"])
    assert [fill["time_ms"] for fill in fills] == [2003 * HOUR + 122_956]
    assert "missing_or_late_observation" in cast(list[str], market(report)["issues"])
    assert report["evidence_sufficient"] is False


def test_duplicate_hour_rejected(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    collect(tmp_path, monkeypatch, (2000, 2000))
    with pytest.raises(ValueError, match="Duplicate observation hour"):
        evaluate_study(tmp_path)


@pytest.mark.parametrize("mutation", ["hash", "protocol", "old_study", "unknown", "code"])
def test_tampered_or_retrofitted_declaration_rejected(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, mutation: str
) -> None:
    paths = collect(tmp_path, monkeypatch, (2000,))
    if mutation == "hash":
        snapshot = read(paths[0])
        snapshot["declaration_sha256"] = "0" * 64
        write(paths[0], snapshot)
    else:
        path = tmp_path / "declaration.json"
        declaration = read(path)
        if mutation == "protocol":
            cast(dict[str, object], declaration["forward_protocol"])["entry_notional_usdc"] = "100"
        elif mutation == "old_study":
            del declaration["forward_protocol"]
        elif mutation == "code":
            cast(dict[str, object], declaration["code_sha256"])["forward.py"] = "0" * 64
        else:
            declaration["ignore_costs"] = True
        write(path, declaration)
    with pytest.raises(ValueError):
        evaluate_study(tmp_path)


@pytest.mark.parametrize("mutation", ["future", "missing_market", "crossed", "revised", "unknown", "source"])
def test_invalid_snapshot_rejected(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, mutation: str) -> None:
    paths = collect(tmp_path, monkeypatch, (2000, 2001))
    snapshot = read(paths[1])
    row = market(snapshot)
    history = cast(dict[str, object], row["history"])
    dataset = cast(dict[str, object], history["dataset"])
    if mutation == "future":
        snapshot["closed_history_end_ms"] = 2002 * HOUR
    elif mutation == "missing_market":
        cast(list[object], snapshot["markets"]).pop()
    elif mutation == "unknown":
        snapshot["ignore_missing"] = True
    elif mutation == "source":
        dataset["source"] = "https://untrusted.example"
    elif mutation == "revised":
        cast(list[dict[str, object]], dataset["candles"])[0]["volume"] = "4"
    else:
        raw = cast(dict[str, object], cast(dict[str, object], row["book"])["raw"])
        cast(list[list[dict[str, object]]], raw["levels"])[0][0]["px"] = "102"
    write(paths[1], snapshot)
    with pytest.raises(ValueError):
        evaluate_study(tmp_path)


def test_replay_is_deterministic_and_does_not_modify_observations(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    paths = collect(tmp_path, monkeypatch, (2000, 2001, 2002, 2003))
    originals = [path.read_bytes() for path in paths]
    first = evaluate_study(tmp_path)
    assert evaluate_study(tmp_path) == first
    assert [path.read_bytes() for path in paths] == originals
    assert Decimal(cast(str, account(first)["funding_debited_usdc"])) > 0
    assert Decimal(cast(str, account(first, "short")["funding_debited_usdc"])) < 0
    assert Decimal(cast(str, account(first, "short", "stress")["funding_debited_usdc"])) == 0


def test_book_without_enough_depth_never_fills(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    paths = collect(tmp_path, monkeypatch, (2000, 2001))
    snapshot = read(paths[1])
    raw = cast(dict[str, object], cast(dict[str, object], market(snapshot)["book"])["raw"])
    for side in cast(list[list[dict[str, object]]], raw["levels"]):
        side[0]["sz"] = "0.001"
    write(paths[1], snapshot)
    report = evaluate_study(tmp_path)
    assert account(report)["fills"] == []
    assert "insufficient_observed_depth" in cast(list[str], market(report)["issues"])


def test_entry_never_exceeds_declared_notional(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    paths = collect(tmp_path, monkeypatch, (2000, 2001))
    snapshot = read(paths[1])
    change_book(snapshot, "99", "100")
    write(paths[1], snapshot)
    report = evaluate_study(tmp_path)
    for case in ("base", "stress"):
        for name in ("long", "short"):
            fill = cast(list[dict[str, object]], account(report, name, case)["fills"])[0]
            assert abs(Decimal(cast(str, fill["quantity"]))) * Decimal(cast(str, fill["price"])) <= 25


def change_book(snapshot: dict[str, object], bid: str, ask: str) -> None:
    book = cast(dict[str, object], market(snapshot)["book"])
    raw = cast(dict[str, object], book["raw"])
    levels = cast(list[list[dict[str, object]]], raw["levels"])
    levels[0][0]["px"], levels[1][0]["px"] = bid, ask
    book["spread_bps"] = str((Decimal(ask) - Decimal(bid)) / ((Decimal(ask) + Decimal(bid)) / 2) * 10_000)


def test_insolvency_is_latched_before_a_later_price_recovery(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    paths = collect(tmp_path, monkeypatch, (2000, 2001, 2002, 2003))
    snapshot = read(paths[2])
    change_book(snapshot, "9999", "10001")
    write(paths[2], snapshot)
    report = evaluate_study(tmp_path)
    assert account(report, "short")["insolvent"] is True
    assert account(report, "short")["modeled_liquidation_equity_usdc"] is None
    assert len(cast(list[object], account(report, "short")["fills"])) == 1


def make_partial(snapshot: dict[str, object]) -> None:
    row = market(snapshot)
    book = cast(dict[str, object], row["book"])
    row["book"] = {
        "status": "unavailable",
        "requested_at_ms": book["requested_at_ms"],
        "received_at_ms": book["received_at_ms"],
        "reason": "fixture missing book",
    }
    row["status"], snapshot["complete"] = "partial", False


def test_partial_final_snapshot_does_not_report_stale_equity_as_current(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    paths = collect(tmp_path, monkeypatch, (2000, 2001, 2002))
    snapshot = read(paths[2])
    make_partial(snapshot)
    write(paths[2], snapshot)
    report = evaluate_study(tmp_path)
    assert account(report)["modeled_liquidation_equity_usdc"] is None
    assert market(report)["latest_observation_complete"] is False


def test_partial_snapshot_cancels_pending_until_next_consecutive_complete_pair(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    paths = collect(tmp_path, monkeypatch, (2000, 2001, 2002, 2003))
    snapshot = read(paths[1])
    make_partial(snapshot)
    write(paths[1], snapshot)
    fills = cast(list[dict[str, object]], account(evaluate_study(tmp_path))["fills"])
    assert [fill["time_ms"] for fill in fills] == [2003 * HOUR + 122_956]


def test_continuous_signal_is_not_replaced_with_reset_window_diagnostic(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    paths = collect(tmp_path, monkeypatch, tuple(range(2000, 2014)))
    diagnostic = cast(dict[str, object], market(read(paths[-1]))["diagnostic"])
    assert diagnostic["diagnostic_warmup_reset_direction"] == 0
    report = evaluate_study(tmp_path)
    assert market(report)["signal_direction"] == 1
    assert len(cast(list[object], account(report)["fills"])) == 1


def test_symlink_declaration_is_rejected(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    collect(tmp_path, monkeypatch, (2000,))
    original = tmp_path / "declaration.json"
    saved = tmp_path / "saved.json"
    original.rename(saved)
    original.symlink_to(saved)
    with pytest.raises(ValueError, match="regular local"):
        evaluate_study(tmp_path)


def test_round_trip_includes_both_fees_and_funding(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    collect(tmp_path, monkeypatch, (2000, 2001, 2002, 2003), exit_hour=2001)
    result = account(evaluate_study(tmp_path))
    fills = cast(list[dict[str, object]], result["fills"])
    assert [fill["action"] for fill in fills] == ["open", "close"]
    size = Decimal(cast(str, fills[0]["quantity"]))
    gross = size * (Decimal(cast(str, fills[1]["price"])) - Decimal(cast(str, fills[0]["price"])))
    fees = sum((Decimal(cast(str, fill["fee_usdc"])) for fill in fills), Decimal(0))
    funding = Decimal(cast(str, result["funding_debited_usdc"]))
    assert funding == size * Decimal("91") * Decimal("0.001")
    assert result["closed_position_net_usdc"] == [str(gross - fees - funding)]
    assert Decimal(cast(str, result["cash_usdc"])) == 100 + gross - fees - funding
    assert result["closed_positions"] == 1
    assert result["open_position_censored"] is False


def test_negative_funding_receipts_are_removed_in_stress(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    collect(tmp_path, monkeypatch, (2000, 2001, 2002, 2003), funding="-0.001")
    report = evaluate_study(tmp_path)
    assert Decimal(cast(str, account(report)["funding_debited_usdc"])) < 0
    assert Decimal(cast(str, account(report, case="stress")["funding_debited_usdc"])) == 0


def test_snapshot_filename_timestamp_must_match_content(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    paths = collect(tmp_path, monkeypatch, (2000,))
    snapshot = read(paths[0])
    snapshot["started_at_ms"] = 2000 * HOUR + 123_457
    write(paths[0], snapshot)
    with pytest.raises(ValueError, match="filename"):
        evaluate_study(tmp_path)


def test_unrecoverable_gap_stops_fills_and_suppresses_incomplete_pnl(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    collect(tmp_path, monkeypatch, (2000, 2001, 2200, 2201))
    report = evaluate_study(tmp_path)
    assert "unrecoverable_history_gap" in cast(list[str], market(report)["issues"])
    assert market(report)["closed_history_accounting_complete"] is False
    assert account(report)["net_return"] is None


def test_stale_arrival_book_is_rejected(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    paths = collect(tmp_path, monkeypatch, (2000, 2001))
    snapshot = read(paths[1])
    book = cast(dict[str, object], cast(dict[str, object], market(snapshot)["book"])["raw"])
    book["time"] = cast(int, book["time"]) - 30_000
    write(paths[1], snapshot)
    with pytest.raises(ValueError, match="stale"):
        evaluate_study(tmp_path)


def test_future_receipt_time_is_rejected(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    paths = collect(tmp_path, monkeypatch, (2000,))
    snapshot = read(paths[0])
    cast(dict[str, object], market(snapshot)["history"])["received_at_ms"] = cast(int, snapshot["completed_at_ms"]) + 1
    write(paths[0], snapshot)
    with pytest.raises(ValueError, match="timestamps"):
        evaluate_study(tmp_path)


def test_late_funding_is_charged_to_closed_position_not_new_opposite_position(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    collect(tmp_path, monkeypatch, (2000, 2001, 2002, 2003, 2004, 2005), exit_hour=2001)
    result = account(evaluate_study(tmp_path))
    fills = cast(list[dict[str, object]], result["fills"])
    assert [fill["action"] for fill in fills] == ["open", "close", "open"]
    size = Decimal(cast(str, fills[0]["quantity"]))
    expected_funding = 2 * size * Decimal("91") * Decimal("0.001")
    assert Decimal(cast(str, result["funding_debited_usdc"])) == expected_funding
    gross = size * (Decimal(cast(str, fills[1]["price"])) - Decimal(cast(str, fills[0]["price"])))
    fees = sum((Decimal(cast(str, fill["fee_usdc"])) for fill in fills[:2]), Decimal(0))
    assert result["closed_position_net_usdc"] == [str(gross - fees - expected_funding)]
    assert result["fully_accounted_closed_positions"] == 1
