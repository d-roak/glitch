# Glitch quant

## Operator commands

Run `cargo run --locked -p glitch-cli -- strategies` to print the fixed strategy catalog as JSON.
Install the `glitch` executable with `cargo install --locked --path crates/glitch-cli`.
Run `uv run glitch-lab --help` for lab commands and
`uv run glitch-lab research-polymarket --output reports/polymarket-scenarios.json`
to generate synthetic diagnostics in an existing output directory.

Older command examples below document historical studies. The Python `glitch` console
script has been retired. The remaining operator command ports and helper script migration are pending.

![Glitch](glitch.gif)

Hyperliquid perpetual and international Polymarket research with cost-aware tests and controlled execution libraries.

No strategy has demonstrated live profitability. The expanded screen tested 14 candidates across 10 markets; none met the declared consistency gates. Historical results do not authorize trading.

## Setup

```sh
uv sync --locked
just verify
```

Use the [Rust development guide](docs/rust.md) to install the pinned toolchain and
run the pre-push checks. Start with the [architecture](docs/architecture.md)
and [offline lab walkthrough](docs/lab/worked-example.md) for new research.

## Legacy Python commands

The commands below use the historical Python implementation, which remains
in the tree pending [#201](https://github.com/ziku-io/glitch/issues/201).

With `uv` and `just` installed and the local wallet config present, double-click `run.command` on macOS or run:

```sh
./run.command
```

This runs the verification gate, reads wallet balances and runs the fixed RWA research screen in `reports/rwa-v3`. Subsequent runs validate and reuse completed reports and retry missing markets against the original window. It preserves the earlier `rwa-initial` and `rwa-v2` studies. Version 3 liquidates at the last covered open rather than an uncovered funding boundary. It does not start forward paper trading, submit orders or transfer funds. Both commands must be on the launching shell's PATH.

The local credential slot is `state/wallet.json` (gitignored, mode 0600). See [wallet setup](docs/wallet.md) before changing it. Replacing its key does not enable live execution. Never paste a replacement key into chat.

Results: [crypto screen](docs/experiments/initial-screen.md), [RWA screen](docs/experiments/rwa-screen.md). Local datasets and reports are ignored by git; preserve them to reproduce results after exchange history expires.

The [expanded results and remarks](docs/experiments/strategy-batch-001.md) include all 140 strategy–market trials. Reproduce them with `uv run glitch research-batch --output reports/strategy-batch-001-reproduction`.

The [published-rule replication](docs/experiments/replication-001.md) tested 42 additional declared comparisons, including hourly RSI, squeeze breakouts, session reversal and 15-minute reversal. None passed. [Replication instructions](docs/replication.md) explain source adaptations and reproduce the saved results without exchange requests.

The [HYPE carry study](docs/experiments/carry-001.md) returned 2.44% at base costs and 2.18% under stress over 200 days, but failed the all-five-positive stress-block requirement. This was simulated spot/perpetual funding carry, not live profit or a passing strategy.

The objective is positive long-run expectancy after costs, not winning every trade or period. The [whale reconstruction study](docs/experiments/whales-001.md) preserves earlier gates, reinterprets positive carry results as historical leads and examines actual public wallet fills on both platforms. No inferred wallet strategy is validated for live use.

The same fixed carry test rejected [BTC and ETH](docs/experiments/unit-carry-001.md): both earned a positive full-period return but lost money in 3 of 5 stressed blocks. [SOL carry](docs/experiments/unit-sol-001.md) lost 0.09% under stress, with all 5 stressed blocks negative. These are separate paper accounts, not wallet returns.

The [BTC EMA(9) / UTC-session VWAP study](docs/experiments/ema-vwap.md) selects paper exit brackets on cached three-minute BTC perpetual data and evaluates a sealed chronological holdout.

The [daily relative-reversal test](docs/experiments/ibs-001.md) lost 18.40% at base costs across 198 BTC/ETH/SOL paired trades. The [internet research ledger](docs/experiments/internet-research-001.md) records all 47 declared comparisons, sources and remarks: 41 rejected, 6 untestable, no passing strategy.

For fresh public book and oracle observations, run `./observe.command` or `uv run glitch observe --output reports/prospective-004`. This captures one snapshot per invocation. `observe-series --output reports/prospective-004 --samples 2161` collects an explicit hourly foreground series. See [collection limits](docs/observations.md) and [offline forward evaluation](docs/forward.md). Older studies stay unchanged; `prospective-003` requires its original frozen code after the terminal-funding correction.

For one hour of public crypto and RWA ticks, run `uv run glitch capture-ticks --output reports/ticks-001 --seconds 3600`. The [tick recording guide](docs/ticks.md) covers request limits, storage, gaps and research restrictions. Use a new directory for each run; no wallet is accessed.

The [first recording](docs/experiments/ticks-001.md) saved 328,156 records across 8 markets, including 2 acquisition gaps. Its fixed 1-second-delayed imbalance diagnostic produced negative average markouts after the 9-bps cost stress on every market. No tick strategy is validated for trading.

[Polymarket research](docs/polymarket.md) adds BTC/ETH/SOL complementary-outcome checks and capped futures-relative paper entries. Run `uv run glitch-lab research-polymarket --output reports/polymarket-scenarios.json` for deterministic synthetic accounting diagnostics. These are not historical or live strategy returns. International market access returned HTTP 451 here; live integration remains blocked.

## Operating model

```text
public candles + funding → validated dataset → causal strategy + backtest
                                              ↓
                                 paper review and fixed risk limits
                                              ↓
                    persisted intent → risk check → Hyperliquid SDK → reconcile
```

Read [documentation](docs/README.md) and [operator rules](AGENTS.md) before using the CLI. Current CLI commands read public exchange data or run offline research; none sign orders. The Hyperliquid execution library supports native perps. Polymarket has a separate single-leg boundary with no default live market verifier and no automatic fund transfers.
