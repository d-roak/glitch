# Documentation

## Rust core and research lab

- [Architecture](architecture.md) covers the Rust core, Python research layer, and venue boundaries.
- [Rust development](rust.md) covers the toolchain, dependency allowlist, and checks.
- [Data feeds backend](data-feeds.md) covers archive coverage, the job queue, and the local JSON API.
- [Local dashboard](local-dashboard.md) runs the dashboard with mock data on loopback.
- [Lab worked example](lab/worked-example.md) shows the offline study workflow.
- [Golden fixtures](golden-fixtures.md) documents the committed verification inputs.
- [Legacy source snapshot](python-archive.md) records the Python freeze and archive status.
- [Migration inventory](migration.md) records the retired product and retained assets.

## Research and historical operations

The research protocols and reports below preserve their original assumptions and
results. Commands using the legacy Python operator CLI are historical references.
Use the Rust operator CLI and Python research package for new work.

- [Solana memecoin paper pipeline](solana-memecoin.md): glitch core, public data limits, and study evidence.
- [International Polymarket](polymarket.md): contract rules, fee-aware paired outcomes, capped entries, synthetic tests and the HTTP 451 live-access blocker.
- [Deferred Polymarket inputs](polymarket-research-backlog.md): unstarted open-interest, liquidation, sentiment and on-chain ideas.
- [Polymarket synthetic results](experiments/polymarket-scenarios-001.md): 60 deterministic accounting checks, with no market-profit claim.
- [Public-wallet and copy-trading research](polymarket-copy-trading.md): screening hypotheses, delayed-copy protocol and reasons wallet profits may not be reproducible.
- [Internet research ledger](experiments/internet-research-001.md): published ideas, all attempted comparisons and source-quality remarks.

- [Research protocol](research.md): causal evaluation and promotion criteria.
- [Market data](data.md): source, dataset schema and coverage checks.
- [Strategy catalog and BTC preview](strategy-catalog.md)
- [Risk](risk.md): account exposure, accounting and rejection rules.
- [EMA(3) offline verification](ema3.md)
- [Execution](execution.md): testnet, paper and live controls.
- [Rust rewrite risks and rollback](rust-rewrite-risk.md)
- [Wallet checks](wallet.md): public balances and observed cost reporting.
- [Initial strategy screen](experiments/initial-screen.md): parameters and measured paper results.
- [RWA strategy screen](experiments/rwa-screen.md): stock, index and commodity results, with limits on interpretation.
- [HIP-3 fee evidence](hip3-fee-evidence.md): source coverage and acceptance criteria for a separate fee-correct reproduction.
- [Expanded strategy results](experiments/strategy-batch-001.md): 140 trials, candidate definitions and research remarks.
- [Complete trial ledger](experiments/strategy-batch-001-ledger.md): every market result, time block and rejection reason.
- [Prospective observations](observations.md): public book/oracle collection and its remaining evidence limits.
- [Public tick recordings](ticks.md): bounded WebSocket capture, source archives, data quality and fixed delayed-imbalance research.
- [First tick recording](experiments/ticks-001.md): 328,156 records, acquisition gaps, and all 8 delayed-imbalance cost-stress results.
- [Forward evaluation](forward.md): continuous-state offline replay, modeled costs and insufficient-evidence reporting.
- [Relative-value research](relative-value.md): fixed crypto/RWA pairs, bounded public collection and offline result reproduction.
- [First pair trial](experiments/pairs-001.md): all four outcomes, data gaps, model rejections and frozen provenance.
- [Published-rule replications](replication.md): source rules, explicit adaptations and offline replay.
- [First replication results](experiments/replication-001.md): 42 declared comparisons, no historical leads, and research remarks.
- [Funding carry research](carry.md): matched HYPE spot/perpetual paper positions, separate collateral and bounded data collection.
- [HYPE carry results](experiments/carry-001.md): positive 200-day returns, but one stressed block failed the declared rule.
- [BTC and ETH carry research](unit-carry.md): fixed Unit-wrapped spot/perpetual hedges, cached funding and two bounded spot requests.
- [BTC and ETH carry results](experiments/unit-carry-001.md): positive full-period returns, but both markets lost money in 3 of 5 stressed blocks.
- [SOL carry result](experiments/unit-sol-001.md): one further fixed comparison, rejected on full-period and all five stressed-block returns.
- [Daily relative reversal](ibs.md): fixed BTC/ETH/SOL IBS ranks, paired cash accounting and delayed execution.
- [First daily reversal result](experiments/ibs-001.md): 198 daily pairs, rejected under both costs and delayed execution.

## Legacy default-venue session equity

Run `uv run glitch daily-baseline --network testnet --account-address <public-address> --journal <daemon.sqlite3> --session-baseline` to establish first-seen equity for the current UTC day. The journal binds to the account and network and records the establishment and its session scope together. After a restart, run the same command without the flag to read against the stored baseline. At UTC rollover the command requires a current-day observation and a new explicit opt-in if the day has no baseline.

The report shows raw equity change since the first observation. Transfers can affect it. It carries `live_eligible: false` and cannot provide the transfer-attested daily P&L required for order risk checks.
