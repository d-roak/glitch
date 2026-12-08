"""Keep execution and outbound dependencies out of offline Rust crates."""

import json
import subprocess
import tomllib
from collections import deque
from pathlib import Path
from typing import TypedDict

import pytest

ROOT = Path(__file__).resolve().parents[2]
NETWORK_OWNERS = {"glitch-collect", "glitch-feeds"}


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
    return name == "glitch-journal" or name.startswith(("glitch-exec-", "alloy"))


def outbound_crate(name: str) -> bool:
    return name in NETWORK_OWNERS | {"reqwest", "hyper", "tokio", "rustls"} or name.startswith(
        ("hyper-", "tokio-", "rustls-")
    )


def violations(metadata: Metadata) -> list[str]:
    names = {package["id"]: package["name"] for package in metadata["packages"]}
    graph = {node["id"]: node["dependencies"] for node in metadata["resolve"]["nodes"]}
    failures: list[str] = []
    for member in metadata["workspace_members"]:
        # The operator CLI also owns the execution entry points. The viewer lives in glitch-lab.
        member_name = names[member]
        if member_name in {"glitch-cli", "glitch-journal"} or member_name.startswith("glitch-exec-"):
            continue
        pending: deque[tuple[str, ...]] = deque([(member,)])
        seen = {member}
        while pending:
            path = pending.popleft()
            package_id = path[-1]
            name = names[package_id]
            if execution_crate(name) or (member_name not in NETWORK_OWNERS and outbound_crate(name)):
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
        (["network-id"], ["glitch-viewer -> tokio-rustls"]),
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
            {"id": "network-id", "name": "tokio-rustls"},
        ],
        "workspace_members": ["viewer-id", "cli-id", "journal-id", "exec-id"],
        "resolve": {
            "nodes": [
                {"id": "viewer-id", "dependencies": research_dependencies},
                {"id": "cli-id", "dependencies": ["journal-id"]},
                {"id": "helper-id", "dependencies": ["exec-id"]},
                {"id": "journal-id", "dependencies": []},
                {"id": "exec-id", "dependencies": ["journal-id"]},
                {"id": "network-id", "dependencies": []},
            ]
        },
    }
    assert violations(metadata) == expected


def test_lab_invariants_approved_python_runtime_dependencies() -> None:
    with (ROOT / "python" / "pyproject.toml").open("rb") as manifest:
        project = tomllib.load(manifest)["project"]
    # Review changes to this list alongside the dependency decision.
    assert sorted(project.get("dependencies", [])) == []
    assert {name: sorted(requirements) for name, requirements in project["optional-dependencies"].items()} == {
        "research": ["pyarrow==24.0.0"],
    }
