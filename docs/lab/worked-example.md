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

## Replay Python signals with Rust

The public wheel exposes `glitch.engine.replay_hourly` for direct offline
replay. From the checkout root, run the same synthetic example CI uses against
both the editable install and the built wheel.

```sh
uv sync --locked
uv run --offline --locked pytest -v python/tests/hourly_replay_test.py
```

The [fixture](../../python/tests/hourly_replay_test.py) calls each registered
technique with a `Batch` and passes its signed directions to the Rust replay.
The replay takes a list of candle rows `(start_ms, open, high, low, close)`,
a list of funding rows `(time_ms, rate)`, and a list of directions. All prices,
rates, and money inputs are decimal strings. Pass initial cash, exposure,
minimum notional, lot precision, fee and slippage in basis points, and the
funding credit policy explicitly as keyword arguments.

The returned JSON names the engine `hourly-paper-v1` and sets
`live_eligible` to false. It includes fills with fees, initial cash followed by
one marked equity value per candle, net funding debits, and skipped entries.
Money values are decimal strings. Invalid replay inputs raise an exception.

The replay rounds decimal products to 24 fractional places with half-even
rounding. It rounds the entry budget down, unit cost up, and the final order
size down to the declared lot precision. Funding at the open applies to the
position carried into that open, including the terminal exit. Intrabar funding
uses the candle open as a mark proxy. The replay rejects insolvent paths.

## Run the native TOML study

The [native declaration](native-hourly.toml) evaluates the same two registered
signals on the same 11 intended markets. It loads the validated cache into
Arrow record batches with unsigned millisecond timestamps and exact decimal
text columns. The technique adapter materializes immutable Decimal inputs.
The Rust replay receives the prices and funding rates as exact decimal strings.

```sh
uv sync --locked
uv run --offline --locked pytest -v python/tests/native_hourly_study_test.py
uv run --offline --locked python -m tools.native_hourly_study docs/lab/native-hourly.toml . target/hourly-native
uv run --offline --locked glitch-lab report target/hourly-native/comparison.json --format markdown
```

The pytest command generates the synthetic cache and checks the runner and
report in CI. The study command takes your cache root (here `.`) and a fresh
output directory. No cache dataset is downloaded. Missing markets remain in the
22-cell ledger. A failed replay or causality probe remains visible and gives the
command a failing exit status. A failed consistency gate is a research result.

Signals use the history available before each decision, including warmup
before a block boundary. Each block opens flat with 100 USDC and trades only
on the following open inside the block. The full window and each of the five
blocks reset position and cash. Entry exposure is 25%, minimum notional is
10 USDC, and lot precision is market-specific. Base crypto and HIP-3 fees are
4.5 and 9 bps respectively, with 2 bps of slippage and funding credits.
Stress fees are 9 and 27 bps with 10 bps of slippage and funding debits only.

Each completed cell writes the full window and five chronological blocks,
with base and stress trade count, return, drawdown, net profit factor, fees,
funding and skipped entries. Profit factor uses the change in cash from just
before entry through close, including boundary funding and both fees. It is
undefined when there is no gross loss. The cell JSON includes the corresponding
legacy metrics and native-minus-legacy return in percentage points per period
and cost case. The Markdown comparison shows native base returns and the
full-window delta. An example inspection of the synthetic BTC result yields
64 causality positions and `"failure": null`; the final cell also records the
native and legacy gate reasons.

The native engine's explicit rounding policy may produce differences from
legacy Decimal accounting, including lot boundaries and near-threshold
outcomes. The owner decision in #161 permits those differences. The existing
byte-equality example still compares the two Python-accounting paths. The
native comparison is exploratory reused history and keeps live eligibility
false. Use a new directory for new runs and preserve previously frozen
declarations and code hashes.

### Historical reference

The archived batch covered ten markets and retained S&P 500 as unavailable.
Its breakout returned losses in all ten base and stress cases. Funding carry
had four positive base markets and zero positive stress markets. Neither rule
passed the archived market gate. To compare a native run to those results,
match the cache SHA-256 values under `provenance/` to the archived declaration
before comparing windows and cost cases. The native CI fixture verifies the
comparison procedure on synthetic data. [Archived declaration](../experiments/strategy-batch-001-declaration.json)
and [complete trial ledger](../experiments/strategy-batch-001-ledger.md).
