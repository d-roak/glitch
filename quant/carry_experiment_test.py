from __future__ import annotations

from collections.abc import Callable
from dataclasses import replace
from decimal import Decimal
from pathlib import Path
from typing import cast
from urllib.request import Request

import pytest

from quant import data
from quant.carry_data_test import network as collector_network
from quant.carry_experiment import evaluate_carry, run_carry
from quant.data import HOUR_MS, MAX_BYTES, Candle, Dataset, Funding

D = Decimal
RATE = D("0.0001")


def network(monkeypatch: pytest.MonkeyPatch, output: Path, *, fail: str = "") -> list[str]:
    calls = collector_network(monkeypatch, output, fail=fail)
    # Shared pacing state is outside the immutable study, as it is in production.
    monkeypatch.setattr("quant.public_http._state_path", lambda: output.parent.parent / "pacing.json")
    return calls


def history(rate: Decimal = RATE) -> tuple[tuple[Candle, ...], Dataset]:
    count = 4800
    candles = tuple(
        Candle(i * HOUR_MS, (i + 1) * HOUR_MS, D(20), D(20), D(20), D(20), D(100), 10) for i in range(count)
    )
    funding = tuple(Funding(i * HOUR_MS, rate, D(0)) for i in range(count))
    perp = Dataset("mainnet", "HYPE", "1h", 0, count * HOUR_MS, count * HOUR_MS, candles, funding)
    return candles, perp


def test_positive_carry_is_only_a_mechanism_lead_and_no_credit_is_diagnostic() -> None:
    spot, perp = history()
    report = evaluate_carry(spot, perp, sz_decimals=2)
    assert report.status == "historical_carry_lead_only"
    assert report.live_eligible is False
    assert report.consistent_return_demonstrated is False
    assert report.existing_strategy_gate_passed is False
    assert report.zero_positive_funding is not None and report.zero_positive_funding.return_pct < 0
    assert len(report.blocks) == 5
    assert all(block.stress.return_pct > 0 for block in report.blocks)
    assert report.blocks[0].start_ms == 0
    assert report.blocks[-1].end_ms == 4800 * HOUR_MS


def test_zero_funding_cannot_pass_on_flat_prices_and_blocks_each_pay_fees() -> None:
    spot, perp = history(D(0))
    report = evaluate_carry(spot, perp, sz_decimals=2)
    assert report.status == "rejected"
    assert report.base.return_pct < 0
    assert all(block.stress.fees_usdc > 0 for block in report.blocks)
    assert sum(block.stress.fees_usdc for block in report.blocks) == report.stress.fees_usdc * 5


def test_no_credit_diagnostic_margin_failure_does_not_change_acceptance() -> None:
    spot, perp = history(D("0.002"))
    increasing = tuple(
        replace(bar, open=D(20) + D(i) / 80, high=D(20) + D(i) / 80, low=D(20) + D(i) / 80, close=D(20) + D(i) / 80)
        for i, bar in enumerate(spot)
    )
    report = evaluate_carry(increasing, replace(perp, candles=increasing), sz_decimals=2)
    assert report.status == "historical_carry_lead_only"
    assert report.zero_positive_funding is None
    assert report.zero_positive_funding_error is not None and "margin" in report.zero_positive_funding_error


def test_carry_requires_frozen_200_day_window() -> None:
    spot, perp = history()
    with pytest.raises(ValueError, match="4800"):
        evaluate_carry(spot[:-1], perp, sz_decimals=2)


def test_run_carry_never_overwrites_existing_output(tmp_path: Path) -> None:
    output = tmp_path / "carry"
    output.mkdir()
    with pytest.raises(FileExistsError):
        run_carry(output)
    assert list(output.iterdir()) == []


def test_missing_replay_never_calls_network(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    def deny_network(*args: object, **kwargs: object) -> None:
        raise AssertionError("Replay contacted the exchange")

    monkeypatch.setattr("quant.data.urlopen", deny_network)
    with pytest.raises(ValueError, match="Replay"):
        run_carry(tmp_path / "absent", replay=True)


def test_collection_is_declared_then_replay_preserves_every_byte(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    output = tmp_path / "carry"
    calls = network(monkeypatch, output / "data")
    respond = cast(Callable[..., object], vars(data)["urlopen"])

    def require_declaration(request: Request, *, timeout: int) -> object:
        assert (output / "declaration.json").is_file()
        assert not (output / "result.json").exists()
        return respond(request, timeout=timeout)

    monkeypatch.setattr(data, "urlopen", require_declaration)
    report = run_carry(output)
    assert report["status"] == "historical_carry_lead_only"
    assert 0 < len(calls) <= 20
    before = {
        str(path.relative_to(output)): (path.read_bytes(), path.stat().st_mtime_ns)
        for path in output.rglob("*")
        if path.is_file()
    }

    def deny_network(*args: object, **kwargs: object) -> None:
        raise AssertionError("Replay contacted the exchange")

    monkeypatch.setattr("quant.data.urlopen", deny_network)
    assert run_carry(output, replay=True) == report
    assert before == {
        str(path.relative_to(output)): (path.read_bytes(), path.stat().st_mtime_ns)
        for path in output.rglob("*")
        if path.is_file()
    }


@pytest.mark.parametrize(
    "artifact",
    ["declaration.json", "data-hashes.json", "result.json", "ledger.md", "data/spot-candles.json", "unexpected.json"],
)
def test_replay_rejects_tampered_and_extra_files(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, artifact: str
) -> None:
    output = tmp_path / "carry"
    network(monkeypatch, output / "data")
    run_carry(output)
    path = output / artifact
    path.write_text("corrupt")
    with pytest.raises(ValueError, match="differs|differ"):
        run_carry(output, replay=True)
    assert path.read_text() == "corrupt"


def test_rate_limit_failure_is_preserved_and_replayed_without_retry(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    output = tmp_path / "carry"
    calls = network(monkeypatch, output / "data", fail="meta")
    report = run_carry(output)
    assert report["status"] == "untestable"
    assert calls.count("meta") == 1
    assert run_carry(output, replay=True) == report
    assert calls.count("meta") == 1
    with pytest.raises(FileExistsError):
        run_carry(output)


def test_replay_rejects_symlink_result(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    output = tmp_path / "carry"
    network(monkeypatch, output / "data")
    run_carry(output)
    result = output / "result.json"
    backup = tmp_path / "backup.json"
    result.rename(backup)
    result.symlink_to(backup)
    with pytest.raises(ValueError, match="artifact differs"):
        run_carry(output, replay=True)


def test_replay_bounds_artifact_reads(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    output = tmp_path / "carry"
    network(monkeypatch, output / "data")
    run_carry(output)
    (output / "result.json").write_bytes(b"x" * (MAX_BYTES + 1))
    with pytest.raises(ValueError, match="size limit"):
        run_carry(output, replay=True)


def test_one_losing_block_rejects_a_positive_full_period() -> None:
    spot, perp = history()
    perp = replace(
        perp,
        funding=tuple(replace(event, rate=D(0)) if i < 960 else event for i, event in enumerate(perp.funding)),
    )
    report = evaluate_carry(spot, perp, sz_decimals=2)
    assert report.stress.return_pct > 0
    assert report.blocks[0].stress.return_pct < 0
    assert all(block.stress.return_pct > 0 for block in report.blocks[1:])
    assert report.status == "rejected"
    assert any("all five" in reason for reason in report.reasons)


def test_drawdown_is_rejected_even_if_the_account_recovers() -> None:
    spot, perp = history()
    perp = replace(
        perp,
        funding=tuple(replace(event, rate=D("-0.001")) if i < 240 else event for i, event in enumerate(perp.funding)),
    )
    report = evaluate_carry(spot, perp, sz_decimals=2)
    assert report.stress.return_pct > 0
    assert report.stress.drawdown_pct < -5
    assert report.status == "rejected"
    assert any("drawdown" in reason for reason in report.reasons)


def test_carry_rejects_an_undeclared_market() -> None:
    spot, perp = history()
    with pytest.raises(ValueError, match="mainnet HYPE"):
        evaluate_carry(spot, replace(perp, coin="BTC"), sz_decimals=2)
