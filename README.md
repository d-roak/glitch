# Glitch quant

Hyperliquid perpetual algorithm research with cost-aware backtests, validated public data and a fail-closed execution boundary.

No strategy has demonstrated live profitability. The expanded screen tested 14 candidates across 10 markets; none met the declared consistency gates. Historical results do not authorize trading.

## Setup

```sh
uv sync --locked
just verify
```

`just audit` checks installed dependencies for known advisories. GitHub Actions runs the same verification commands and audit on pull requests and pushes to `main`, with pinned action commits and read-only repository permissions. Hosted CI requires a separately authorized push; local checks do not prove that a hosted run completed.

With `uv` and `just` installed and the local wallet config present, double-click `run.command` on macOS or run:

```sh
./run.command
```

This runs the verification gate, reads wallet balances and runs the fixed RWA research screen in `reports/rwa-v2`. Subsequent runs validate and reuse completed reports and retry missing markets against the original window. It preserves the earlier `rwa-initial` study. It does not start forward paper trading, submit orders or transfer funds. Both commands must be on the launching shell's PATH.

The local credential slot is `state/wallet.json` (gitignored, mode 0600). See [wallet setup](docs/wallet.md) before changing it. Replacing its key does not enable live execution. Never paste a replacement key into chat.

Results: [crypto screen](docs/experiments/initial-screen.md), [RWA screen](docs/experiments/rwa-screen.md). Local datasets and reports are ignored by git; preserve them to reproduce results after exchange history expires.

The [expanded results and remarks](docs/experiments/strategy-batch-001.md) include all 140 strategy–market trials. Reproduce them with `uv run glitch research-batch --output reports/strategy-batch-001-reproduction`.

For fresh public book and oracle observations, run `./observe.command` or `uv run glitch observe --output reports/prospective-003`. This captures one snapshot per invocation. `observe-series --output reports/prospective-003 --samples 2161` collects an explicit hourly foreground series. See [collection limits](docs/observations.md) and [offline forward evaluation](docs/forward.md). Existing studies stay unchanged; their collection-only declarations cannot be promoted retroactively into performance studies.

## Operating model

```text
public candles + funding → validated dataset → causal strategy + backtest
                                              ↓
                                 paper review and fixed risk limits
                                              ↓
                    persisted intent → risk check → Hyperliquid SDK → reconcile
```

Read [documentation](docs/README.md) and [operator rules](AGENTS.md) before using the CLI. All current CLI commands are public and read-only. The execution library is separate and supports native perps only.
