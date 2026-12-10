"""Keep the dashboard API completion signatures aligned with the sandbox inputs."""

import ast
import os
import re
from pathlib import Path

_ROOT = Path(__file__).resolve().parents[2]
# The editor lives in the glitch-web repository. CI checks it out and sets GLITCH_WEB_DIR.
_WEB = Path(os.environ.get("GLITCH_WEB_DIR", _ROOT.parent / "glitch-web"))


def _signatures(path: str, class_name: str) -> dict[str, str]:
    tree = ast.parse((_ROOT / path).read_text())
    body = next(node.body for node in tree.body if isinstance(node, ast.ClassDef) and node.name == class_name)
    signatures = {
        node.target.id: ast.unparse(node.annotation)
        for node in body
        if isinstance(node, ast.AnnAssign) and isinstance(node.target, ast.Name)
    }
    for node in body:
        if isinstance(node, ast.FunctionDef) and node.returns is not None:
            args = ast.unparse(node.args).removeprefix("self, ").removeprefix("self")
            signatures[node.name] = f"({args}) -> {ast.unparse(node.returns)}"
    return signatures


def test_strategy_editor_api_matches_real_sandbox_inputs() -> None:
    editor = _WEB / "src/strategy-language.ts"
    assert editor.is_file(), f"glitch-web checkout not found at {_WEB}; set GLITCH_WEB_DIR"
    source = editor.read_text()
    for name in ("Batch", "Candle", "Funding"):
        path = "python/src/glitch/techniques/_inputs.py" if name == "Batch" else "python/src/glitch/sandbox/_worker.py"
        expected = _signatures(path, name)
        if name == "Batch":
            # The worker always populates the protocol sequences with these concrete types.
            expected = {
                key: value.replace("Sequence[Bar]", "Sequence[Candle]").replace(
                    "Sequence[FundingEvent]", "Sequence[Funding]"
                )
                for key, value in expected.items()
            }
        section = source.split(f"  {name}: {{\n", 1)[1].split("\n  },", 1)[0]
        assert dict(re.findall(r'^    (\w+): \["([^"]+)"', section, re.MULTILINE)) == expected
