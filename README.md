# Glitch quant

Hyperliquid perpetual algorithm research with cost-aware backtests, validated public data and a fail-closed execution boundary.

No strategy has demonstrated live profitability. The expanded screen tested 14 candidates across 10 markets; none met the declared consistency gates. Historical results do not authorize trading.

## Setup

```sh
uv sync --locked
just verify
```

`just audit` checks installed dependencies for known advisories. GitHub Actions runs the same verification commands and audit on pull requests and pushes to `main`, with pinned action commits and read-only repository permissions. Hosted CI requires a separately authorized push; local checks do not prove that a hosted run completed.

With `uv` installed and the local wallet config present, double-click `run.command` on macOS or run:

```sh
./run.command
```

This reads wallet balances and runs the fixed RWA research screen. Subsequent runs reuse completed reports and retry missing markets against the original window. It does not start forward paper trading, submit orders or transfer funds. `uv` must be on the launching shell's PATH.

The local credential slot is `state/wallet.json` (gitignored, mode 0600). See [wallet setup](docs/wallet.md) before changing it. Replacing its key does not enable live execution. Never paste a replacement key into chat.

Results: [crypto screen](docs/experiments/initial-screen.md), [RWA screen](docs/experiments/rwa-screen.md). Local datasets and reports are ignored by git; preserve them to reproduce results after exchange history expires.

The [expanded results and remarks](docs/experiments/strategy-batch-001.md) include all 140 strategy–market trials. Reproduce them with `uv run glitch research-batch --output reports/strategy-batch-001-reproduction`.

For fresh public book and oracle observations, run `./observe.command` or `uv run glitch observe --output reports/prospective-002`. This captures one snapshot per invocation; it does not run a continuous strategy. See [observation limits](docs/observations.md).

## Operating model

```text
public candles + funding → validated dataset → causal strategy + backtest
                                              ↓
                                 paper review and fixed risk limits
                                              ↓
                    persisted intent → risk check → Hyperliquid SDK → reconcile
```

Read [documentation](docs/README.md) and [operator rules](AGENTS.md) before using the CLI. All current CLI commands are public and read-only. The execution library is separate and supports native perps only.
