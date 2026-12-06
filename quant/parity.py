"""Read-only inventory and cut-over checklist for the Python-to-Rust migration."""

import json
import re
import tomllib
from dataclasses import dataclass
from pathlib import Path

_STAGES = {"python-authoritative", "shadow", "rust-authoritative", "retired"}
_CUTOVER_CHECKS = (
    "zero_diffs",
    "mapped_tests",
    "python_freeze",
    "real_data_replays",
    "clippy",
    "deny",
    "audit",
    "fourteen_shadow_days_or_full_study_reproduction",
    "owner_comment",
)


@dataclass(frozen=True)
class ModuleStage:
    stage: str
    frozen_since: str
    golden: tuple[str, ...]
    mapped_tests: int


def load_stages(root: Path) -> dict[str, ModuleStage]:
    registry = tomllib.loads((root / "parity/stages.toml").read_text(encoding="utf-8"))
    manifest = json.loads((root / "golden/MANIFEST.json").read_text(encoding="utf-8"))
    test_map = json.loads((root / "parity/test-map.json").read_text(encoding="utf-8"))
    golden: dict[str, set[str]] = {}
    for case in manifest:
        golden.setdefault(case["module"], set()).add(case["file"])
    modules = registry.get("modules")
    if set(registry) != {"modules"} or not isinstance(modules, dict) or modules.keys() != golden.keys():
        raise ValueError("Stage registry must cover the golden manifest modules exactly")
    if not isinstance(test_map, dict) or test_map.keys() != modules.keys():
        raise ValueError("Test map must cover the stage registry modules exactly")

    stages: dict[str, ModuleStage] = {}
    for name, row in modules.items():
        if not isinstance(row, dict) or set(row) != {"stage", "frozen_since", "golden"}:
            raise ValueError(f"{name}: invalid stage row")
        stage, freeze, cases = row["stage"], row["frozen_since"], row["golden"]
        if not isinstance(stage, str) or stage not in _STAGES:
            raise ValueError(f"{name}: invalid stage")
        if not isinstance(freeze, str) or (freeze and not re.fullmatch(r"[a-f0-9]{40}", freeze)):
            raise ValueError(f"{name}: invalid freeze commit")
        if (
            not isinstance(cases, list)
            or any(not isinstance(case, str) for case in cases)
            or len(cases) != len(set(cases))
            or set(cases) != golden[name]
        ):
            raise ValueError(f"{name}: golden references must match the module manifest entries")
        mappings = test_map[name]
        if not isinstance(mappings, dict):
            raise ValueError(f"{name}: test map must be an object")
        for python_id, target in mappings.items():
            if "::" not in python_id or not isinstance(target, str):
                raise ValueError(f"{name}: expected a Python test ID and parity target")
            kind, _, reference = target.partition(":")
            if not ((kind == "golden" and reference in cases) or (kind == "rust" and reference)):
                raise ValueError(f"{name}: invalid mapping for {python_id}")
        if stage in {"rust-authoritative", "retired"}:
            raise ValueError(f"{name}: authority changes require cut-over evidence validation")
        stages[name] = ModuleStage(stage, freeze, tuple(cases), len(mappings))
    return stages


def cutover_report(root: Path, module: str) -> dict[str, object]:
    stages = load_stages(root)
    if module not in stages:
        raise ValueError(f"Unknown parity module {module!r}")
    stage = stages[module]
    return {
        "module": module,
        "stage": stage.stage,
        "frozen_since": stage.frozen_since or None,
        "golden": stage.golden,
        "declared_test_mappings": stage.mapped_tests,
        "checks": dict.fromkeys(_CUTOVER_CHECKS, "missing"),
        "ready": False,
        "live_eligible": False,
    }
