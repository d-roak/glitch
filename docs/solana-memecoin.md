# Solana memecoin paper research

## Scope

The owner extended research to newly launched Solana memecoins on
2026-12-07. Glitch uses read-only public data and runs paper studies offline.
All live eligibility flags stay `false`. This venue has no wallet access,
keys, signing, swap or transaction building, RPC write methods, or live
execution. Any move to live execution requires a separate owner decision and
audit. The pipeline uses only the Glitch crates below, with Rust for the core
and Python for strategy testing under ADR #161. External bots, trading
frameworks, signal providers, copied strategy code, and new third-party
trading SDKs are outside scope.

## Pipeline

| Stage | Responsibility |
| --- | --- |
| Scanner | `glitch-collect` collects bounded public launch and pool observations. `glitch-data` validates source timestamps and identifies assets by mint and pools by address. |
| Signal | Python strategy tests through `glitch-py` evaluate declared features and rules against observations available by the decision time. |
| Safety gate | `glitch-risk` applies declared eligibility and exposure rules to validated data. Missing, stale, or unverifiable safety inputs produce explicit rejections. |
| Sizing | `glitch-num` provides exact arithmetic. `glitch-risk` checks proposed size against paper equity, exposure limits, available pool depth, and the declared slippage cap. |
| Paper executor | `glitch-engine` simulates entry and exit offline using archived pool data, a declared delay, and explicit cost and fill assumptions. |
| Decision log | `glitch-store` retains immutable inputs and append-only evidence. `glitch-lab` pins the study declaration, runs the evaluation, and reports decisions, rejections, and simulated outcomes. |

## Public data and limits

- [Public Solana mainnet RPC](https://solana.com/developers/docs/references/clusters#mainnet-rate-limits)
  can supply read-only ledger, mint, and pool evidence where the node retains
  it. The published limits include 100 requests per 10 seconds per IP and
  40 per 10 seconds per IP for a single RPC method. Limits can change.
  Check the required slot range and method coverage before relying on it.
- Public DEX and indexer reads can supplement discovery and pool evidence.
  For example, [DEX Screener's API](https://docs.dexscreener.com/api/reference)
  lists 300 requests per minute for pair lookup and search. Treat current
  snapshots as discovery evidence. Historical coverage and completeness of
  the launch census require separate verification.
- Use only free, public, read-only data unless the owner approves paid data.
  Record each source's effective limits and a request-attempt budget before
  collection. Honor those limits and stop the run on the first HTTP 429 or
  budget exhaustion. Record the stop reason and any resulting coverage gaps.

## Evidence rules

- Archive sources, query bounds, slots or event times, receipt times, and
  coverage gaps. Replay offline from pinned inputs and retain the evidence
  behind each decision.
- Keep dead, rugged, vanished, and illiquid tokens in the launch census.
  Record missing or censored histories and reject unknown or stale inputs.
  When a gate uses liquidity locks, require pool-specific evidence of lock
  coverage and expiry that was available by decision time.
- Freeze the universe definition, candidate rules, sizing, thresholds, and
  cost assumptions before evaluation. Use chronological splits, keep the
  holdout sealed, and retain every trial. Compare to declared baselines on
  the same universe with the same cost and fill assumptions.
- Model both legs against contemporaneous pool depth after the declared
  delay. A quote alone never establishes a fill. Include price impact,
  slippage, pool fees, network fees, and any modeled priority fees or tips.
  Disclose missing cost data and assumptions about inclusion, competition,
  and failed attempts. Reject fills when the available evidence cannot
  support them under the declared model.

## Study report

Report the analysed, filtered, passed, and paper-executed setup counts.
Define the stage denominators and reconcile the counts. Count simulated
trades separately and map them back to setups. Record rejection and non-fill
reasons with counts and keep unresolved outcomes visible.

Report net wins, losses, breakevens, and the win-rate denominator for closed
trades. Show timestamped equity, drawdown, and open or unpriceable exposure.
Include coverage gaps, costs, fill assumptions, baseline and holdout results,
and uncertainty. Label fills as simulated and keep live eligibility
`false`. Require prospective evidence before making a profitability inference
beyond the historical sample.
