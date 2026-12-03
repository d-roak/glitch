from importlib.metadata import version
from pathlib import Path
from subprocess import check_output
from typing import Any

import glitch
import pytest


def test_native_import_and_version() -> None:
    assert glitch.__version__ == version("glitch")
    assert glitch._native.ping() == "pong"


def test_ping_rejects_an_argument() -> None:
    ping: Any = glitch._native.ping
    with pytest.raises(TypeError):
        ping("unexpected")


def test_native_library_contents() -> None:
    library = Path(glitch._native.__file__)
    assert library.name.endswith(".abi3.so")
    symbols = check_output(["strings", str(library)]).lower()
    for forbidden in (b"reqwest", b"hyper", b"tokio", b"alloy"):
        assert forbidden not in symbols
    assert (library.parent / "py.typed").is_file()
    assert (library.parent / "_native.pyi").is_file()
