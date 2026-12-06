"""Verify the frozen source tree and call only the original offline study entry points."""

import argparse
import hashlib
import json
import sys
from pathlib import Path

LEGACY = Path(__file__).resolve().parent
ENTRY_POINTS = (
    "ema_vwap.py",
    "ibs.py",
    "carry_experiment.py",
    "unit_carry.py",
    "replication.py",
    "pair_experiment.py",
)


def verify_sources(legacy: Path) -> dict[str, str]:
    manifest = {}
    for line in (legacy / "MANIFEST.sha256").read_text(encoding="utf-8").splitlines():
        digest, name = line.split("  ", 1)
        if name.startswith("quant/"):
            manifest[name] = digest
    package = legacy / "quant"
    if package.is_symlink() or {f"quant/{item.name}" for item in package.iterdir()} != manifest.keys():
        raise ValueError("Frozen quant file set differs from manifest")
    for name, digest in manifest.items():
        path = legacy / name
        if path.is_symlink() or not path.is_file() or hashlib.sha256(path.read_bytes()).hexdigest() != digest:
            raise ValueError(f"Frozen SHA-256 mismatch: {name}")
    return manifest


def unique_object(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"Duplicate declaration key: {key}")
        result[key] = value
    return result


def offline_guard(event: str, args: tuple[object, ...]) -> None:
    if event.startswith("socket.") or event in {"subprocess.Popen", "os.system", "os.posix_spawn", "os.exec"}:
        raise PermissionError(f"Offline replay blocked: {event}")
    if event == "import" and str(args[0]).split(".")[:2] in (
        ["quant", "cli"],
        ["quant", "execution"],
        ["quant", "polymarket_execution"],
        ["quant", "wallet"],
    ):
        raise ImportError("Execution and wallet modules are disabled during replay")


def replay(study: Path, data_root: Path) -> str:
    manifest = verify_sources(LEGACY)
    path = study / "declaration.json"
    if path.is_symlink() or not path.is_file() or path.stat().st_size > 16 * 1024 * 1024:
        raise ValueError("Expected a regular study declaration within the 16 MiB limit")
    declaration = json.loads(path.read_bytes(), object_pairs_hook=unique_object)
    hashes = declaration.get("code_sha256") if isinstance(declaration, dict) else None
    if not isinstance(hashes, dict) or not hashes:
        raise ValueError("Expected a nonempty recorded code_sha256 map")
    for name, digest in hashes.items():
        if manifest.get(f"quant/{name}") != digest or not isinstance(digest, str):
            raise ValueError(f"Recorded SHA-256 does not match frozen source: {name}")

    # IBS and Unit carry can hash other studies as library dependencies.
    entry = next((name for name in ENTRY_POINTS if name in hashes), None)
    if entry == "ema_vwap.py":
        from quant.ema_vwap import run_study

        run_study(study, replay=True)
    elif entry == "ibs.py":
        from quant.ibs import run_ibs

        run_ibs(data_root, study, replay=True)
    elif entry == "unit_carry.py":
        from quant.unit_carry import run_unit_carry

        mode = declaration.get("study_mode")
        if mode not in {"sol_only", "btc_eth"}:
            raise ValueError("Unknown frozen Unit carry study mode")
        run_unit_carry(data_root, study, replay=True, sol_only=mode == "sol_only")
    elif entry == "carry_experiment.py":
        from quant.carry_experiment import run_carry

        run_carry(study, replay=True)
    elif entry == "pair_experiment.py":
        from quant.pair_experiment import run_pairs

        run_pairs(study, hours=declaration["hours"], replay=True)
    elif entry == "replication.py":
        from quant.replication import run_replication

        run_replication(data_root, study, replay=True)
    else:
        raise ValueError("No supported offline replay entry point for this declaration")
    return entry


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("study", type=Path)
    parser.add_argument("--data-root", type=Path, default=Path("."))
    parser.add_argument("--offline", action="store_true", required=True)
    args = parser.parse_args()
    if not (sys.flags.isolated and sys.flags.no_site and sys.flags.dont_write_bytecode):
        parser.exit(2, "Replay requires python -I -S -B\n")
    sys.addaudithook(offline_guard)
    sys.path.insert(0, str(LEGACY))
    try:
        entry = replay(args.study.absolute(), args.data_root.absolute())
    except (OSError, ValueError, KeyError) as error:
        parser.exit(1, f"{error}\n")
    print(entry)


if __name__ == "__main__":
    main()
