# Decimal backend spike

**Baseline:** `origin/main` at `a885588`. **Status:** evidence slice for #159. The production Python accounting and frozen study artifacts are unchanged.

## Recommendation

**Parity candidate: dec 0.4.11 with guarded logarithms.** It matched every measured primitive string and the buy-accounting slice. Native decNumber logarithms failed 702 comparisons. Use an internal extra-precision calculation only after validating correct rounding and exponent boundaries. The full #159 gate remains open because the paper and risk engines and archived-study replays are incomplete.

**New-engine candidate: dec 0.4.11 with explicitly declared rounding rules.** At the stated precision, guarded dec matched all 125,000 random divisions and 125,000 products, including products beyond fixed-width coefficient capacity. It preserves room for the high-precision contexts already in use. The other screens either rejected inputs, lost quantum or disagreed numerically. A future `candle_perp_v2` can replace the entry division followed by truncation with a single exact-ratio lot rule. The observed one-lot difference must be accepted as part of that engine declaration.

## Method

The standalone Cargo project under [tools/spikes/decimal](../../../tools/spikes/decimal) screens the requested pinned crates and a checked `i128` prototype. The Python oracle uses CPython 3.12.3 with explicit half-even contexts at 28, 50, 60 and 80 digits. A vector compares `str(Decimal)` byte for byte, including trailing zeros, scientific notation, and signed zero. An unavailable result counts as a mismatch. The report distinguishes native decNumber from a variant using 16 extra digits for `ln` before rounding to the target context.

- The seeded generator emits 1,000,000 vectors, balanced over eight operations and four contexts. Operands have 18–26 significant digits, mixed signs and variable exponents. Products can have 36–52 digits before rounding. Square root and logarithm inputs are positive. Random ceiling vectors use a five-place result quantum. Fixture vectors additionally exercise integer power and explicit one-micro-unit notional rounding.
- The in-process recorder instruments arithmetic in `quant.paper`, `quant.risk` and `quant.polymarket` without modifying their files. It captures unique successful decimal operations executed by 184 tests and a regenerated Polymarket synthetic study. The selected operations are addition, subtraction, multiplication, division, power, ceiling quantization and recognized unary decimal methods. A successful recorded operation checks arithmetic given Python's inputs. It does not check Rust branching, error outcomes or how Rust would calculate the next operand independently.
- The decNumber buy-depth slice independently ports the fee and ask-depth accumulation, using precision 60 per level and precision 28 for the final total. Seven distinct successful test estimates and three distinct successful study estimates match exactly for notional, fee, total cost and limit price. Python still supplies validated market, request and level inputs. The report comparison covers the accounting slice after preflight.
- The timed region includes parsing, context setup, arithmetic and canonical serialization. Rust allocation and reallocation requests in that region are counted. C allocations, if any, are outside that count. Adapter work and timer instrumentation affect absolute throughput. Run on x86-64 AMD EPYC Genoa with rustc 1.100.1 in release mode.
- The fastnum probes apply an explicit half-even context and round to the target significant digits after native D128 or D256 arithmetic. This can round twice or run out of digits. The bigdecimal reciprocal uses 24 guard digits and has no remainder-based proof of correct rounding. The fixed prototype checks arithmetic at 12 fractional places and rejects inputs or intermediates that do not fit. The common formatter uses decNumber storage, including for non-decNumber results. Its presence in the harness does not imply a C dependency of the other candidate libraries.

```bash
set -euo pipefail
scratch=$(mktemp -d)
spike=tools/spikes/decimal
export CARGO_TARGET_DIR="$scratch/target"

cargo fetch --locked --manifest-path "$spike/Cargo.toml"
cargo build --offline --locked --release --timings --manifest-path "$spike/Cargo.toml"

uv run --offline --no-sync python "$spike/probe.py" fixtures \
  "$scratch/fixtures.tsv" "$scratch/scenario.json" "$scratch/buys.tsv"
uv run --offline --no-sync python "$spike/probe.py" random > "$scratch/random.tsv"
test "$(wc -l < "$scratch/random.tsv")" -eq 1000000

"$CARGO_TARGET_DIR/release/decimal-spike" < "$scratch/fixtures.tsv" > "$scratch/fixtures-results.tsv"
"$CARGO_TARGET_DIR/release/decimal-spike" < "$scratch/random.tsv" > "$scratch/random-results.tsv"
"$CARGO_TARGET_DIR/release/decimal-spike" depth < "$scratch/buys.tsv"

uv run --offline --no-sync python "$spike/probe.py" paper-sensitivity
uv run --offline --no-sync python "$spike/probe.py" sensitivity "$scratch/sensitivity"
# Exit 1 with the expected trap failures.
uv run --offline --no-sync python "$spike/probe.py" inexact
```

Random input TSV SHA-256 is `22783bcc9baf10289b70293ce43783e4747ddbadbe5b32d0be58f05e4932b1be`. The fixture input TSV SHA-256 is `30fdc1cb64f4c59587142bdc31c5a9965980b53af1d71625f5dde2273a2ee34c`. Tests and replay use local inputs. Dependency retrieval is a separate setup step.

## Results

Each adapter saw the same 1,000,000 random vectors and 474 fixture vectors (414 test, 60 scenario). The square root and logarithm columns are subsets of the random mismatches, each out of 125,000. The final two columns cover the random run, including failed evaluations.

| Adapter | Random mismatches | Unavailable subset | Test / scenario mismatches | Square root | Logarithm | Ops/s | Rust allocations/op |
|---|---:|---:|---:|---:|---:|---:|---:|
| dec + 16 ln guard digits | 0 | 0 | 0 / 0 | 0 | 0 | 34,886 | 4.00 |
| dec, direct context | 702 | 0 | 0 / 0 | 0 | 702 | 43,768 | 4.00 |
| fastnum D128 | 452,682 | 0 | 24 / 0 | 95,305 | 95,292 | 24,177 | 6.83 |
| fastnum D256 | 149,725 | 0 | 24 / 0 | 35,936 | 36,008 | 5,814 | 6.83 |
| bigdecimal | 143,019 | 125,000 | 49 / 4 | 1 | 125,000 unavailable | 242,023 | 33.06 |
| rust_decimal | 710,296 | 246,251 | 24 / 0 | 117,159 | 124,463 | 409,280 | 3.50 |
| i128 fixed, 12 places | 908,565 | 891,692 | 226 / 36 | 125,000 unavailable | 125,000 unavailable | 1,139,894 | 7.86 |

The [raw results](../../../tools/spikes/decimal/results.tsv) record the first failing vector and actual result for each precision, suite and operation that failed. For example, the 28-digit logarithm of `4874328906947103269.6` ends in `6557` in CPython and `6558` with direct decNumber. Guarded dec matched all 125,000 sampled logarithms. A fixed guard digit count still needs adversarial tests and a rounding guarantee. Width limits and extra rounding affect the fastnum and rust_decimal screens. Fixed-width adapters also drop quantum in some zero results. BigDecimal's random errors are missing logarithms, ceiling results that lose negative zero, and one square-root last-digit disagreement.

The measured mismatch counts apply to these adapters and this corpus. They do not prove that broader shims could not improve a candidate. The fixed prototype lacks big-integer fallback, the full CPython quanta and transcendental functions.

A clean combined build took **21.1 s** in the initial screen, including the then-enabled D512 adapter and all dependency builds. Cargo timings showed **0.5 s** for `dec` plus **5.7 s** for the `decnumber-sys` build-script run, **3.5 s** for `bigdecimal`, **2.0 s** for `rust_decimal` and **1.4 s** for the `fastnum` library. These are elapsed Cargo unit timings from the same parallel build. Marginal clean build times for standalone production graphs remain unmeasured.

| Backend | Activated dependency footprint | License |
|---|---|---|
| dec / dec with guard digits | `decnumber-sys` (bundled C via `cc`), `libc`, `paste`, `static_assertions` | Apache-2.0. Bundled C package uses ICU terms |
| fastnum | Rust `bnum`, `num-traits`, `static_assertions` | MIT or Apache-2.0 |
| bigdecimal | Rust `num-bigint`, `num-integer`, `num-traits`, `libm` | MIT or Apache-2.0 |
| rust_decimal | Rust `arrayvec` and `num-traits` with the selected features | MIT |
| Checked i128 | Standard library arithmetic. Shares the harness formatter | No additional arithmetic dependency |

The dependency data comes from the pinned crates' manifests and the locked build. See [dec 0.4.11](https://crates.io/crates/dec/0.4.11), [decnumber-sys 0.1.6](https://crates.io/crates/decnumber-sys/0.1.6), [fastnum 0.7.5](https://crates.io/crates/fastnum/0.7.5), [bigdecimal 0.4.11](https://crates.io/crates/bigdecimal/0.4.11), and [rust_decimal 1.43.0](https://crates.io/crates/rust_decimal/1.43.0).

## Inexact traps and Rust call sites

The test-call hook trapped `Inexact` with **197 failed and 1,197 passed**. It attributes each escaping `Inexact` to the innermost production frame. This differs from the issue's scratch count of 199. The trap stops a test at its first escaping exception and cannot expose later sites in the same execution. It also does not replace traps in independently constructed contexts such as the 50-digit EMA contexts. Preserve those contexts and the 60/80-digit contexts explicitly even without a row here.

| Python location | Failures | Future Rust call site |
|---|---:|---|
| `paper.py:191 simulate` | 42 | `paper::simulate` entry size quotient before lot truncation |
| `carry.py:85 simulate_carry` | 47 | `carry::simulate_carry` |
| `relative.py:461 _log_price` | 33 | `relative::log_price`, then decimal-to-f64 |
| `ibs.py:87 simulate_ibs` | 14 | `ibs::simulate_ibs` |
| `forward.py:407 _fill` | 12 | `forward::fill` |
| `published.py:42 wilder_rsi` | 8 | `published::wilder_rsi` |
| `polymarket.py:301 fee_for` | 7 | `polymarket::fee_for`, 60-digit arithmetic then ceiling |
| `published.py:146 _squeeze` | 6 | `published::squeeze` |
| `experiment.py:37,38 candidate_signals` | 2 + 4 | `experiment::candidate_signals` |
| `candidates.py:55,56 _zscore` | 3 + 1 | `candidates::zscore` |
| `candidates.py:88 _carry` | 1 | `candidates::carry` |
| `candidates.py:124,126,128 signals_for` | 1 + 2 + 2 | `candidates::signals_for` |
| `strategy.py:29,30 moving_average_signals` | 3 + 1 | `strategy::moving_average_signals` |
| `tick_probe.py:155 _advance` | 2 | `tick_probe::advance` |
| `ema_vwap.py:51 signals` | 1 | `ema_vwap::signals` |
| `statistics.py:63 trade_statistics` | 1 | `statistics::trade_statistics` |
| `tick_quality.py:132 result` | 1 | `tick_quality::result` |
| `whale_analysis.py:320 _statistics` | 1 | `whale_analysis::statistics` |
| `forward_test.py:245 change_book` | 1 | Forward test fixture |

Also port decimal square root at `ibs.py:190` and `statistics.py:62`, and the 50-digit preview arithmetic at `ema_vwap_preview.py:71`. The trap count is a count of affected tests, not operation frequency.

## Explicit rounding and engine version

The focused `candle_perp_v2` prototype replaces just the division followed by lot truncation at `paper.py:191` with exact rational division and one explicit round toward zero at the lot exponent. The numerator and denominator are the same already-computed Decimal operands as in the baseline. All 22 successful `simulate` invocations in the paper test suite retained their complete result. A synthetic boundary changes from **1.000** to **0.999** (one lot of **0.001**) for numerator `999999999999999999999999` and denominator `999999999999999999999999.000001`. This is a semantic change even if the historical samples eventually happen to agree.

The five committed compact result files (`carry-001`, `ibs-001`, `ticks-001`, `unit-carry-001`, `unit-sol-001`) lack their raw market-data inputs in the Git tree. **Zero of five was eligible for replay**, so the changed count and magnitude for committed results are unknown. The offline Polymarket study generates its own inputs and has documentation but no committed result JSON. A separate sensitivity run widening the ambient context to 80 digits retained its explicit venue fee and notional rules and produced an identical JSON report (0 of 60 cases changed). It does not exercise candle entry sizing.

Any deliberate arithmetic change needs a separate engine ID and declaration. Preserve old source hashes and results. An exact lot rule is a candidate for a new ID only after completing the other declared rounding rules and replaying with archived inputs.

## Proposed `glitch-num` API (#168)

Keep the backend private and expose finite decimals, validated financial newtypes and integer tick/lot representations. Use explicit rounding in both the parity and new-engine APIs. Python bindings can exchange canonical strings. Only the relative-engine diagnostics adapter needs the CPython decimal-to-f64 result, behind the feature boundary in [#168](https://github.com/glitch-trading/glitch-core/issues/168).

```rust
pub struct Dec { /* private fields */ }
pub struct Price(Dec);
pub struct Qty(Dec);
pub struct Money(Dec);
pub struct Rate(Dec);
pub struct Lots(i128);
pub struct Ticks(i128);
pub struct Instrument {
    pub coin: String,
    pub sz_decimals: u32,
}

pub enum RoundingMode { HalfEven, Ceiling, Down, Floor, Up }
pub enum NumError {
    InvalidSyntax, InvalidContext, InvalidOperation, DivisionByZero,
    Overflow, Underflow, InexactConversion,
}

impl Dec {
    pub fn parse(text: &str) -> Result<Self, NumError>;
    pub fn to_canonical_string(&self) -> String;
    pub fn compare(&self, rhs: &Self) -> std::cmp::Ordering;
    pub fn checked_add(&self, rhs: &Self) -> Result<Self, NumError>;
    pub fn checked_sub(&self, rhs: &Self) -> Result<Self, NumError>;
    pub fn mul_round(&self, rhs: &Self, exponent: i32, mode: RoundingMode) -> Result<Self, NumError>;
    pub fn div_round(&self, rhs: &Self, exponent: i32, mode: RoundingMode) -> Result<Self, NumError>;
    pub fn quantize(&self, exponent: i32, mode: RoundingMode) -> Result<Self, NumError>;
    #[cfg(feature = "diagnostics")]
    pub fn to_f64_lossy(&self) -> Result<f64, NumError>;
}

impl Price { pub fn new(value: Dec) -> Result<Self, NumError>; }
impl Qty { pub fn new(value: Dec) -> Result<Self, NumError>; }
impl Money { pub fn new(value: Dec) -> Result<Self, NumError>; }
impl Rate { pub fn new(value: Dec) -> Result<Self, NumError>; }
impl Lots { pub fn from_dec_exact(value: &Qty, lot_exponent: i32) -> Result<Self, NumError>; }
impl Ticks { pub fn from_dec_exact(value: &Price, tick_exponent: i32) -> Result<Self, NumError>; }

pub mod py_context {
    use super::{Dec, NumError, RoundingMode};

    pub struct PyContext { /* private fields */ }
    pub struct Traps { /* private fields */ }

    impl PyContext {
        pub fn new(
            precision: u32, rounding: RoundingMode, emin: i32, emax: i32, traps: Traps,
        ) -> Result<Self, NumError>;
        pub fn default28() -> Self;
        pub fn half_even(precision: u32) -> Result<Self, NumError>;
        pub fn add(&self, lhs: &Dec, rhs: &Dec) -> Result<Dec, NumError>;
        pub fn sub(&self, lhs: &Dec, rhs: &Dec) -> Result<Dec, NumError>;
        pub fn mul(&self, lhs: &Dec, rhs: &Dec) -> Result<Dec, NumError>;
        pub fn div(&self, lhs: &Dec, rhs: &Dec) -> Result<Dec, NumError>;
        pub fn quantize(&self, value: &Dec, exponent: i32, mode: RoundingMode) -> Result<Dec, NumError>;
        pub fn normalize(&self, value: &Dec) -> Result<Dec, NumError>;
        pub fn pow_u32(&self, value: &Dec, exponent: u32) -> Result<Dec, NumError>;
        pub fn sqrt(&self, value: &Dec) -> Result<Dec, NumError>;
        pub fn ln(&self, value: &Dec) -> Result<Dec, NumError>;
    }
}
```

Define `default28` with precision 28, half-even rounding, `Emin=-999999`, `Emax=999999` and clamp off. `half_even` supplies the same exponent range and default CPython traps. Outside the parity module, exact add/subtract must reject overflow and multiplication/division require a mode and result exponent. The explicit-quantum operations should round directly from the exact mathematical value. Do not overload the multiplication or division operators. Validate financial newtypes at their existing consumer limits, including 24 significant digits and exponent magnitude 24 at the Hyperliquid risk boundary. Preserve quantum and signed zero when serializing `Dec`.

Specify round-to-nearest-even for transcendental calls regardless of context rounding. Match CPython's finite subnormal behavior and map signals at each call site before exposing this API. SDK adapters own any venue-specific conversion and exact round-trip validation. This proposal has no implementation dependency on the spike binary.

## Remaining scope

- Port the full paper simulator and risk validation/ledger accounting, and compare complete outputs and rejection behavior. Repeat the Polymarket port with every candidate that survives the primitive gate, including 0–4 fee exponents and rejection paths at the buy boundary.
- Add adversarial exponent, precision, trap, subnormal, tie and transcendental vectors. Specify a verified rounding strategy for `ln` and measure the final f64 conversion used by the relative engine.
- Replay the committed studies with original source and archived inputs to measure changed report fields, actual magnitudes, and hash impact. Measure marginal backend build time with isolated dependency graphs.
