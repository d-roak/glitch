"""Verify the committed language-neutral golden snapshots."""

from __future__ import annotations

import argparse
import fcntl
import hashlib
import json
import os
import re
import subprocess
from collections.abc import Mapping
from dataclasses import fields, is_dataclass
from datetime import datetime
from decimal import Decimal
from pathlib import Path
from tempfile import NamedTemporaryFile

ROOT = Path(__file__).resolve().parents[2]
CAP = 5_000_000
MODULES = ("data", "paper", "polymarket", "risk", "statistics", "tick_schema", "experiments")


def encode(value: object) -> object:
    if isinstance(value, Decimal):
        return str(value)
    if isinstance(value, datetime):
        return value.isoformat()
    if is_dataclass(value) and not isinstance(value, type):
        return {field.name: getattr(value, field.name) for field in fields(value)}
    if isinstance(value, frozenset):
        return sorted(value)
    if isinstance(value, Mapping):
        return dict(value)
    raise TypeError(f"Unsupported golden value of type {type(value).__name__}")


def canonical(value: object) -> bytes:
    return (
        json.dumps(value, default=encode, sort_keys=True, allow_nan=False, ensure_ascii=True, separators=(",", ":"))
        + "\n"
    ).encode()


def digest(blob: bytes) -> str:
    return hashlib.sha256(blob).hexdigest()


def git(*args: str) -> bytes:
    return subprocess.check_output(["git", *args], cwd=ROOT)


def read_manifest(blob: bytes) -> list[dict[str, str]]:
    entries = json.loads(blob)
    if not isinstance(entries, list) or canonical(entries) != blob:
        raise ValueError("Manifest must be a canonical JSON list")
    files: set[str] = set()
    versions: dict[str, int] = {}
    for entry in entries:
        if not isinstance(entry, dict):
            raise ValueError("Invalid manifest entry")
        source_key = "rust_source_sha256" if entry.get("module") == "hourly-replay" else "python_source_sha256"
        required = {"module", "file", "sha256", source_key, "created_in_commit"}
        if set(entry) not in (required, required | {"reason"}):
            raise ValueError("Invalid manifest entry fields")
        if not all(isinstance(value, str) for value in entry.values()):
            raise ValueError("Manifest fields must be strings")
        module = entry["module"]
        if module not in (*MODULES, "rounding-sites", "hourly-replay"):
            raise ValueError(f"Unknown module {module}")
        for key, width in (("sha256", 64), (source_key, 64), ("created_in_commit", 40)):
            if not re.fullmatch(rf"[0-9a-f]{{{width}}}", entry[key]):
                raise ValueError(f"Invalid manifest {key}")
        version = versions.get(module, 0) + 1
        name = f"{module}/{version:04d}-{entry['sha256']}.json"
        if entry["file"] != name or name in files:
            raise ValueError("Invalid or duplicate snapshot path")
        if version > 1 and not entry.get("reason", "").strip():
            raise ValueError("A regenerated snapshot requires a reason")
        files.add(name)
        versions[module] = version
    return entries


def verify(root: Path, base: bytes = b"[]\n") -> None:
    manifest = (root / "MANIFEST.json").read_bytes()
    entries = read_manifest(manifest)
    prior = read_manifest(base)
    if entries[: len(prior)] != prior:
        raise ValueError("Manifest must be append-only")
    expected = {"MANIFEST.json"}
    size = len(manifest)
    for entry in entries:
        name = entry["file"]
        path = root / name
        if path.is_symlink() or path.parent.is_symlink():
            raise ValueError(f"Symlink at snapshot path {name}")
        blob = path.read_bytes()
        if digest(blob) != entry["sha256"]:
            raise ValueError(f"Snapshot digest mismatch for {name}")
        if canonical(json.loads(blob)) != blob:
            raise ValueError(f"Snapshot must use canonical JSON: {name}")
        expected.add(name)
        size += len(blob)
    rounding = next((entry for entry in reversed(entries) if entry["module"] == "rounding-sites"), None)
    if rounding is not None:
        blob = (root / "rounding-sites.json").read_bytes()
        if digest(blob) != rounding["sha256"]:
            raise ValueError("Rounding inventory digest mismatch")
        expected.add("rounding-sites.json")
        size += len(blob)
    actual = {path.relative_to(root).as_posix() for path in root.rglob("*") if not path.is_dir() or path.is_symlink()}
    if expected != actual:
        raise ValueError("Golden tree contains untracked snapshot files")
    if size > CAP:
        raise ValueError("Golden tree exceeds the 5 MB cap")


def atomic_write(path: Path, blob: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with NamedTemporaryFile(dir=path.parent, delete=False) as handle:
        temp = Path(handle.name)
        try:
            handle.write(blob)
            handle.close()
            temp.replace(path)
        finally:
            temp.unlink(missing_ok=True)


def write_snapshot(root: Path, module: str, blob: bytes, source: str, commit: str, reason: str | None = None) -> None:
    root.mkdir(parents=True, exist_ok=True)
    directory = os.open(root, os.O_RDONLY | os.O_DIRECTORY)
    try:
        fcntl.flock(directory, fcntl.LOCK_EX)
        append_snapshot(root, module, blob, source, commit, reason)
    finally:
        os.close(directory)


def append_snapshot(root: Path, module: str, blob: bytes, source: str, commit: str, reason: str | None) -> None:
    if canonical(json.loads(blob)) != blob:
        raise ValueError("Snapshot must use canonical JSON")
    path = root / "MANIFEST.json"
    entries = []
    if path.exists():
        verify(root)
        entries = read_manifest(path.read_bytes())
    previous = [entry for entry in entries if entry["module"] == module]
    hash_ = digest(blob)
    name = f"{module}/{len(previous) + 1:04d}-{hash_}.json"
    if previous and (previous[-1]["sha256"], previous[-1]["python_source_sha256"]) == (hash_, source):
        return
    if previous and not (reason and reason.strip()):
        raise ValueError("A regenerated snapshot requires a reason")
    entry = {
        "module": module,
        "file": name,
        "sha256": hash_,
        "python_source_sha256": source,
        "created_in_commit": commit,
    }
    if reason:
        entry["reason"] = reason
    manifest = canonical([*entries, entry])
    read_manifest(manifest)
    size = sum((root / e["file"]).stat().st_size for e in entries) + len(blob) + len(manifest)
    alias = root / "rounding-sites.json"
    size += len(blob) if module == "rounding-sites" else alias.stat().st_size if alias.exists() else 0
    if size > CAP:
        raise ValueError("Golden tree exceeds the 5 MB cap")
    atomic_write(root / name, blob)
    if module == "rounding-sites":
        atomic_write(alias, blob)
    atomic_write(path, manifest)
    verify(root)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("module", choices=("verify",))
    parser.add_argument("--base", help="Git revision containing the prior manifest")
    args = parser.parse_args()
    base = b"[]\n"
    if args.base and git("ls-tree", args.base, "--", "golden/MANIFEST.json"):
        base = git("show", f"{args.base}:golden/MANIFEST.json")
    verify(ROOT / "golden", base)


if __name__ == "__main__":
    main()
