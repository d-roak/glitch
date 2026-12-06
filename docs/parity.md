# Python and Rust parity

`glitch-parity` is an unpublished test crate with its own lockfile. The binding source
archive omits the parity crate, so the binding uses the root lockfile. The reference fixture runs
the legacy `quant.polymarket.fee_for` function with synthetic market metadata.
Its Rust adapter uses integer arithmetic for this bounded input domain. The
adapter is a harness self-test. A migration must register its own production
implementation for comparison.

## Run the checks

- `just verify` runs the committed vectors and determinism matrix alongside the
  standard checks. Install the repository’s pinned Rust toolchain with rustfmt and clippy, cargo-nextest
  0.9.152 and cargo-deny. Python 3.12 or later can generate vectors using only
  the standard library and the applicable legacy module.
- `just parity` generates 100,000 cases per registered accounting function
  under `target/parity/`, runs the ignored nextest checks and diffs Python and
  Rust canonical output. Hosted Rust checks and nightly scheduling remain
  pending.
- `just parity-mutation` runs after building the fixture CLI. It copies the
  legacy accounting source into a temporary directory, changes the fee rounding
  from ceiling to down, generates fresh vectors and requires the Rust CLI to
  fail on the known rounding case. It leaves the working tree and the committed
  fixtures intact. To guard a different migration, adapt this procedure to
  mutate its rounding, fee or funding rule in an isolated copy. Capture the
  specific mismatch and verify that the original source passes.

The fee mutation produced this mismatch on the first vector.

```text
fee-000000: canonical bytes differ at offset 14
expected {"fee":"0.00000"}
actual   {"fee":"0.00001"}
```

## Add a migration adapter

1. Add a module selector and named function to `tools/parity/gen.py`. Give each
   function stable vector IDs, explicit valid and rejected edge cases, and a
   bounded seeded generator. Use `random.Random(seed).random()` with integer
   mapping for reproducible sampling. Compute expected results by calling the
   legacy implementation. Use synthetic inputs and public fixtures approved
   for the study.
2. Commit a small set with the adapter. For example, run
   `python3 tools/parity/gen.py polymarket --seed 167 --count 16`.
   Every JSONL row contains `id`, `fn`, `input` and `expected`. Keep object
   keys sorted and remove whitespace outside strings. Serialize money values
   as decimal strings at the declared scale, including trailing zeros. Use
   stable structured error codes for rejections.
3. In the Rust migration tests, add `glitch-parity` as a dev-dependency, load
   vectors with `load_vectors`, dispatch by the named function and pass the
   canonical output bytes to `assert_bit_exact`. Compare rejection outputs too.
   Connect the tests to both the committed and large runs. Preserve input order
   if running the adapter in parallel.
4. Declare every field that uses a tolerance in the adapter's output schema.
   A `ToleranceSpec` requires the function name, an output path classified as
   `Diagnostic` and a finite nonnegative absolute bound. Document the units
   and reason for each bound. Classify fees, prices, balances, size, exposure,
   funding and other money-related values as `Money` and compare them exactly.
   Unclassified fields and fields classified as `Exact` cannot use tolerances.

Run the same inputs twice, serial and parallel, under different Python hash
seeds, locales and time zones. The harness matrix exercises the legacy Python
API and Rust fixture CLI. Extend this matrix to production Rust entry points
and Python bindings when those land.

Use proptest for invariants and commit any generated `*.proptest-regressions`
files alongside the adapter after triage. Run with `PROPTEST_RNG_SEED=167` for reproducibility.
Use insta for readable diagnostic snapshots and commit reviewed snapshots.
Use `INSTA_UPDATE=no` for checks. Keep accounting equality in explicit byte
comparisons.

## Stage registry and cut-over checklist

`parity/stages.toml` inventories the migration modules in the golden manifest.
An empty `frozen_since` denotes a module without a declared Python source freeze.
`parity/test-map.json` uses each module name to group pytest node IDs and their
`golden:<manifest file>` or `rust:<test ID>` references. An empty map records
that traceability is pending. Declared references alone do not prove coverage.

From a source checkout, run `glitch parity report polymarket`. The JSON lists
the evidence required for cut-over. It exits 2 while evidence is missing.
Rust authority and retirement remain blocked pending evidence validation.
A night of synthetic agreement does not count toward prospective shadow days
or real-data study reproduction.

`just verify-polymarket` runs the 100,000-case production Polymarket
differential over synthetic inputs. `GLITCH_SHADOW=1` stops operator commands
before dispatch until a supported native adapter is available. The read-only
parity checklist remains available in that mode.
