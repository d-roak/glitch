"""Deterministic synthetic diagnostics, never exchange observations or PnL."""

from __future__ import annotations

import hashlib
import json
from dataclasses import asdict, replace
from decimal import Decimal
from pathlib import Path

from quant.polymarket import (
    Book,
    Level,
    Market,
    PaperPortfolio,
    ProbabilityBounds,
    complete_set,
    estimate_buy,
    incremental_entry,
    scenario_up,
    threshold_dominance,
)

D = Decimal
NOW = 20_000


def _market(asset: str, interval: int, index: int) -> Market:
    return Market(
        asset=asset,
        condition_id=f"0x{index:064x}",
        up_token=str(index * 2),
        down_token=str(index * 2 + 1),
        start_ms=0,
        end_ms=interval * 1000,
        strike=D("100"),
        oracle="binance_candle" if interval == 3600 else "chainlink_twap60",
        twap_seconds=0 if interval == 3600 else 60,
        rule_hash=hashlib.sha256(f"synthetic:{asset}:{interval}:100".encode()).hexdigest(),
        tick_size=D("0.01"),
        min_shares=D("5"),
        fee_rate=D("0.07"),
        fee_exponent=1,
        up_inclusive=True,
    )


def _book(market: Market, side: str, price: str, now_ms: int = NOW) -> Book:
    return Book(
        market.condition_id,
        market.token_for(side),
        now_ms,
        now_ms,
        (Level(D("0.01"), D("100")),),
        (Level(D(price), D("100")),),
    )


def _cases(market: Market) -> list[dict[str, object]]:
    rows: list[dict[str, object]] = []

    def record(kind: str, passed: bool, details: object) -> None:
        if not passed:
            raise ValueError(f"Synthetic invariant failed: {market.asset}/{market.interval_seconds}/{kind}")
        rows.append(
            {
                "asset": market.asset,
                "interval_seconds": market.interval_seconds,
                "kind": kind,
                "checks_passed": passed,
                "details": details,
            }
        )

    shares = D("5")
    up, down = _book(market, "up", "0.49"), _book(market, "down", "0.49")
    cost = sum((estimate_buy(market, b, shares, now_ms=NOW).total_cost for b in (up, down)), D(0))
    erased = complete_set(market, up, down, shares, now_ms=NOW)
    record("fees_erase_gap", erased is None and cost > shares, {"cost": cost, "paired_payout": shares})

    discounted = complete_set(market, _book(market, "up", "0.45"), _book(market, "down", "0.45"), shares, now_ms=NOW)
    record(
        "complete_set_discount",
        discounted is not None and discounted.net_floor > 0 and not discounted.live_eligible,
        None if discounted is None else asdict(discounted),
    )

    high = replace(
        market,
        condition_id=f"0x{int(market.condition_id, 16) + 100:064x}",
        up_token=str(int(market.up_token) + 1000),
        down_token=str(int(market.down_token) + 1000),
        strike=D("101"),
        rule_hash=hashlib.sha256(f"synthetic:{market.asset}:{market.interval_seconds}:101".encode()).hexdigest(),
    )
    dominance = threshold_dominance(
        market, _book(market, "up", "0.45"), high, _book(high, "down", "0.45"), shares, now_ms=NOW
    )
    record(
        "ordered_thresholds",
        dominance is not None and dominance.net_floor > 0 and not dominance.live_eligible,
        None if dominance is None else asdict(dominance),
    )

    bounds = scenario_up(
        market,
        futures_price=D("100.5"),
        oracle_price=D("100.4"),
        futures_source_ms=NOW,
        oracle_source_ms=NOW,
        now_ms=NOW,
        volatility_per_sqrt_second=D("0.03"),
        basis_uncertainty=D("0.2"),
        twap_uncertainty=D("0.1"),
        probability_uncertainty=D("0.05"),
    )
    record("basis_probability", D(0) <= bounds.lower <= bounds.upper <= D(1), asdict(bounds))

    # Deliberately supplied probabilities test sizing rules, not predictive skill.
    portfolio = PaperPortfolio(cash_budget=D("20"))
    clips: list[object] = []
    for offset, lower in enumerate(("0.70", "0.75", "0.80", "0.85")):
        now = NOW + offset * 60_000
        assumed = ProbabilityBounds(
            market.condition_id, market.rule_hash, now, D(lower), D("0.9"), "supplied_probability_bounds"
        )
        portfolio, order = incremental_entry(
            market, _book(market, "up", "0.50", now), assumed, portfolio, side="up", now_ms=now
        )
        clips.append(None if order is None else asdict(order))
    record(
        "equal_clip_ladder",
        len(portfolio.entries) == 3
        and all(entry.shares == shares for entry in portfolio.entries)
        and clips[-1] is None
        and portfolio.spent <= portfolio.cash_budget,
        {"portfolio": asdict(portfolio), "orders": clips, "probabilities": "assumed_not_estimated"},
    )
    return rows


def run_scenarios(output: Path) -> dict[str, object]:
    if any(path.is_symlink() for path in (output, *output.parents)):
        raise ValueError("Scenario output must not use symlinks")
    if output.exists() or not output.parent.is_dir():
        raise ValueError("Scenario output must be a new file in an existing directory")
    assets, intervals = ["BTC", "ETH", "SOL"], [300, 900, 3600, 14400]
    cases = []
    for asset_index, asset in enumerate(assets):
        for interval_index, interval in enumerate(intervals):
            cases.extend(_cases(_market(asset, interval, 1 + asset_index * len(intervals) + interval_index)))
    source = Path(__file__).parent
    report: dict[str, object] = {
        "schema_version": 1,
        "study": "polymarket-scenarios-001",
        "evidence": "synthetic_accounting_only",
        "live_eligible": False,
        "observed_market_opportunities": None,
        "realized_pnl": None,
        "assets": assets,
        "intervals_seconds": intervals,
        "limitations": [
            "Invented prices, depth, rules and probability inputs; no captured exchange books.",
            "Positive paired payoff floors assume acquisition of both non-atomic legs.",
            "No prediction calibration, execution delay replay or measured settlement costs.",
            "Direct market discovery and eligibility requests returned HTTP 451 on 2026-09-17.",
        ],
        "source_sha256": {
            name: hashlib.sha256((source / name).read_bytes()).hexdigest()
            for name in ("polymarket.py", "polymarket_research.py")
        },
        "cases": cases,
    }
    encoded = json.dumps(report, default=str, indent=2, sort_keys=True, allow_nan=False) + "\n"
    with output.open("x", encoding="utf-8") as handle:
        handle.write(encoded)
    # Return the same JSON-compatible values written to disk, including Decimal strings.
    normalized: dict[str, object] = json.loads(encoded)
    return normalized
