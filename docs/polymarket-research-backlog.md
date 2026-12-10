# Deferred Polymarket research inputs

These are unstarted ideas for the BTC, ETH and SOL up/down research programme.
They have no trial results and carry `live_eligible: false`. Before work
starts on any idea, open a separate data issue and obtain approval for its
source, coverage and collection plan. See [the backlog issue](https://github.com/glitch-trading/glitch-core/issues/117).

| Idea | Data needed | Why it is deferred |
| --- | --- | --- |
| Open-interest changes | Timestamped public perpetual open-interest snapshots, with arrival times and gap coverage, aligned to verified contract windows. | Coverage at the five-minute decision horizon has yet to be verified. Treat any perpetual series as a proxy for the settlement market. |
| Liquidation cascades and taker-flow variance | Timestamped liquidation events and signed taker trades with measured receipt times. | Few independent cascades make it difficult to distinguish a stable early warning from an event-specific pattern. |
| News and social sentiment | Publication and first-availability timestamps for news, social posts, and search or pageview series. Preserve gaps and release cadence. | The needed minute-level text history is unavailable offline. Hourly aggregates arrive too slowly for the shortest contracts. |
| Stablecoin issuance and on-chain flows | Mint and burn event times, finalized chain records, and timestamped flow aggregates with documented label provenance. | The proposed effects are studied over hours to days. Applicability to five-minute decisions remains untested. |

Any approved paper study must freeze its feature definitions, variants and
evaluation windows before reading outcomes. Use event-clustered placebo tests
where applicable, keep every attempted variant in the trial ledger, and label
previously inspected history exploratory.
