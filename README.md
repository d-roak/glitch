<p align="center">
  <img src="glitch.gif" alt="glitch">
</p>

# glitch Trading

## Repositories

This repository is the core: the Rust workspace, Python bindings, config, deploy files, docs and recorded evidence. The rest lives next to it under [glitch-trading](https://github.com/glitch-trading):

| Repository | Contents |
| --- | --- |
| [glitch-web](https://github.com/glitch-trading/glitch-web) | Dashboard, landing page and guide site builder. Clone it as `../glitch-web`; the feeds container and CI build the dashboard from it. |
| [glitch-charting](https://github.com/glitch-trading/glitch-charting) | Chart components used by the dashboard and the block builder. |
| [glitch-strategy](https://github.com/glitch-trading/glitch-strategy) | Demo Python strategies and a loader for the dashboard Strategies section. |
| [glitch-research](https://github.com/glitch-trading/glitch-research) | Research loop agents and new studies. |

## Operator commands

Run `cargo run --locked -p glitch-cli -- strategies` to print the fixed strategy catalog as JSON.
Install the `glitch` executable with `cargo install --locked --path crates/glitch-cli`.
Run `uv run glitch-lab --help` for lab commands and
`uv run glitch-lab research-polymarket --output reports/polymarket-scenarios.json`
to generate synthetic diagnostics in an existing output directory.

glitch is crypto-first. Market data and research include real-world assets (RWAs) on crypto venues, alongside Hyperliquid crypto perpetuals and Polymarket crypto up/down contracts. News and company profiles cover crypto only.

No strategy has demonstrated live profitability. The expanded screen tested 14 candidates across 10 markets; none met the declared consistency gates. Historical results do not authorize trading.

## Setup

```sh
uv sync --locked
just verify
```

Use the [Rust development guide](docs/rust.md) to install the pinned toolchain and
run the pre-push checks. Start with the [architecture](docs/architecture.md)
and [offline lab walkthrough](docs/lab/worked-example.md) for new research.

## Archived research

The original Python core, dependency pins, and comparison tooling are in
[the Python archive at `python-final`](docs/python-archive.md). The study reports below preserve
their historical results. Use the Rust CLI and Python research package for
current work. `./run.command` runs the verification suite and prints the
Rust strategy catalog. The retired observer launcher points to archive
inspection without contacting a venue.

Results: [crypto screen](docs/experiments/initial-screen.md), [RWA screen](docs/experiments/rwa-screen.md). Local datasets and reports are ignored by git; preserve them to reproduce results after exchange history expires.

The [expanded results and remarks](docs/experiments/strategy-batch-001.md) include all 140 strategy–market trials.

The [published-rule replication](docs/experiments/replication-001.md) tested 42 additional declared comparisons, including hourly RSI, squeeze breakouts, session reversal and 15-minute reversal. None passed. [Replication instructions](docs/replication.md) explain source adaptations and reproduce the saved results without exchange requests.

The [HYPE carry study](docs/experiments/carry-001.md) returned 2.44% at base costs and 2.18% under stress over 200 days, but failed the all-five-positive stress-block requirement. This was simulated spot/perpetual funding carry, not live profit or a passing strategy.

The objective is positive long-run expectancy after costs, not winning every trade or period. The [whale reconstruction study](docs/experiments/whales-001.md) preserves earlier gates, reinterprets positive carry results as historical leads and examines actual public wallet fills on both platforms. No inferred wallet strategy is validated for live use.

The same fixed carry test rejected [BTC and ETH](docs/experiments/unit-carry-001.md): both earned a positive full-period return but lost money in 3 of 5 stressed blocks. [SOL carry](docs/experiments/unit-sol-001.md) lost 0.09% under stress, with all 5 stressed blocks negative. These are separate paper accounts, not wallet returns.

The [BTC EMA(9) / UTC-session VWAP study](docs/experiments/ema-vwap.md) selects paper exit brackets on cached three-minute BTC perpetual data and evaluates a sealed chronological holdout.

The [daily relative-reversal test](docs/experiments/ibs-001.md) lost 18.40% at base costs across 198 BTC/ETH/SOL paired trades. The [internet research ledger](docs/experiments/internet-research-001.md) records all 47 declared comparisons, sources and remarks: 41 rejected, 6 untestable, no passing strategy.

See [historical collection limits](docs/observations.md) and
[offline forward evaluation](docs/forward.md) for the archived observer
protocol. Use `glitch summarize-ticks --capture <directory>` to verify an
existing finalized tick archive offline.

The [first recording](docs/experiments/ticks-001.md) saved 328,156 records across 8 markets, including 2 acquisition gaps. Its fixed 1-second-delayed imbalance diagnostic produced negative average markouts after the 9-bps cost stress on every market. No tick strategy is validated for trading.

[Polymarket research](docs/polymarket.md) adds BTC/ETH/SOL complementary-outcome checks and capped futures-relative paper entries. Run `uv run glitch-lab research-polymarket --output reports/polymarket-scenarios.json` for deterministic synthetic accounting diagnostics. These are not historical or live strategy returns. International market access returned HTTP 451 here; live integration remains blocked.

## Operating model

Python techniques produce research signals for the Rust replay engine.
Read the [architecture](docs/architecture.md), [research documentation](docs/README.md)
and [operator rules](AGENTS.md). Historical study results confer no live execution eligibility.

### Offline feed dashboard

Start the feed dashboard against a fresh or previously marked mock directory.
The jobs database must be named `jobs.sqlite3` inside that directory.

```sh
cargo run --locked -p glitch-feeds -- serve config/data-feeds.toml state/feed-mock state/feed-mock/jobs.sqlite3 --mock --web-dir ../glitch-web/dist
```

Build the dashboard with `pnpm --dir ../glitch-web build` first. The mock server uses
local JSON and ZIP/CSV responses, seeds current-month syncs on an empty
jobs database, and follows three Hyperliquid 5-minute feeds. The BTC feed
gets closed buckets, the ETH feed withholds its four newest closed buckets,
and the SOL feed's scheduled requests time out. Historical
Hyperliquid syncs omit the 4th, 11th and 18th UTC days when present. Source
RTT values model mock transport delays, and the dashboard calculates ingest
latency and freshness from the recorded timestamps. Binance ZIP generation
requires Python 3 and uses the same `unzip` reader as live archive collection.

## License

glitch is licensed under the [Business Source License 1.1](LICENSE) (BUSL-1.1). That is the default license. You may copy, modify, redistribute and make non-production use of it, and the Additional Use Grant in [LICENSE](LICENSE) also permits production use for non-commercial purposes (personal use, education, and academic or non-profit research). Any other production use, including by or for a for-profit entity, needs a commercial license.

On **2030-01-01** (or the fourth anniversary of a version's first public distribution, whichever comes first) each version converts to the MIT License.

Commercial licenses may be granted on request. Contact the repository owner through GitHub.

Third-party components keep their own licenses; see [docs/ui.md](docs/ui.md) and the dependency manifests.
