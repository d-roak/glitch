"""Keep execution dependencies out of the Rust research workspace crates."""

import json
import subprocess
from collections import deque
from pathlib import Path
from typing import TypedDict

import pytest

ROOT = Path(__file__).resolve().parents[2]


class Package(TypedDict):
    id: str
    name: str


class Node(TypedDict):
    id: str
    dependencies: list[str]


class Resolve(TypedDict):
    nodes: list[Node]


class Metadata(TypedDict):
    packages: list[Package]
    resolve: Resolve
    workspace_members: list[str]


def execution_crate(name: str) -> bool:
    return name == "glitch-journal" or name.startswith("glitch-exec-")


def violations(metadata: Metadata) -> list[str]:
    names = {package["id"]: package["name"] for package in metadata["packages"]}
    graph = {node["id"]: node["dependencies"] for node in metadata["resolve"]["nodes"]}
    failures: list[str] = []
    for member in metadata["workspace_members"]:
        # The operator CLI also owns the execution entry points. The viewer lives in glitch-lab.
        if names[member] == "glitch-cli" or execution_crate(names[member]):
            continue
        pending: deque[tuple[str, ...]] = deque([(member,)])
        seen = {member}
        while pending:
            path = pending.popleft()
            package_id = path[-1]
            if execution_crate(names[package_id]):
                failures.append(" -> ".join(names[step] for step in path))
                continue
            for dependency in graph[package_id]:
                if dependency not in seen:
                    seen.add(dependency)
                    pending.append((*path, dependency))
    return sorted(failures)


def test_workspace_execution_dependency_boundary() -> None:
    # All features include optional dependencies. Omitting a platform filter checks every target.
    result = subprocess.run(
        ["cargo", "metadata", "--locked", "--offline", "--all-features", "--format-version", "1"],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    )
    metadata: Metadata = json.loads(result.stdout)
    assert violations(metadata) == []


@pytest.mark.parametrize(
    ("research_dependencies", "expected"),
    [
        ([], []),
        (["journal-id"], ["glitch-viewer -> glitch-journal"]),
        (["helper-id"], ["glitch-viewer -> helper -> glitch-exec-future"]),
    ],
)
def test_dependency_checker(
    research_dependencies: list[str],
    expected: list[str],
) -> None:
    metadata: Metadata = {
        "packages": [
            {"id": "viewer-id", "name": "glitch-viewer"},
            {"id": "cli-id", "name": "glitch-cli"},
            {"id": "helper-id", "name": "helper"},
            {"id": "journal-id", "name": "glitch-journal"},
            {"id": "exec-id", "name": "glitch-exec-future"},
        ],
        "workspace_members": ["viewer-id", "cli-id", "journal-id", "exec-id"],
        "resolve": {
            "nodes": [
                {"id": "viewer-id", "dependencies": research_dependencies},
                {"id": "cli-id", "dependencies": ["journal-id"]},
                {"id": "helper-id", "dependencies": ["exec-id"]},
                {"id": "journal-id", "dependencies": []},
                {"id": "exec-id", "dependencies": ["journal-id"]},
            ]
        },
    }
    assert violations(metadata) == expected
