from __future__ import annotations

import io
import json
import time
from dataclasses import replace
from decimal import Decimal
from email.message import Message
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import Request

import pytest

from quant import data, public_http
from quant.carry_data_test import SpotMeta, spot_meta
from quant.experiment_test import dataset
from quant.unit_carry import (
    PERP_METADATA,
    SPOT_METADATA,
    TRIALS,
    evaluate_unit_carry,
    resolve_unit_market,
    run_unit_carry,
)

D = Decimal


@pytest.mark.parametrize("mode", ["sol_only", "replay"])
def test_research_modes_reject_non_boolean_values_before_creating_output(tmp_path: Path, mode: str) -> None:
    kwargs = {mode: "false"}
    with pytest.raises(ValueError, match="boolean"):
        run_unit_carry(tmp_path, tmp_path / "run", **kwargs)  # type: ignore[arg-type]
    assert not (tmp_path / "run").exists()


def metadata() -> SpotMeta:
    value = spot_meta()
    for index, spec in enumerate(TRIALS, 200):
        value["tokens"].append(
            {
                "name": spec.token,
                "index": index,
                "tokenId": spec.token_id,
                "szDecimals": 3,
                "weiDecimals": 8,
                "isCanonical": False,
            }
        )
        value["universe"].append({"name": f"@{index}", "index": index, "tokens": [index, 0], "isCanonical": False})
    return value


def sample(coin: str = "BTC", *, rate: str = "0.0001") -> data.Dataset:
    original = dataset(4800)
    offset = 19 * data.HOUR_MS
    candles = tuple(
        replace(
            bar,
            start_ms=bar.start_ms + offset,
            end_ms=bar.end_ms + offset,
            open=D(100),
            high=D(100),
            low=D(100),
            close=D(100),
        )
        for bar in original.candles
    )
    funding = tuple(replace(event, time_ms=event.time_ms + offset, rate=D(rate)) for event in original.funding)
    return replace(
        original,
        coin=coin,
        start_ms=offset,
        end_ms=original.end_ms + offset,
        fetched_at_ms=original.fetched_at_ms + offset,
        candles=candles,
        funding=funding,
    )


def inputs(root: Path, *, rate: str = "0.0001") -> None:
    spot_path, native_path = root / SPOT_METADATA, root / PERP_METADATA
    spot_path.parent.mkdir(parents=True)
    native_path.parent.mkdir(parents=True)
    spot_path.write_text(json.dumps(metadata()))
    native_path.write_text(
        json.dumps(
            {"collateralToken": 0, "universe": [{"name": "BTC", "szDecimals": 5}, {"name": "ETH", "szDecimals": 4}]}
        )
    )
    (root / "datasets").mkdir()
    for spec in TRIALS:
        data.save_dataset(sample(spec.coin, rate=rate), root / spec.perp_file)


def network(monkeypatch: pytest.MonkeyPatch, output: Path, *, failure: str = "") -> list[str]:
    calls: list[str] = []
    now = [float(6000 * data.HOUR_MS // 1000)]
    monkeypatch.setattr(time, "time", lambda: now[0])
    monkeypatch.setattr(time, "sleep", lambda seconds: now.__setitem__(0, now[0] + seconds))
    monkeypatch.setattr(public_http, "_state_path", lambda: output.parent / "pacing.json")

    def respond(request: Request, *, timeout: int) -> io.BytesIO:
        declaration = json.loads((output / "declaration.json").read_text())
        assert declaration["request_attempt_budget"] == 4
        assert declaration["inputs"] and declaration["code_sha256"] and declaration["sources"]
        assert isinstance(request.data, bytes)
        payload = json.loads(request.data)
        assert payload["type"] == "candleSnapshot"
        req = payload["req"]
        calls.append(req["coin"])
        if failure == "429":
            raise HTTPError(request.full_url, 429, "limited", Message(), None)
        raw = [
            {
                "t": timestamp,
                "T": timestamp + data.HOUR_MS - 1,
                "s": req["coin"],
                "i": "1h",
                "o": "100",
                "h": "100",
                "l": "100",
                "c": "100",
                "v": "1",
                "n": 1,
            }
            for timestamp in range(req["startTime"], req["endTime"] + 1, data.HOUR_MS)
        ]
        if failure == "inactive_first" and len(calls) == 1:
            raw[0]["v"] = "0"
        return io.BytesIO(json.dumps(raw).encode())

    monkeypatch.setattr(data, "urlopen", respond)
    return calls


def test_missing_inputs_preserve_both_trials_without_network(tmp_path: Path) -> None:
    result = run_unit_carry(tmp_path, tmp_path / "run")
    assert result["complete"] is False
    assert result["request_attempts"] == 0
    trials = result["trials"]
    assert isinstance(trials, list) and len(trials) == 2
    assert result == run_unit_carry(tmp_path, tmp_path / "run", replay=True)


def test_resolves_official_token_identity_and_common_quote() -> None:
    assert resolve_unit_market(metadata(), "BTC") == ("@200", 3)
    assert resolve_unit_market(metadata(), "ETH") == ("@201", 3)


@pytest.mark.parametrize("change", ["token_id", "name", "quote", "duplicate", "unknown"])
def test_rejects_aliases_wrong_quotes_and_malformed_unit_metadata(change: str) -> None:
    value = metadata()
    if change == "token_id":
        value["tokens"][2]["tokenId"] = "0x123"
    elif change == "name":
        value["tokens"][2]["name"] = "BTC"
    elif change == "quote":
        value["universe"][1]["tokens"] = [200, 150]
    elif change == "duplicate":
        value["tokens"].append(dict(value["tokens"][2]))
    else:
        value["tokens"][2]["typo"] = 1
    with pytest.raises(ValueError):
        resolve_unit_market(value, "BTC")


def test_rejects_undeclared_market() -> None:
    with pytest.raises(ValueError, match="BTC, ETH and SOL"):
        resolve_unit_market(metadata(), "DOGE")


def test_evaluation_accepts_utc_hour_window_without_requiring_midnight() -> None:
    perp = sample()
    result = evaluate_unit_carry(perp.candles, perp, sz_decimals=3)
    assert result.status == "historical_carry_lead_only"
    assert len(result.blocks) == 5
    assert result.blocks[0].start_ms == 19 * data.HOUR_MS
    assert all(block.end_ms - block.start_ms == 960 * data.HOUR_MS for block in result.blocks)
    assert result.blocks[-1].end_ms == perp.end_ms
    assert (
        result.live_eligible is result.consistent_return_demonstrated is result.existing_strategy_gate_passed is False
    )


def test_zero_funding_cannot_pass_unchanged_carry_gate() -> None:
    perp = sample(rate="0")
    result = evaluate_unit_carry(perp.candles, perp, sz_decimals=3)
    assert result.status == "rejected"
    assert result.stress.return_pct < 0
    assert len(result.reasons) == 2


def test_diagnostic_insolvency_is_recorded_without_erasing_candidate() -> None:
    perp = sample(rate="0.001")
    candles = tuple(
        replace(bar, open=D(100) + D(i) / 10, high=D(100) + D(i) / 10, low=D(100) + D(i) / 10, close=D(100) + D(i) / 10)
        for i, bar in enumerate(perp.candles)
    )
    perp = replace(perp, candles=candles)
    result = evaluate_unit_carry(candles, perp, sz_decimals=3)
    assert result.zero_positive_funding is None
    assert result.zero_positive_funding_error is not None and "margin" in result.zero_positive_funding_error
    assert result.status == "historical_carry_lead_only"


def test_collects_only_two_spot_windows_and_replays_without_writes_or_network(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    inputs(tmp_path)
    output = tmp_path / "run"
    calls = network(monkeypatch, output)
    result = run_unit_carry(tmp_path, output)
    assert result["complete"] is True
    assert result["request_attempts"] == len(calls) == 2
    assert calls == ["@200", "@201"]
    report = json.loads((output / "BTC-result.json").read_text())
    assert report["coin"] == "BTC" and report["token"] == "UBTC"
    assert report["sz_decimals"] == 3
    assert report["classification"].startswith("adaptive_extension")
    assert "depeg" in report["custody"]
    before = {path.name: (path.read_bytes(), path.stat().st_mtime_ns) for path in output.iterdir()}
    monkeypatch.setattr(data, "urlopen", lambda *args, **kwargs: pytest.fail("Replay contacted Hyperliquid"))
    assert run_unit_carry(tmp_path, output, replay=True) == result
    assert before == {path.name: (path.read_bytes(), path.stat().st_mtime_ns) for path in output.iterdir()}
    with pytest.raises(FileExistsError):
        run_unit_carry(tmp_path, output)


def test_first_429_stops_both_trials_without_retries(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    inputs(tmp_path)
    output = tmp_path / "run"
    calls = network(monkeypatch, output, failure="429")
    result = run_unit_carry(tmp_path, output)
    assert result["complete"] is False and result["request_attempts"] == len(calls) == 1
    report = json.loads((output / "ETH-result.json").read_text())
    assert "Collection stopped" in report["reasons"][0]
    monkeypatch.setattr(data, "urlopen", lambda *args, **kwargs: pytest.fail("Replay retried failed collection"))
    assert run_unit_carry(tmp_path, output, replay=True) == result


def test_parent_request_budget_cannot_be_escaped(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    inputs(tmp_path)
    output = tmp_path / "run"
    calls = network(monkeypatch, output)
    with public_http.public_request_budget(max_requests=1, retry_429=False):
        result = run_unit_carry(tmp_path, output)
    assert result["request_attempts"] == len(calls) == 1
    assert result["complete"] is False


def test_inactive_spot_response_is_preserved_and_other_market_still_tested(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    inputs(tmp_path)
    output = tmp_path / "run"
    calls = network(monkeypatch, output, failure="inactive_first")
    result = run_unit_carry(tmp_path, output)
    assert result["complete"] is False and len(calls) == 2
    assert (output / "BTC-spot-candles.json").is_file()
    assert json.loads((output / "BTC-result.json").read_text())["status"] == "untestable"
    assert json.loads((output / "ETH-result.json").read_text())["status"] == "historical_carry_lead_only"


@pytest.mark.parametrize(
    "name", ["BTC-spot-candles.json", "collection.json", "BTC-result.json", "ledger.md", "declaration.json"]
)
def test_replay_rejects_modified_artifacts(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, name: str) -> None:
    inputs(tmp_path)
    output = tmp_path / "run"
    network(monkeypatch, output)
    run_unit_carry(tmp_path, output)
    target = output / name
    target.write_bytes(target.read_bytes() + b" ")
    before = target.read_bytes()
    with pytest.raises(ValueError, match="differs|differ"):
        run_unit_carry(tmp_path, output, replay=True)
    assert target.read_bytes() == before


def test_replay_rejects_extra_files(tmp_path: Path) -> None:
    output = tmp_path / "run"
    run_unit_carry(tmp_path, output)
    (output / "unexpected").write_text("extra")
    with pytest.raises(ValueError, match="artifact set"):
        run_unit_carry(tmp_path, output, replay=True)


def test_replay_rejects_changed_cached_inputs(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    inputs(tmp_path)
    output = tmp_path / "run"
    network(monkeypatch, output)
    run_unit_carry(tmp_path, output)
    target = tmp_path / TRIALS[0].perp_file
    target.write_bytes(target.read_bytes() + b" ")
    with pytest.raises(ValueError, match="declaration differs"):
        run_unit_carry(tmp_path, output, replay=True)


def test_symlink_inputs_are_rejected_before_network_or_output(tmp_path: Path) -> None:
    target = tmp_path / SPOT_METADATA
    target.parent.mkdir(parents=True)
    target.symlink_to(tmp_path / "absent")
    with pytest.raises(ValueError, match="symlinks"):
        run_unit_carry(tmp_path, tmp_path / "run")
    assert not (tmp_path / "run").exists()


def test_missing_replay_directory_is_rejected(tmp_path: Path) -> None:
    with pytest.raises(ValueError, match="existing regular Unit carry directory"):
        run_unit_carry(tmp_path, tmp_path / "absent", replay=True)


def test_replay_rejects_symlink_even_with_identical_contents(tmp_path: Path) -> None:
    output = tmp_path / "run"
    run_unit_carry(tmp_path, output)
    saved = tmp_path / "saved-ledger.md"
    (output / "ledger.md").rename(saved)
    (output / "ledger.md").symlink_to(saved)
    with pytest.raises(ValueError, match="symlinks"):
        run_unit_carry(tmp_path, output, replay=True)


def test_missing_data_root_is_rejected_before_output(tmp_path: Path) -> None:
    with pytest.raises(ValueError, match="data root"):
        run_unit_carry(tmp_path / "absent", tmp_path / "run")
    assert not (tmp_path / "run").exists()


def test_unknown_evaluator_market_cannot_inherit_unit_identity() -> None:
    perp = replace(sample(), coin="HYPE")
    with pytest.raises(ValueError, match="BTC, ETH or SOL"):
        evaluate_unit_carry(perp.candles, perp, sz_decimals=3)


def sol_inputs(root: Path) -> None:
    inputs(root)
    path = root / SPOT_METADATA
    value = json.loads(path.read_text())
    value["tokens"].append(
        {
            "name": "USOL",
            "index": 254,
            "tokenId": "0x49b67c39f5566535de22b29b0e51e685",
            "szDecimals": 3,
            "weiDecimals": 8,
            "isCanonical": False,
        }
    )
    value["universe"].append({"name": "@156", "index": 156, "tokens": [254, 0], "isCanonical": False})
    path.write_text(json.dumps(value))
    native_path = root / PERP_METADATA
    native = json.loads(native_path.read_text())
    native["universe"].append({"name": "SOL", "szDecimals": 2})
    native_path.write_text(json.dumps(native))
    data.save_dataset(sample("SOL"), root / "datasets/sol-initial-4800h.json")


def test_sol_only_collects_one_declared_window_and_exactly_replays(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    sol_inputs(tmp_path)
    output = tmp_path / "sol"
    calls = network(monkeypatch, output)
    result = run_unit_carry(tmp_path, output, sol_only=True)
    assert result["complete"] is True and result["request_attempts"] == 1
    assert calls == ["@156"]
    trials = result["trials"]
    assert isinstance(trials, list) and len(trials) == 1
    declaration = json.loads((output / "declaration.json").read_text())
    assert declaration["study_mode"] == "sol_only"
    assert list(declaration["resolved"]) == ["SOL"]
    assert "datasets/btc-initial-4800h.json" not in declaration["inputs"]
    assert "datasets/eth-initial-4800h.json" not in declaration["inputs"]
    assert declaration["classification"] == "adaptive_extension_after_HYPE_BTC_ETH_rejections_not_untouched_holdout"
    report = json.loads((output / "SOL-result.json").read_text())
    assert report["coin"] == "SOL" and report["token"] == "USOL" and report["sz_decimals"] == 2
    assert len(report["blocks"]) == 5 and report["live_eligible"] is False
    assert not (output / "BTC-result.json").exists()
    before = {path.name: (path.read_bytes(), path.stat().st_mtime_ns) for path in output.iterdir()}
    monkeypatch.setattr(data, "urlopen", lambda *args, **kwargs: pytest.fail("Replay contacted Hyperliquid"))
    assert run_unit_carry(tmp_path, output, sol_only=True, replay=True) == result
    assert before == {path.name: (path.read_bytes(), path.stat().st_mtime_ns) for path in output.iterdir()}
    with pytest.raises(ValueError, match="declaration differs"):
        run_unit_carry(tmp_path, output, replay=True)


@pytest.mark.parametrize("failure", ["429", "inactive_first"])
def test_failed_sol_collection_keeps_single_trial_without_retry(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, failure: str
) -> None:
    sol_inputs(tmp_path)
    output = tmp_path / "sol"
    calls = network(monkeypatch, output, failure=failure)
    result = run_unit_carry(tmp_path, output, sol_only=True)
    assert result["complete"] is False and result["request_attempts"] == len(calls) == 1
    report = json.loads((output / "SOL-result.json").read_text())
    assert report["status"] == "untestable" and report["reasons"]
    assert result == run_unit_carry(tmp_path, output, sol_only=True, replay=True)


def test_sol_identity_mismatch_blocks_collection(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    sol_inputs(tmp_path)
    path = tmp_path / SPOT_METADATA
    value = json.loads(path.read_text())
    value["tokens"][-1]["tokenId"] = "0x123"
    path.write_text(json.dumps(value))
    output = tmp_path / "sol"
    calls = network(monkeypatch, output)
    result = run_unit_carry(tmp_path, output, sol_only=True)
    assert calls == [] and result["complete"] is False
    report = json.loads((output / "SOL-result.json").read_text())
    assert "official Unit identity" in report["reasons"][0]


def test_shortened_evaluator_window_cannot_replace_declared_history() -> None:
    perp = replace(
        sample(),
        candles=sample().candles[:2400],
        funding=sample().funding[:2400],
        end_ms=sample().start_ms + 2400 * data.HOUR_MS,
    )
    with pytest.raises(ValueError, match="4800"):
        evaluate_unit_carry(perp.candles, perp, sz_decimals=3)


def future_sample() -> data.Dataset:
    original = sample()
    current_hour = time.time_ns() // 1_000_000 // data.HOUR_MS * data.HOUR_MS
    offset = current_hour + data.HOUR_MS - original.end_ms
    return replace(
        original,
        start_ms=original.start_ms + offset,
        end_ms=original.end_ms + offset,
        fetched_at_ms=original.fetched_at_ms + offset,
        candles=tuple(
            replace(bar, start_ms=bar.start_ms + offset, end_ms=bar.end_ms + offset) for bar in original.candles
        ),
        funding=tuple(replace(event, time_ms=event.time_ms + offset) for event in original.funding),
    )


def test_evaluator_rejects_future_or_incomplete_hour_window() -> None:
    future = future_sample()
    with pytest.raises(ValueError, match="future|incomplete"):
        evaluate_unit_carry(future.candles, future, sz_decimals=3)


def test_future_inputs_never_trigger_requests(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    inputs(tmp_path)
    for spec in TRIALS:
        target = tmp_path / spec.perp_file
        target.unlink()
        data.save_dataset(replace(future_sample(), coin=spec.coin), target)
    network(monkeypatch, tmp_path / "run")
    monkeypatch.setattr(data, "urlopen", lambda *args, **kwargs: pytest.fail("Future window requested"))
    result = run_unit_carry(tmp_path, tmp_path / "run")
    assert result["complete"] is False and result["request_attempts"] == 0
