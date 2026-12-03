"""Compare committed study provenance with the legacy Python snapshot."""

import argparse
import hashlib
import json
import re
import subprocess
import tomllib
from collections.abc import Iterator
from pathlib import Path

SHA256 = re.compile(r"[a-f0-9]{64}")


def read_manifest(root: Path) -> dict[str, str]:
    raw = (root / "legacy/MANIFEST.sha256").read_bytes()
    if not raw.endswith(b"\n") or b"\r" in raw:
        raise ValueError("Manifest must use LF and end with a newline")
    manifest: dict[str, str] = {}
    for line in raw.decode("utf-8").split("\n")[:-1]:
        digest, separator, path = line.partition("  ")
        if not separator or SHA256.fullmatch(digest) is None or path in manifest:
            raise ValueError(f"Invalid or duplicate manifest entry: {line!r}")
        if not path or any(part in {"", ".", ".."} for part in path.split("/")) or "\\" in path:
            raise ValueError(f"Invalid manifest path: {path!r}")
        manifest[path] = digest
    if list(manifest) != sorted(manifest):
        raise ValueError("Manifest must be sorted by path")
    return manifest


def git(root: Path, *args: str) -> bytes:
    return subprocess.check_output(["git", *args], cwd=root)


def snapshot(root: Path, commit: str) -> dict[str, str]:
    paths = git(root, "ls-tree", "-r", "--name-only", "-z", commit).decode().split("\0")
    selected = (
        path
        for path in paths
        if path.startswith("tests/")
        or (Path(path).parent == Path("quant") and path.endswith(".py"))
        or path in {"pyproject.toml", "uv.lock", ".python-version"}
    )
    return {path: hashlib.sha256(git(root, "cat-file", "blob", f"{commit}:{path}")).hexdigest() for path in selected}


def check_snapshot(root: Path) -> None:
    freeze_doc = (root / "legacy/FREEZE.md").read_text(encoding="utf-8")
    commits = re.findall(r"^Freeze commit: `([a-f0-9]{40})`$", freeze_doc, re.MULTILINE)
    if len(commits) != 1:
        raise ValueError("FREEZE.md must identify exactly one full Git commit")
    manifest = read_manifest(root)
    expected = snapshot(root, commits[0])
    problems = [f"{path}: missing from manifest" for path in sorted(expected.keys() - manifest.keys())]
    problems += [f"{path}: absent from snapshot" for path in sorted(manifest.keys() - expected.keys())]
    problems += [
        f"{path}: manifest differs from Git blob"
        for path in sorted(manifest.keys() & expected.keys())
        if manifest[path] != expected[path]
    ]
    if problems:
        raise ValueError("\n".join(problems))


def check_frozen(root: Path) -> None:
    manifest = read_manifest(root)
    status = tomllib.loads((root / "legacy/STATUS.toml").read_text(encoding="utf-8"))
    if status.keys() != {"active", "frozen"}:
        raise ValueError("STATUS.toml requires active and frozen sections")
    groups: dict[str, list[str]] = {}
    for name, section in status.items():
        if not isinstance(section, dict) or section.keys() != {"paths"}:
            raise ValueError(f"{name}: expected a paths array")
        paths = section["paths"]
        if not isinstance(paths, list) or not all(isinstance(path, str) for path in paths):
            raise ValueError(f"{name}: expected a paths array of strings")
        groups[name] = paths

    listed = groups["active"] + groups["frozen"]
    if len(listed) != len(set(listed)) or set(listed) != manifest.keys():
        raise ValueError("Every manifest path must be classified exactly once")

    problems = []
    for path in sorted(groups["frozen"]):
        source = root / path
        if not source.is_file():
            problems.append(f"{path}: missing frozen file")
        elif source.is_symlink() or hashlib.sha256(source.read_bytes()).hexdigest() != manifest[path]:
            problems.append(f"{path}: SHA-256 mismatch or symlink")
    if problems:
        raise ValueError("\n".join(problems))


def code_maps(value: object, location: str = "") -> Iterator[tuple[str, object]]:
    if isinstance(value, dict):
        for key, child in value.items():
            pointer = f"{location}/{key.replace('~', '~0').replace('/', '~1')}"
            if key == "code_sha256":
                yield pointer, child
            yield from code_maps(child, pointer)
    elif isinstance(value, list):
        for index, child in enumerate(value):
            yield from code_maps(child, f"{location}/{index}")


def provenance_report(root: Path) -> str:
    manifest = read_manifest(root)
    lines = []
    for source in sorted((root / "docs/experiments").glob("*-provenance.json")):
        maps = list(code_maps(json.loads(source.read_text(encoding="utf-8"))))
        details = []
        matches = True
        for pointer, mapping in maps:
            if not isinstance(mapping, dict) or not mapping:
                raise ValueError(f"{source.name}{pointer}: expected a nonempty digest map")
            for name, recorded in sorted(mapping.items()):
                if not isinstance(recorded, str) or SHA256.fullmatch(recorded) is None:
                    raise ValueError(f"{source.name}{pointer}/{name}: invalid SHA-256 digest")
                path = name if "/" in name else f"quant/{name}"
                expected = manifest.get(path)
                result = "absent from manifest" if expected is None else "match" if expected == recorded else "mismatch"
                matches &= result == "match"
                details.append(f"  {pointer}/{name}: {result}")
        status = ("match" if matches else "stale") if maps else "no code_sha256"
        lines.extend([f"{source.name} — {status}", *details])
    return "\n".join(lines)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verify-blobs", action="store_true", help="also verify against the original Git blobs")
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    if args.verify_blobs:
        check_snapshot(root)
    print(provenance_report(root))
