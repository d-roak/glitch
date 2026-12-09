"""Regenerate the strategy API table from the Python input definitions."""

import argparse
import ast
from pathlib import Path


def table(source: Path, name: str) -> str:
    module = ast.parse(source.read_text(encoding="utf-8"))
    definition = next(node for node in module.body if isinstance(node, ast.ClassDef) and node.name == name)
    rows = [f"### `{name}`", "", "| Member | Type |", "| --- | --- |"]
    for node in definition.body:
        if isinstance(node, ast.AnnAssign):
            rows.append(f"| `{ast.unparse(node.target)}` | `{ast.unparse(node.annotation)}` |")
        if isinstance(node, ast.FunctionDef) and not node.name.startswith("_"):
            arguments = ast.unparse(node.args).removeprefix("self, ").removeprefix("self")
            result = ast.unparse(node.returns) if node.returns is not None else "Any"
            rows.append(f"| `{node.name}({arguments})` | `{result}` |")
    return "\n".join(rows)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="Fail if the checked-in table is stale.")
    args = parser.parse_args()
    page = Path(__file__).with_name("python-api.md").resolve()
    source = page.parents[3] / "python/src/glitch"
    worker = source / "sandbox/_worker.py"
    tables = [
        table(source / "techniques/_inputs.py", "Batch"),
        table(worker, "Candle"),
        table(worker, "Funding"),
    ]
    text = page.read_text(encoding="utf-8")
    start = "<!-- BEGIN GENERATED API -->\n"
    end = "<!-- END GENERATED API -->"
    before, remainder = text.split(start)
    _, after = remainder.split(end)
    generated = before + start + "\n" + "\n\n".join(tables) + "\n\n" + end + after
    if args.check:
        if text != generated:
            parser.exit(1, "The strategy API table is stale. Run generate_api.py to update it.\n")
    else:
        page.write_text(generated, encoding="utf-8")


if __name__ == "__main__":
    main()
