import json
import os
import subprocess
import sys
from pathlib import Path

import pytest
from glitch import _native

ROOT = Path(__file__).resolve().parents[2]


def comparison_input(tmp_path: Path) -> Path:
    source = ROOT / "docs" / "experiments" / "ibs-001-results.json"
    archived = json.loads(source.read_text(encoding="utf-8"))
    rows = []
    for case in ("base", "stress", "delay"):
        statistics = archived[case]["statistics"]
        rows.append(
            {
                "id": case,
                "n": statistics["trades"],
                "score": statistics["return_pct"],
                "note": f"Study {archived['status']}. Previously inspected history.",
            }
        )
    path = tmp_path / "comparison.json"
    path.write_text(
        json.dumps(
            {"study": "Frozen IBS study", "metric": "Net return (%)", "sample_unit": "daily pairs", "rows": rows}
        ),
        encoding="utf-8",
    )
    return path


def test_comparison_and_tear_sheets(tmp_path: Path) -> None:
    path = comparison_input(tmp_path)
    result = json.loads(_native.lab_main(["compare", str(path), "--json"]))
    assert result["selection_adjustment"] == "unadjusted"
    assert result["live_eligible"] is False
    assert [(row["id"], row["n"]) for row in result["rows"]] == [("delay", 198), ("base", 198), ("stress", 198)]
    for kind in ("html", "markdown"):
        args = ["report", str(path), "--format", kind]
        rendered = _native.lab_main(args)
        assert rendered == _native.lab_main(args)
        assert rendered == json.loads(_native.lab_main([*args, "--json"]))["content"]
        assert "unadjusted" in rendered
        assert "198" in rendered
        assert "Study rejected. Previously inspected history." in rendered
        assert "<script" not in rendered
        assert "https://" not in rendered
    assert "<svg" in _native.lab_main(["report", str(path)])


def test_leaderboard_rejects_missing_n(tmp_path: Path) -> None:
    path = comparison_input(tmp_path)
    payload = json.loads(path.read_text(encoding="utf-8"))
    del payload["rows"][0]["n"]
    path.write_text(json.dumps(payload), encoding="utf-8")
    with pytest.raises(ValueError, match="missing field `n`"):
        _native.lab_main(["compare", str(path)])


def test_lab_invariants_python_entry_point_is_offline(tmp_path: Path) -> None:
    path = comparison_input(tmp_path)
    check = """
import sys
from glitch.lab.cli import main
status = main()
assert not any(name == 'quant' or name.startswith('quant.') for name in sys.modules)
raise SystemExit(status)
"""
    result = subprocess.run(
        [sys.executable, "-I", "-c", check, "compare", str(path), "--json"],
        capture_output=True,
        check=True,
        text=True,
    )
    assert json.loads(result.stdout)["selection_adjustment"] == "unadjusted"


def test_exact_order_preserves_unavailable_results_and_escapes_text(tmp_path: Path) -> None:
    path = comparison_input(tmp_path)
    payload = json.loads(path.read_text(encoding="utf-8"))
    payload["study"] = "<script>alert(1)</script>"
    payload["rows"] = [
        {"id": "candidate", "n": 2, "score": "-1.0000000000000000000001"},
        {"id": "baseline", "n": 2, "score": "-1"},
        {"id": "ablation", "n": 0, "score": None, "note": "Missing | data\n<iframe>"},
    ]
    path.write_text(json.dumps(payload), encoding="utf-8")
    result = json.loads(_native.lab_main(["compare", str(path), "--json"]))
    assert [row["id"] for row in result["rows"]] == ["baseline", "candidate", "ablation"]
    html = _native.lab_main(["report", str(path)])
    markdown = _native.lab_main(["report", str(path), "--format", "markdown"])
    assert "<script>" not in html and "&lt;script&gt;" in html
    assert "<iframe>" not in html and "&lt;iframe&gt;" in html
    assert "| ablation | 0 | Unavailable | Missing &#124; data &#60;iframe&#62; |" in markdown


@pytest.mark.parametrize("score,n", [("NaN", 1), ("1", 0), ("1", -1)])
def test_invalid_scored_rows_are_rejected(tmp_path: Path, score: str, n: int) -> None:
    path = comparison_input(tmp_path)
    payload = json.loads(path.read_text(encoding="utf-8"))
    payload["rows"] = [{"id": "invalid", "n": n, "score": score}]
    path.write_text(json.dumps(payload), encoding="utf-8")
    with pytest.raises(ValueError):
        _native.lab_main(["compare", str(path)])


def test_console_script_is_installed() -> None:
    script = Path(sys.executable).with_name("glitch-lab")
    result = subprocess.run([script, "--help"], capture_output=True, check=True, text=True)
    assert "glitch-lab compare INPUT" in result.stdout


def test_serve_rejects_bad_options_without_opening_a_listener(tmp_path: Path) -> None:
    registry = str(tmp_path / "missing.db")
    with pytest.raises(ValueError, match="loopback"):
        _native.lab_main(["serve", registry, "--bind", "0.0.0.0:8080"])
    with pytest.raises(ValueError, match="Usage: glitch-lab"):
        _native.lab_main(["serve", registry, "--bind", "127.0.0.1:8080", "--bind", "[::1]:8080"])
    with pytest.raises(ValueError, match="No such file"):
        _native.lab_main(["serve", registry])
    assert not Path(registry).exists()


def test_lab_invariants_report_bytes_across_process_environments(tmp_path: Path) -> None:
    path = comparison_input(tmp_path)
    entry = "from glitch.lab.cli import main; raise SystemExit(main())"

    def render(flags: list[str], seed: str, tz: str, locale: str) -> bytes:
        environment = dict(os.environ, PYTHONHASHSEED=seed, TZ=tz, LC_ALL=locale)
        return subprocess.run(
            [sys.executable, *flags, "-c", entry, "report", str(path), "--json"],
            cwd=tmp_path,
            env=environment,
            capture_output=True,
            check=True,
            timeout=30,
        ).stdout

    # -I ignores PYTHONHASHSEED. Exercise isolation separately so seeded subprocesses honor it.
    expected = render(["-I"], "random", "UTC", "C")
    assert json.loads(expected)["content"]
    for seed, tz, locale in [
        ("0", "UTC", "C"),
        ("0", "UTC", "C"),
        ("1", "UTC", "C"),
        ("random", "UTC", "C"),
        ("0", "Asia/Tokyo", "C"),
        ("0", "UTC", "C.UTF-8"),
    ]:
        assert render(["-P", "-s"], seed, tz, locale) == expected, (seed, tz, locale)


def test_lab_invariants_fixed_report_html_budget(tmp_path: Path) -> None:
    path = tmp_path / "comparison.json"
    ids = [f"case-{index:03}" for index in range(100)]
    rows = [{"id": case_id, "n": 10, "score": "0.25"} for case_id in ids]
    path.write_text(
        json.dumps({"study": "Size budget", "metric": "Net return (%)", "sample_unit": "trades", "rows": rows}),
        encoding="utf-8",
    )
    html = _native.lab_main(["report", str(path), "--format", "html"])
    assert all(case_id in html for case_id in ids)
    assert len(html.encode("utf-8")) <= 64 * 1024
