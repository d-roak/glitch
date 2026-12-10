"""Static source checks for the Rust workspace and Python wheel."""

import ast
from pathlib import Path, PurePosixPath

EVM_KEY_PREFIX = "GLITCH_EVM_KEY_"
RUST_MARKERS = ("PRIVATE_KEY", "wallet.json", "state/", "HYPERLIQUID_", "POLYMARKET_", EVM_KEY_PREFIX)


def scan_rust(root: Path, allowed: dict[str, list[str]]) -> list[str]:
    for filename, markers in allowed.items():
        path = PurePosixPath(filename)
        if (
            len(path.parts) < 3
            or path.parts[0] != "crates"
            or (path.parts[1] != "glitch-cli" and not path.parts[1].startswith("glitch-exec-"))
            or ".." in path.parts
            or path.suffix != ".rs"
            or (EVM_KEY_PREFIX in markers and path.parts[1] != "glitch-exec-evm")
            or (path.parts[1] == "glitch-exec-evm" and {"HYPERLIQUID_", "POLYMARKET_"}.intersection(markers))
            or not markers
            or any(marker not in RUST_MARKERS for marker in markers)
        ):
            raise ValueError(f"invalid Rust source exception: {filename}")

    failures: list[str] = []
    for source in sorted((root / "crates").rglob("*.rs")):
        relative = source.relative_to(root).as_posix()
        exceptions = allowed.get(relative, [])
        for number, line in enumerate(source.read_text(encoding="utf-8").splitlines(), start=1):
            failures.extend(
                f"{relative}:{number}: {marker}"
                for marker in RUST_MARKERS
                if marker in line and marker not in exceptions
            )
    return failures


def scan_python(source: str) -> list[str]:
    failures: list[str] = []
    for node in ast.walk(ast.parse(source)):
        if isinstance(node, ast.Import):
            modules = [alias.name for alias in node.names]
        elif isinstance(node, ast.ImportFrom) and node.level == 0:
            modules = [node.module or ""]
        elif isinstance(node, ast.Constant) and isinstance(node.value, (str, bytes)):
            value = node.value.decode(errors="replace") if isinstance(node.value, bytes) else node.value
            modules = [value]
            components = value.replace("\\", "/").split("/")
            if "state" in components or "wallet.json" in components:
                failures.append(f"{node.lineno}: protected path component in literal")
            elif any(marker in value for marker in RUST_MARKERS):
                failures.append(f"{node.lineno}: protected marker in literal")
        else:
            continue
        if any(module == "quant" or module.startswith("quant.") for module in modules):
            failures.append(f"{node.lineno}: legacy quant reference")
    return failures
