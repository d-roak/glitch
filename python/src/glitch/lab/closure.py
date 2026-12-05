"""Compute a source manifest without importing technique code.

The allowlist is a static policy for reviewed research code. It does not
provide runtime isolation or prove that arbitrary Python is side-effect free.
"""

from __future__ import annotations

import ast
import json
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from hashlib import sha256
from pathlib import Path
from types import MappingProxyType

_ALLOWED_IMPORTS = frozenset(
    {
        "__future__",
        "bisect",
        "collections",
        "collections.abc",
        "dataclasses",
        "decimal",
        "enum",
        "fractions",
        "functools",
        "heapq",
        "itertools",
        "math",
        "operator",
        "statistics",
        "typing",
    }
)
_BLOCKED_NAMES = frozenset(
    {
        "__builtins__",
        "__dict__",
        "__getattr__",
        "__getattribute__",
        "__import__",
        "__loader__",
        "__spec__",
        "breakpoint",
        "compile",
        "delattr",
        "eval",
        "exec",
        "getattr",
        "globals",
        "locals",
        "open",
        "setattr",
        "vars",
    }
)


class ClosureError(ValueError):
    """A source could not be resolved or violated the import policy."""

    def __init__(self, path: str, line: int | None, reason: str) -> None:
        self.path = path
        self.line = line
        location = path if line is None else f"{path}:{line}"
        super().__init__(f"{location}: {reason}")


@dataclass(frozen=True)
class PythonClosure:
    """SHA-256 hashes keyed by sorted, checkout-relative POSIX paths."""

    files: Mapping[str, str]

    @property
    def sha256(self) -> str:
        payload = json.dumps(dict(self.files), sort_keys=True, separators=(",", ":"))
        return sha256(payload.encode("ascii")).hexdigest()

    def changed_paths(self, current: PythonClosure) -> tuple[str, ...]:
        """Return added, removed and changed source paths in sorted order."""
        return tuple(
            sorted(
                path
                for path in self.files.keys() | current.files.keys()
                if self.files.get(path) != current.files.get(path)
            )
        )


def _forbidden_module(name: str) -> bool:
    return any(part.split("_")[-1] in {"execution", "wallet"} for part in name.split("."))


class _Scanner:
    def __init__(self, root: Path, packages: frozenset[str]) -> None:
        self.root = root
        self.packages = packages
        self.files: dict[str, str] = {}

    def _source(self, name: str, path: str, line: int | None) -> Path | None:
        stem = self.root.joinpath(*name.split("."))
        package = stem / "__init__.py"
        module = stem.with_suffix(".py")
        for candidate in (stem, package, module):
            if candidate.is_symlink():
                raise ClosureError(path, line, f"symlink in source resolution for {name!r}")
        if package.is_file():
            return package
        if module.is_file():
            return module
        if stem.is_dir():
            raise ClosureError(path, line, f"namespace packages are unsupported: {name!r}")
        return None

    def visit(self, name: str, path: str, line: int | None, *, optional: bool = False) -> None:
        if _forbidden_module(name):
            raise ClosureError(path, line, f"forbidden module {name!r}")
        top = name.partition(".")[0]
        if top not in self.packages:
            if name in _ALLOWED_IMPORTS and self._source(top, path, line) is None:
                return
            raise ClosureError(path, line, f"import is outside the allowlist: {name!r}")

        parent, _, _ = name.rpartition(".")
        if parent:
            self.visit(parent, path, line)
            parent_source = self._source(parent, path, line)
            if parent_source is None or parent_source.name != "__init__.py":
                if optional:
                    return
                raise ClosureError(path, line, f"{parent!r} is not a package")

        source = self._source(name, path, line)
        if source is None:
            if optional:
                return
            raise ClosureError(path, line, f"cannot resolve module {name!r}")

        relative = source.relative_to(self.root).as_posix()
        if relative in self.files:
            return
        try:
            content = source.read_bytes()
            tree = ast.parse(content, filename=relative)
        except (OSError, ValueError, SyntaxError) as exc:
            error_line = exc.lineno if isinstance(exc, SyntaxError) else None
            raise ClosureError(relative, error_line, "cannot read or parse source") from exc

        self.files[relative] = sha256(content).hexdigest()
        package = name if source.name == "__init__.py" else parent
        for node in ast.walk(tree):
            self._check(node, relative, package)

    def _check(self, node: ast.AST, path: str, package: str) -> None:
        if isinstance(node, ast.Import):
            for alias in node.names:
                self.visit(alias.name, path, node.lineno)
        elif isinstance(node, ast.ImportFrom):
            self._from_import(node, path, package)
        elif isinstance(node, (ast.Name, ast.Attribute, ast.FunctionDef, ast.AsyncFunctionDef)):
            if isinstance(node, ast.Name):
                identifier = node.id
            elif isinstance(node, ast.Attribute):
                identifier = node.attr
            else:
                identifier = node.name
            if identifier in _BLOCKED_NAMES:
                raise ClosureError(path, node.lineno, f"forbidden name {identifier!r}")

    def _from_import(self, node: ast.ImportFrom, path: str, package: str) -> None:
        module = node.module or ""
        if node.level:
            parts = package.split(".") if package else []
            if node.level > len(parts):
                raise ClosureError(path, node.lineno, "relative import escapes the package")
            prefix = ".".join(parts[: len(parts) - node.level + 1])
            module = f"{prefix}.{module}" if module else prefix

        self.visit(module, path, node.lineno)
        for alias in node.names:
            if alias.name == "*" or alias.name in _BLOCKED_NAMES:
                raise ClosureError(path, node.lineno, f"forbidden import member {alias.name!r}")
            if module.partition(".")[0] in self.packages:
                # A from-import can resolve a package attribute or load a submodule.
                self.visit(f"{module}.{alias.name}", path, node.lineno, optional=True)


def compute_closure(
    root: Path,
    techniques: Sequence[str],
    *,
    project_packages: Sequence[str] = (),
) -> PythonClosure:
    """Scan named techniques and their static imports under a checkout root.

    Project packages must be regular packages or source modules at that root.
    Supply datasets as inputs to techniques. Direct file I/O is outside this policy.
    """
    packages = frozenset(("glitch", *project_packages))
    for package in sorted(packages):
        if not package.isidentifier():
            raise ClosureError(package, None, "expected a top-level package name")
    scanner = _Scanner(root.resolve(), packages)
    for name in sorted(set(techniques)):
        if not all(part.isidentifier() for part in name.split(".")) or name.partition(".")[0] not in packages:
            raise ClosureError(name, None, "expected a qualified project module name")
        scanner.visit(name, name, None)
    if not scanner.files:
        raise ClosureError(".", None, "at least one technique source is required")
    return PythonClosure(MappingProxyType(dict(sorted(scanner.files.items()))))
