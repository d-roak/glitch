import hashlib
import json
import sqlite3
from pathlib import Path

from glitch import _native


def test_declared_guards_keep_all_outcomes_and_do_not_repeat_finished_trials(tmp_path: Path) -> None:
    registry = str(tmp_path / "registry.sqlite3")
    day = 86_400_000
    source = "hyperliquid_proxy"
    inputs = {
        "permutation": b"frozen permutation data",
        "callback_failure": b"frozen permutation data",
        "stability": json.dumps([{"status": "measured", "score": 100}, {"status": "failed"}]).encode(),
        "predictive": json.dumps(
            [
                {
                    "event_id": str(i),
                    "label_source": source,
                    "decision_at_ms": i * day,
                    "baseline_at_ms": i * day,
                    "slot_start_ms": i * day,
                    "slot_end_ms": i * day + 1000,
                    "model": 0.01 if i % 2 else 0.02,
                    "executable_baseline": 0.03,
                    "outcome": False,
                }
                for i in range(1, 33)
            ]
        ).encode(),
        "changed": b"modified input",
    }
    blocked = {
        "kind": "blocked_permutation",
        "rows": 8,
        "plan": {
            "trial_id": "permutation",
            "score_unit": "gain",
            "seed": (1 << 64) - 1,
            "draws": 1000,
            "alpha_ppm": 50_000,
            "first_bar_ms": 0,
            "bar_ms": 1,
            "rows_per_block": 4,
            "label_horizon_ms": 4,
            "mode": "continuous",
            "matching": {"kind": "unrestricted"},
        },
    }
    guards = {
        "permutation": blocked,
        "callback_failure": blocked,
        "stability": {
            "kind": "parameter_stability",
            "plan": {
                "score_unit": "gain",
                "axes": [{"name": "window", "values": [5, 10]}],
                "points": [{"trial_id": "short", "values": [5]}, {"trial_id": "long", "values": [10]}],
                "chosen_trial_id": "short",
                "tolerance": 4,
                "catastrophic_below": -10,
            },
        },
        "predictive": {
            "kind": "paired_predictive",
            "plan": {
                "trial_id": "predictive",
                "primary_loss": "brier",
                "label_source": source,
                "fit_ended_at_ms": day - 1,
                "evaluation_start_ms": day,
                "evaluation_end_ms": 33 * day,
                "hac_lags": 1,
                "bootstrap_block_days": 2,
                "bootstrap_draws": 512,
                "seed": 782,
            },
        },
        "changed": blocked,
        "missing": blocked,
    }
    declaration = {
        "evaluator_sha256": "a" * 64,
        "trials": [
            {
                "id": name,
                "guard": guard,
                "input_sha256": hashlib.sha256(inputs.get(name, b"") if name != "changed" else b"original").hexdigest(),
            }
            for name, guard in guards.items()
        ],
    }
    calls: list[str] = []

    def gain(trial: str, data: bytes, order: list[int]) -> int:
        calls.append(trial)
        if trial == "callback_failure":
            raise ValueError("synthetic score failure")
        assert data == inputs[trial]
        return int(order[0] == 0)

    report = json.loads(_native.run_guard_study(registry, 1, json.dumps(declaration).encode(), inputs, gain))
    assert report["live_execution_eligible"] is False
    outcomes = {r["trial_id"]: r["outcome"] for r in report["results"]}
    assert {name: outcome["status"] for name, outcome in outcomes.items()} == {
        "permutation": "rejected",
        "callback_failure": "failed",
        "stability": "rejected",
        "predictive": "passed",
        "changed": "failed",
        "missing": "unavailable",
    }
    assert len(json.loads(outcomes["permutation"]["report_json"])["null_gains"]) == 1000
    assert json.loads(outcomes["stability"]["report_json"])["scores"][1]["status"] == "failed"
    assert calls == ["permutation"] * 1001 + ["callback_failure"]
    calls.clear()

    assert report == json.loads(
        _native.run_guard_study(registry, 2, json.dumps(declaration, sort_keys=True).encode(), {}, gain)
    )
    assert calls == []

    with sqlite3.connect(registry) as connection:
        entries = [
            json.loads(payload)
            for (payload,) in connection.execute("SELECT payload_json FROM ledger_entries ORDER BY id")
        ]
    assert all(entry["declaration_sha256"] == report["declaration_sha256"] for entry in entries)
    assert [entry["event"]["event"] for entry in entries] == ["guard_study_declared"] + [
        event for _ in guards for event in ("guard_attempt_started", "guard_attempt_finished")
    ]
