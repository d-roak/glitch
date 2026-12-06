"""Inventory the first escaping decimal.Inexact in each offline pytest case."""

from collections import defaultdict
from collections.abc import Iterator
from decimal import Context, Inexact, localcontext
from pathlib import Path

import pytest

from tools.golden.export import ROOT, canonical, git, source_revision, write_snapshot


class RoundingSites:
    def __init__(self) -> None:
        self.sites: dict[tuple[str, int, str], list[str]] = defaultdict(list)
        self.counts: dict[str, int] = defaultdict(int)
        self.unexpected: list[str] = []

    @pytest.hookimpl(wrapper=True)
    def pytest_runtest_call(self, item: pytest.Item) -> Iterator[None]:
        with localcontext(Context(prec=28)) as context:
            context.traps[Inexact] = True
            yield

    def pytest_exception_interact(self, node: pytest.Item, call: pytest.CallInfo[None]) -> None:
        failure = call.excinfo
        cause = failure.value if failure is not None else None
        while cause is not None and not isinstance(cause, Inexact):
            cause = cause.__cause__
        if call.when != "call" or cause is None:
            self.unexpected.append(node.nodeid)
            return
        frames = [
            (entry.path, entry.lineno + 1, entry.name)
            for entry in pytest.ExceptionInfo.from_exception(cause).traceback
            if isinstance(entry.path, Path) and entry.path.is_relative_to(ROOT / "quant")
        ]
        if not frames:
            self.unexpected.append(node.nodeid)
            return
        production = [frame for frame in frames if not frame[0].name.endswith("_test.py")]
        path, line, name = (production or frames)[-1]
        self.sites[(path.relative_to(ROOT).as_posix(), line, name)].append(node.nodeid)

    def pytest_runtest_logreport(self, report: pytest.TestReport) -> None:
        if report.when == "call" or report.skipped:
            self.counts[report.outcome] += 1


def main() -> None:
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reason")
    args = parser.parse_args()
    paths = git("ls-files", "quant/*.py").decode().splitlines()
    source, commit = source_revision(paths)
    inventory = RoundingSites()
    status = pytest.main(["quant", "-q", "--tb=no", "-p", "no:cacheprovider"], plugins=[inventory])
    failures = sum(map(len, inventory.sites.values()))
    if status != pytest.ExitCode.TESTS_FAILED or failures != inventory.counts["failed"] or inventory.unexpected:
        raise RuntimeError(f"Unexpected pytest outcome {status}: {inventory.unexpected}")
    output = {
        "schema_version": 1,
        "precision": 28,
        "trap": "Inexact",
        "outcomes": dict(inventory.counts),
        "sites": [
            {"file": file, "line": line, "function": name, "tests": sorted(tests)}
            for (file, line, name), tests in sorted(inventory.sites.items())
        ],
    }
    write_snapshot(ROOT / "golden", "rounding-sites", canonical(output), source, commit, args.reason)


if __name__ == "__main__":
    main()
