"""Run from the repository root with its Python environment."""

from __future__ import annotations

import argparse
import ast
import importlib.abc
import importlib.machinery
import json
import operator
import random
import sys
from collections import Counter
from decimal import ROUND_CEILING, ROUND_DOWN, Context, Decimal, Inexact, getcontext, localcontext
from fractions import Fraction
from functools import wraps
from pathlib import Path
from types import ModuleType

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT))
OPS = {"add": operator.add, "sub": operator.sub, "mul": operator.mul, "div": operator.truediv}
AST_OPS = {ast.Add: "add", ast.Sub: "sub", ast.Mult: "mul", ast.Div: "div", ast.Pow: "pow"}
MODULES = {"quant.paper", "quant.risk", "quant.polymarket"}
SEEN: set[tuple[str, int, str, str, str, str]] = set()
SUITE = ""
BUYS: set[tuple[str, ...]] = set()


def row(suite: str, op: str, a: Decimal, b: Decimal, result: Decimal) -> tuple[str, int, str, str, str, str]:
    return suite, getcontext().prec, op, str(a), str(b), str(result)


def record(op: str, a: object, b: object) -> object:
    result = operator.pow(a, b) if op == "pow" else OPS[op](a, b)
    if isinstance(result, Decimal) and isinstance(a, (Decimal, int)) and isinstance(b, (Decimal, int)):
        SEEN.add(row(SUITE, op, Decimal(a), Decimal(b), result))
    return result


def record_method(name: str, method, *args, **kwargs):
    result = method(*args, **kwargs)
    original = getattr(method, "__self__", None)
    if isinstance(original, Decimal) and isinstance(result, Decimal):
        if name == "quantize" and kwargs.get("rounding") == ROUND_CEILING:
            SEEN.add(row(SUITE, "ceil", original, args[0], result))
        elif name in {"sqrt", "ln", "normalize"}:
            SEEN.add(row(SUITE, name, original, Decimal(0), result))
    return result


class Instrument(ast.NodeTransformer):
    def visit_Call(self, node: ast.Call) -> ast.expr:
        self.generic_visit(node)
        if isinstance(node.func, ast.Attribute) and node.func.attr in {"quantize", "sqrt", "ln", "normalize"}:
            call = ast.Call(
                ast.Name("_decimal_spike_method", ast.Load()),
                [ast.Constant(node.func.attr), node.func, *node.args],
                node.keywords,
            )
            return ast.copy_location(call, node)
        return node

    def visit_BinOp(self, node: ast.BinOp) -> ast.expr:
        self.generic_visit(node)
        op = AST_OPS.get(type(node.op))
        if op is None:
            return node
        call = ast.Call(ast.Name("_decimal_spike_record", ast.Load()), [ast.Constant(op), node.left, node.right], [])
        return ast.copy_location(call, node)

    def visit_AugAssign(self, node: ast.AugAssign) -> ast.stmt:
        op = AST_OPS.get(type(node.op))
        if op is None or not isinstance(node.target, ast.Name):
            return node
        assignment = ast.Assign([node.target], ast.BinOp(ast.Name(node.target.id, ast.Load()), node.op, node.value))
        return ast.copy_location(self.visit(assignment), node)


class Loader(importlib.machinery.SourceFileLoader):
    def exec_module(self, module: ModuleType) -> None:
        tree = ast.parse(self.get_data(self.path), self.path)
        tree = ast.fix_missing_locations(Instrument().visit(tree))
        module.__dict__["_decimal_spike_record"] = record
        module.__dict__["_decimal_spike_method"] = record_method
        exec(compile(tree, self.path, "exec"), module.__dict__)
        if module.__name__ == "quant.polymarket":
            estimate = module.estimate_buy

            @wraps(estimate)
            def capture(market, book, shares, **kwargs):
                result = estimate(market, book, shares, **kwargs)
                asks = ",".join(f"{level.price}:{level.size}" for level in book.asks)
                BUYS.add(
                    (
                        SUITE,
                        str(shares),
                        str(market.fee_rate),
                        str(market.fee_exponent),
                        asks,
                        str(result.notional),
                        str(result.fee),
                        str(result.total_cost),
                        str(result.limit_price),
                    )
                )
                return result

            module.estimate_buy = capture


class Finder(importlib.abc.MetaPathFinder):
    def find_spec(self, fullname: str, path: object, target: object = None) -> importlib.machinery.ModuleSpec | None:
        if fullname in MODULES:
            source = ROOT.joinpath(*fullname.split(".")).with_suffix(".py")
            return importlib.util.spec_from_file_location(fullname, source, loader=Loader(fullname, str(source)))
        return None


def random_vectors(count: int) -> None:
    rng = random.Random(159)
    for i in range(count):

        def operand() -> Decimal:
            digits = rng.randint(18, 26)
            coefficient = rng.randrange(10 ** (digits - 1), 10**digits)
            return Decimal(f"{rng.choice(('', '-'))}{coefficient}E-{rng.randrange(31)}")

        a, b = operand(), operand()
        with localcontext(Context(prec=(28, 50, 60, 80)[(i // 8) % 4])):
            op = ("add", "sub", "mul", "div", "normalize", "ceil", "sqrt", "ln")[i % 8]
            if op in OPS:
                result = OPS[op](a, b)
            elif op == "normalize":
                result = a.normalize()
            elif op == "ceil":
                a = a.scaleb(-5)
                b = Decimal("0.00001")
                result = a.quantize(b, rounding=ROUND_CEILING)
            elif op == "sqrt":
                a = a.copy_abs()
                result = a.sqrt()
            else:
                a = a.copy_abs()
                result = a.ln()
            print(*row("random", op, a, b, result), sep="\t")


def fixture_vectors(output: Path, scenario: Path, buys: Path) -> int:
    import pytest

    global SUITE
    sys.meta_path.insert(0, Finder())
    SUITE = "pytest"
    code = pytest.main(["-q", "quant/paper_test.py", "quant/risk_test.py", "quant/polymarket_test.py"])
    if code:
        return int(code)
    from quant.polymarket_research import run_scenarios

    SUITE = "scenario"
    run_scenarios(scenario)
    output.write_text("".join("\t".join(map(str, v)) + "\n" for v in sorted(SEEN)))
    buys.write_text("".join("\t".join(v) + "\n" for v in sorted(BUYS)))
    return 0


def inexact() -> int:
    import pytest

    sites: Counter[str] = Counter()

    class Trap:
        @pytest.hookimpl(wrapper=True)
        def pytest_runtest_call(self, item: pytest.Item):
            with localcontext() as ctx:
                ctx.traps[Inexact] = True
                try:
                    return (yield)
                except Inexact as exc:
                    frames = []
                    tb = exc.__traceback__
                    leaf = item.nodeid
                    while tb is not None:
                        frame = tb.tb_frame
                        path = Path(frame.f_code.co_filename)
                        if path.is_relative_to(ROOT / "quant") and not path.name.endswith("_test.py"):
                            frames.append(f"{path.name}:{tb.tb_lineno} {frame.f_code.co_name}")
                        leaf = f"{path.name}:{tb.tb_lineno} {frame.f_code.co_name}"
                        tb = tb.tb_next
                    sites[frames[-1] if frames else f"outside quant production code ({leaf})"] += 1
                    raise

    code = pytest.main(["-q", "--tb=no"], plugins=[Trap()])
    for site, count in sorted(sites.items()):
        print(f"{site}\t{count}")
    return int(code)


def exact_lot(numerator: Decimal, denominator: Decimal, tick: Decimal) -> Decimal:
    exponent = tick.as_tuple().exponent
    if not isinstance(exponent, int):
        raise ValueError("Lot exponent must be finite")
    quantum = Decimal(f"1E{exponent}")
    lots = int(Fraction(numerator) / Fraction(denominator) / Fraction(quantum))
    return Decimal(f"{lots}E{exponent}")


def paper_sensitivity() -> int:
    import pytest

    from quant import paper

    source = Path(paper.__file__)
    tree = ast.parse(source.read_bytes(), str(source))
    simulate = next(node for node in tree.body if isinstance(node, ast.FunctionDef) and node.name == "simulate")

    class ExactLot(ast.NodeTransformer):
        replacements = 0

        def visit_Call(self, node: ast.Call) -> ast.expr:
            func = node.func
            if (
                isinstance(func, ast.Attribute)
                and func.attr == "quantize"
                and isinstance(func.value, ast.BinOp)
                and isinstance(func.value.op, ast.Div)
                and len(node.args) == 1
                and len(node.keywords) == 1
                and node.keywords[0].arg == "rounding"
                and isinstance(node.keywords[0].value, ast.Name)
                and node.keywords[0].value.id == "ROUND_DOWN"
            ):
                self.replacements += 1
                call = ast.Call(
                    ast.Name("_exact_lot", ast.Load()), [func.value.left, func.value.right, node.args[0]], []
                )
                return ast.copy_location(call, node)
            return self.generic_visit(node)

    transform = ExactLot()
    variant_globals = {**vars(paper), "_exact_lot": exact_lot}
    module = ast.Module(body=[transform.visit(simulate)], type_ignores=[])
    if transform.replacements != 1:
        raise ValueError("Expected one entry-sizing division in simulate")
    exec(compile(ast.fix_missing_locations(module), str(source), "exec"), variant_globals)
    baseline = paper.simulate
    checked = 0
    changed = 0

    @wraps(baseline)
    def compare(*args, **kwargs):
        nonlocal checked, changed
        result = baseline(*args, **kwargs)
        modified = variant_globals["simulate"](*args, **kwargs)
        checked += 1
        changed += repr(result) != repr(modified)
        return result

    paper.simulate = compare
    code = pytest.main(["-q", "quant/paper_test.py"])
    a = Decimal("999999999999999999999999")
    b = Decimal("999999999999999999999999.000001")
    lot = Decimal("0.001")
    print(
        json.dumps(
            {
                "successful_calls": checked,
                "changed_calls": changed,
                "boundary_context_then_floor": str((a / b).quantize(lot, rounding=ROUND_DOWN)),
                "boundary_exact_floor": str(exact_lot(a, b, lot)),
            }
        )
    )
    return int(code)


def scenario_sensitivity(directory: Path) -> int:
    from quant.polymarket_research import run_scenarios

    directory.mkdir()
    with localcontext(Context(prec=28)):
        baseline = run_scenarios(directory / "precision-28.json")
    with localcontext(Context(prec=80)):
        widened = run_scenarios(directory / "precision-80.json")
    changed = [
        index
        for index, (before, after) in enumerate(zip(baseline["cases"], widened["cases"], strict=True))
        if before != after
    ]
    print(
        json.dumps(
            {
                "cases": len(baseline["cases"]),
                "changed_case_indices": changed,
                "whole_report_matches": baseline == widened,
            }
        )
    )
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="mode", required=True)
    modes.add_parser("inexact")
    modes.add_parser("paper-sensitivity")
    sensitivity = modes.add_parser("sensitivity")
    sensitivity.add_argument("directory", type=Path)
    random_parser = modes.add_parser("random")
    random_parser.add_argument("--count", type=int, default=1_000_000)
    fixtures = modes.add_parser("fixtures")
    fixtures.add_argument("output", type=Path)
    fixtures.add_argument("scenario", type=Path)
    fixtures.add_argument("buys", type=Path)
    args = parser.parse_args()
    if args.mode == "inexact":
        return inexact()
    if args.mode == "paper-sensitivity":
        return paper_sensitivity()
    if args.mode == "sensitivity":
        return scenario_sensitivity(args.directory)
    if args.mode == "fixtures":
        return fixture_vectors(args.output, args.scenario, args.buys)
    random_vectors(args.count)
    return 0


if __name__ == "__main__":
    sys.exit(main())
