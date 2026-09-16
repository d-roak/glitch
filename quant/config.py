"""Local wallet configuration with no credential representation or network effects."""

from __future__ import annotations

import errno
import json
import os
import re
import stat
from dataclasses import dataclass, field
from pathlib import Path

from quant.data import _decode, _object


@dataclass(frozen=True)
class WalletConfig:
    network: str
    address: str
    private_key: str = field(repr=False)


def load_wallet_config(path: Path) -> WalletConfig:
    try:
        descriptor = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    except OSError as error:
        if error.errno == errno.ELOOP:
            raise ValueError("Wallet config must be a regular local file, not a symlink") from None
        raise
    try:
        metadata = os.fstat(descriptor)
        if not stat.S_ISREG(metadata.st_mode):
            raise ValueError("Wallet config must be a regular local file")
        # Inspect the opened inode, so replacing the path cannot change which
        # file's permissions are checked. Nonblocking open prevents FIFO hangs.
        with open(descriptor, "rb", closefd=False) as handle:
            raw = handle.read(4097)
    finally:
        os.close(descriptor)
    if len(raw) > 4096:
        raise ValueError("Wallet config exceeds 4096 bytes")
    try:
        config = _object(_decode(raw), "network address private_key")
    except (ValueError, UnicodeError, json.JSONDecodeError):
        raise ValueError("Wallet config must be valid JSON with network, address and private_key fields") from None
    network, address, key = config["network"], config["address"], config["private_key"]
    if not isinstance(network, str) or network not in ("mainnet", "testnet"):
        raise ValueError("Wallet network must be mainnet or testnet")
    if not isinstance(address, str) or re.fullmatch(r"0x[0-9a-fA-F]{40}", address) is None:
        raise ValueError("Wallet address must be a public 0x-prefixed address")
    if not isinstance(key, str) or key and re.fullmatch(r"0x[0-9a-fA-F]{64}", key) is None:
        raise ValueError("private_key must be empty or a 0x-prefixed 32-byte key")
    if key and stat.S_IMODE(metadata.st_mode) & 0o077:
        raise ValueError("Wallet config with a key must be owner-only; run chmod 600 on that file")
    return WalletConfig(network, address, key)
