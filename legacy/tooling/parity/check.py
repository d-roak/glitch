"""Exercise canonical bytes across runners and prove the fee mutation is detected."""

import argparse
import os
import subprocess
import sys
import tempfile
from pathlib import Path

from tools.parity.gen import generate

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = ROOT / "crates/glitch-parity/tests/fixtures/fee.jsonl"
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
RUST = TARGET / "debug" / "glitch-parity"
PYTHON = (sys.executable, "-m", "tools.parity.gen", "polymarket")


def run(command: tuple[str, ...], output: Path, **environment: str) -> None:
    with output.open("wb") as stream:
        subprocess.run(command, cwd=ROOT, env={**os.environ, **environment}, stdout=stream, check=True)


def compare(actual: Path, expected: Path) -> None:
    subprocess.run(("diff", "-u", str(expected), str(actual)), check=True)


def matrix(directory: Path) -> None:
    assert next(generate(167, 1))["expected"] == {"fee": "0.00001"}
    generated = directory / "vectors.jsonl"
    baseline = directory / "python.jsonl"
    result = directory / "result.jsonl"
    run((*PYTHON, "--replay", str(FIXTURE)), baseline)
    for environment in (
        {"PYTHONHASHSEED": "0", "LC_ALL": "C", "TZ": "UTC"},
        {"PYTHONHASHSEED": "8675309", "LC_ALL": "C.UTF-8", "TZ": "Pacific/Honolulu"},
    ):
        for _ in range(2):
            run((*PYTHON, "--count", "16"), generated, **environment)
            compare(generated, FIXTURE)
            for mode in ("serial", "parallel"):
                flags = ("--parallel",) if mode == "parallel" else ()
                run((*PYTHON, "--replay", str(FIXTURE), *flags), result, **environment)
                compare(result, baseline)
                run((str(RUST), str(FIXTURE), mode), result, **environment)
                compare(result, baseline)
    print("Parity determinism matrix passed (Python replay and Rust CLI).")


def mutation(directory: Path) -> None:
    # Copy only the pure legacy module. Never edit the checked-out source or fixtures.
    quant = directory / "quant"
    quant.mkdir()
    (quant / "__init__.py").touch()
    source = (ROOT / "quant/polymarket.py").read_text(encoding="utf-8")
    original = 'fee.quantize(Decimal("0.00001"), rounding=ROUND_CEILING)'
    if source.count(original) != 1:
        raise ValueError("Expected exactly one fee rounding call to mutate")
    (quant / "polymarket.py").write_text(
        source.replace(original, original.replace("ROUND_CEILING", "'ROUND_DOWN'")), encoding="utf-8"
    )
    vectors = directory / "mutated.jsonl"
    with vectors.open("wb") as stream:
        subprocess.run(
            (*PYTHON, "--count", "16"),
            cwd=directory,
            env={**os.environ, "PYTHONPATH": str(ROOT)},
            stdout=stream,
            check=True,
        )
    result = subprocess.run((RUST, vectors, "serial"), capture_output=True, text=True, check=False)
    expected = 'fee-000000: canonical bytes differ at offset 14, expected {"fee":"0.00000"}, actual {"fee":"0.00001"}'
    if result.returncode != 1 or expected not in result.stderr.replace(r"\"", '"'):
        raise RuntimeError(f"Expected the specific one-unit fee mismatch, got {result.returncode}: {result.stderr}")
    print(result.stderr, end="")
    print("Mutation guard passed (the altered rounding rule failed parity).")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--large", type=Path)
    modes.add_argument("--mutation", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="parity-") as scratch:
        directory = Path(scratch)
        if args.mutation:
            mutation(directory)
        elif args.large:
            python = directory / "python.jsonl"
            rust = directory / "rust.jsonl"
            run((*PYTHON, "--replay", str(args.large)), python)
            run((str(RUST), str(args.large), "parallel"), rust)
            compare(python, rust)
            print("100,000 canonical Python/Rust outputs match.")
        else:
            matrix(directory)


if __name__ == "__main__":
    main()
