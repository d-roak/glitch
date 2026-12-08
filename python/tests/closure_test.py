"""Offline regression tests for technique source provenance."""

from pathlib import Path

import pytest
from glitch.lab.closure import ClosureError, compute_closure


def write_sources(root: Path, sources: dict[str, str]) -> None:
    for name, source in sources.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(source, encoding="utf-8")


@pytest.fixture
def checkout(tmp_path: Path) -> Path:
    write_sources(
        tmp_path,
        {
            "glitch/__init__.py": "",
            "glitch/alpha.py": "from . import beta\nfrom project import signal\n",
            "glitch/beta.py": "import glitch.alpha\n",
            "project/__init__.py": "from .constants import VALUE\n",
            "project/constants.py": "VALUE = 1\n",
            "project/signal.py": "from math import sqrt\nfrom . import VALUE\n",
            "project/unrelated.py": "import socket\n",
        },
    )
    return tmp_path


def test_transitive_closure_and_stable_digest(checkout: Path) -> None:
    first = compute_closure(checkout, ["glitch.alpha", "project.signal"], project_packages=("project",))
    second = compute_closure(checkout, ["project.signal", "glitch.alpha"], project_packages=("project",))
    assert first == second
    assert list(first.files) == [
        "glitch/__init__.py",
        "glitch/alpha.py",
        "glitch/beta.py",
        "project/__init__.py",
        "project/constants.py",
        "project/signal.py",
    ]

    unrelated = checkout / "project/unrelated.py"
    unrelated.write_text("changed\n", encoding="utf-8")
    assert compute_closure(checkout, ["glitch.alpha"], project_packages=("project",)) == first

    for name in first.files:
        path = checkout / name
        source = path.read_bytes()
        path.write_bytes(source + b"# changed\n")
        changed = compute_closure(checkout, ["glitch.alpha"], project_packages=("project",))
        assert changed.sha256 != first.sha256
        assert first.changed_paths(changed) == (name,)
        path.write_bytes(source)


@pytest.mark.parametrize(
    "source",
    [
        "import urllib.request",
        "from urllib import request",
        "import socket",
        "import subprocess",
        "from os import environ",
        "import os as system\nvalue = system.environ",
        "from time import time as clock",
        "import random as rng\nvalue = rng.random()",
        "import time as clock\nvalue = clock.time()",
        "from datetime import datetime\nvalue = datetime.now()",
        "from datetime import date\nvalue = date.today()",
        "import importlib",
        "load = __import__",
        "exec('pass')",
        "reader = open\nreader('state/data.json')",
        "import glitch.wallet",
        "from glitch import execution",
        "import project.missing",
        "from .missing import signal",
        "from . import *",
        "from ... import alpha",
    ],
)
def test_rejects_unsafe_or_unresolved_transitive_source(checkout: Path, source: str) -> None:
    write_sources(checkout, {"project/constants.py": source})
    with pytest.raises(ClosureError) as error:
        compute_closure(checkout, ["glitch.alpha"], project_packages=("project",))
    assert error.value.path == "project/constants.py"
    assert error.value.line


def test_does_not_import_project_source(checkout: Path) -> None:
    write_sources(checkout, {"project/constants.py": "raise RuntimeError('must never execute')"})
    compute_closure(checkout, ["glitch.alpha"], project_packages=("project",))


def test_rejects_symlinked_source(checkout: Path) -> None:
    (checkout / "glitch/linked.py").symlink_to(checkout / "project/constants.py")
    with pytest.raises(ClosureError, match="symlink"):
        compute_closure(checkout, ["glitch.linked"])


def test_changed_paths_includes_added_and_removed_dependencies(checkout: Path) -> None:
    first = compute_closure(checkout, ["glitch.alpha"], project_packages=("project",))
    write_sources(
        checkout,
        {
            "glitch/alpha.py": "from .new import VALUE\n",
            "glitch/new.py": "VALUE = 1\n",
        },
    )
    current = compute_closure(checkout, ["glitch.alpha"], project_packages=("project",))
    assert first.changed_paths(current) == (
        "glitch/alpha.py",
        "glitch/beta.py",
        "glitch/new.py",
        "project/__init__.py",
        "project/constants.py",
        "project/signal.py",
    )


def test_parse_error_identifies_source_line(checkout: Path) -> None:
    write_sources(checkout, {"glitch/alpha.py": "\nif:\n"})
    with pytest.raises(ClosureError) as error:
        compute_closure(checkout, ["glitch.alpha"])
    assert error.value.path == "glitch/alpha.py"
    assert error.value.line == 2
