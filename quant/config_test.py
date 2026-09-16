from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path

import pytest

from quant.config import load_wallet_config


def config_file(tmp_path: Path, *, key: str = "0x" + "1" * 64) -> Path:
    path = tmp_path / "wallet.json"
    path.write_text(json.dumps({"network": "testnet", "address": "0x" + "2" * 40, "private_key": key}))
    path.chmod(0o600)
    return path


def test_private_key_never_appears_in_config_representation(tmp_path: Path) -> None:
    config = load_wallet_config(config_file(tmp_path))
    assert config.private_key not in repr(config)


def test_rejects_group_readable_private_key(tmp_path: Path) -> None:
    path = config_file(tmp_path)
    path.chmod(0o640)
    with pytest.raises(ValueError, match="owner-only"):
        load_wallet_config(path)


def test_empty_key_supports_read_only_setup(tmp_path: Path) -> None:
    assert load_wallet_config(config_file(tmp_path, key="")).private_key == ""


def test_invalid_json_does_not_include_its_contents(tmp_path: Path) -> None:
    path = tmp_path / "wallet.json"
    path.write_text("{private_key:secret-marker}")
    with pytest.raises(ValueError) as error:
        load_wallet_config(path)
    assert "secret-marker" not in str(error.value)


def test_rejects_oversized_config(tmp_path: Path) -> None:
    path = tmp_path / "wallet.json"
    path.write_text(" " * 4097)
    with pytest.raises(ValueError, match="4096"):
        load_wallet_config(path)


def test_rejects_unknown_fields(tmp_path: Path) -> None:
    path = config_file(tmp_path)
    row = json.loads(path.read_text())
    row["netwrok"] = "typo"
    path.write_text(json.dumps(row))
    with pytest.raises(ValueError, match="fields"):
        load_wallet_config(path)


def test_rejects_symlink_config(tmp_path: Path) -> None:
    link = tmp_path / "linked-wallet.json"
    link.symlink_to(config_file(tmp_path))
    with pytest.raises(ValueError, match="regular local file"):
        load_wallet_config(link)


def test_rejects_directory_config(tmp_path: Path) -> None:
    with pytest.raises(ValueError, match="regular local file"):
        load_wallet_config(tmp_path)


def test_rejects_fifo_without_waiting_for_writer(tmp_path: Path) -> None:
    path = tmp_path / "wallet.pipe"
    os.mkfifo(path, 0o600)
    command = (
        "from pathlib import Path; from quant.config import load_wallet_config; "
        f"load_wallet_config(Path({str(path)!r}))"
    )
    result = subprocess.run([sys.executable, "-c", command], capture_output=True, text=True, timeout=3, check=False)
    assert result.returncode != 0 and "regular local file" in result.stderr
