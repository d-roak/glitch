# Reproduce two hourly batch techniques

The [study declaration](worked-example.toml) freezes 22 cells across 11 intended
markets and two techniques. Each available cell evaluates the full window and
five chronological blocks under base and stress costs. Each block starts with
fresh capital. The experiment reuses inspected history and keeps live execution
eligibility false.

| Technique ID | Inputs at the decision | Rule |
| --- | --- | --- |
| `breakout_24_12` | Current close and earlier highs and lows | Enter beyond the preceding 24-bar channel. Exit beyond the opposite side of the preceding 12-bar channel. |
| `funding_carry_24` | Funding timestamps strictly before the candle end | After 24 consecutive hourly observations, go against the sign of mean funding when its magnitude exceeds 0.00001. Funding at the next open is excluded. |

Both implementations are registered in `glitch.techniques.TECHNIQUES`. They
take validated hourly history through read-only Decimal field protocols and
return one signed byte per completed candle. Values `-1`, `0`, and `1`
mean short, flat, and long target directions for the next open.

## Run the synthetic fixture

From the checkout root, run the focused test that CI uses to exercise the
console commands, including report rendering.

```sh
uv sync --locked
uv run --offline --locked pytest -v python/tests/batch_techniques_test.py python/tests/worked_example_test.py
```

The test writes synthetic BTC and HIP-3 gold histories, runs the
parity harness, and compares four trial files byte for byte. It
also verifies the 18 unavailable cells, nonzero trade counts, fee and funding
stress accounting, and rejection of an incompatible declaration.

## Run on cached datasets

Pass the local root containing the paths listed in `quant.batch.MARKETS`.
Choose a fresh output directory for each run. These commands read local cache
files only.

```sh
just parity-real . target/hourly-batch-parity
uv run --offline --locked glitch-lab report target/hourly-batch-parity/comparison.json --format markdown
```

The checkout’s parity harness freezes the TOML through Rust, registers the cache
with content and provenance hashes, and uses the Rust study runner to persist all
terminal outcomes in `study.sqlite3`. The standalone lab wheel provides the runner
and report renderer. The checkout owns the parity harness and its legacy dependencies.
Both paths use the same Python simulator, statistics, and consistency gate. The
harness declares the block boundaries and cost cases explicitly for the registered
techniques. The stress case raises fees and slippage and excludes funding receipts.
Identical trial JSON covers both cost cases, exact Decimal strings, every block,
and consistency reasons. Missing markets remain
unavailable in the ledger and report. The command fails if all markets are
missing, any compared trial differs, or a causality check fails.

Under `legacy/` and `lab/`, each available cell has its own JSON file.
`summary.json` records how many cells were compared or unavailable. Each
successful causality check includes 64 decision positions and
`"failure": null`. At each position it checks that truncating the inputs and
perturbing future candle prices and funding rates preserve the decision.
The sampled check and synthetic fixture provide migration diagnostics.

## Remaining integration

The worked example still uses the JSON cache and the Python accounting engine.
The Rust core now provides a separate `hourly-paper-v1` replay for hourly
three-direction signals. Run its offline regression fixture from the checkout.

```sh
cargo test --locked --offline -p glitch-engine --test hourly_paper
```

The replay rounds decimal products to 24 fractional places with half-even
rounding. It rounds the entry budget down, unit cost up, and the final order
size down to the declared lot precision. Funding at the open applies to the
position carried into that open, including the terminal exit. Intrabar funding
uses the candle open as a mark proxy. The replay returns fills, marked equity,
net funding debits, and skipped entries. It rejects insolvent paths.

Connecting the Rust replay to the TOML study, Arrow inputs, statistics and
consistency reports remains separate work. The original archived declarations
and results retain their code hashes. Replay of a frozen old study requires
its original sources.
