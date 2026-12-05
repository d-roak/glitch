# Glitch quant

## Objective

Research Hyperliquid crypto/RWA perpetual algorithms and Polymarket BTC/ETH/SOL crypto up/down contracts. The owner expanded the execution scope to Polymarket on 2026-09-17. Profitability is a hypothesis until reproducible out-of-sample results include all costs. The public trading product remains retired. Each venue has a separate execution and collateral boundary.

## Repository map

- `quant/data.py`: validated public market history and dataset provenance.
- `quant/backtest.py`, `quant/strategy.py`: causal evaluation and baseline algorithms.
- `quant/risk.py`: decimal order validation, account exposure and fill accounting.
- `quant/execution.py`: official SDK boundary, SQLite order journal and reconciliation.
- `quant/cli.py`: explicit operator commands. Imports never contact the exchange.
- `docs/`: architecture, research assumptions, data contracts and operating procedures.
- `quant/paper.py`: offline next-open fills with lot precision, fees and funding.
- `quant/experiment.py`: fixed candidates, chronological selection and sealed holdout reports.
- `quant/wallet.py`: public account balances and observed costs; no signing.
- `quant/candidates.py`, `quant/batch.py`: fixed exploratory comparisons across crypto and RWA markets.
- `quant/statistics.py`: net round-trip accounting, win rates and trade-risk metrics.
- `quant/observe.py`: public prospective market snapshots; no wallet access, fills or performance claims.
- `quant/forward.py`: offline continuous-state study replay; old declarations cannot become prospective performance evidence.
- `quant/account.py`: native account-state validation and exchange-clock evidence for the execution boundary.
- `quant/relative.py`, `quant/pair_experiment.py`: frozen five-minute pair research, two-leg paper costs and immutable offline replay.
- `quant/public_http.py`: shared weighted pacing and scoped request-attempt budgets for public reads.
- `quant/published.py`, `quant/replication.py`: source-backed fixed-rule adaptations and a complete cached-data trial ledger.
- `quant/carry.py`, `quant/carry_data.py`, `quant/carry_experiment.py`: HYPE spot/perpetual carry research only, with separate collateral accounting; no spot execution support.
- `quant/unit_carry.py`: fixed BTC/ETH or separately declared SOL carry studies with verified Unit token IDs and cached perpetual histories.
- `quant/ibs.py`: fixed daily BTC/ETH/SOL relative-reversal research with two cash sleeves and paired-trade accounting.
- `quant/ticks.py`, `quant/tick_schema.py`, `quant/tick_transport.py`: bounded public WebSocket recordings with archived source, redacted trade addresses and explicit gap events.
- `quant/tick_quality.py`, `quant/tick_probe.py`: offline integrity/coverage checks and a fixed delayed top-of-book imbalance diagnostic; no inferred fills or strategy passes.
- `quant/polymarket.py`: validated binary contracts, depth/fee accounting and fixed paper hypotheses.
- `quant/polymarket_research.py`: deterministic synthetic diagnostics; no observed opportunities or profit claims.
- `python/src/glitch/models/binary_fair_value.py`: the versioned offline normal-price scenario technique. The legacy scenario generator remains the CLI implementation.
- `quant/polymarket_execution.py`: separate paper-first single-leg SDK boundary and durable intent journal; live setup requires an independently verified market reader that is not included.
- `quant/whale_data.py`, `quant/whale_analysis.py`, `quant/whale_study.py`: bounded public-wallet archives and offline inventory reconstruction; no signing or copy-order execution.

## Workflow

1. Preserve existing user changes.
2. Open a GitHub issue in `ziku-io/glitch` before a fix or feature. Record the failure and verification.
3. Write rejection and accounting regression tests before financial behavior changes.
4. Review signing, orders, risk and credentials with the audit skill.
5. Run `just verify`. Commit, push, deploy and remote repository changes require explicit instructions.

### Direct-to-main exception

For `ziku-io/glitch`, direct commits and non-force pushes to `main` are permitted when the owner explicitly requests the respective action. Otherwise use a feature branch and pull request. This repository-specific exception overrides inherited branch-only guidance; verification, secret exclusion and the prohibition on force-pushing shared history still apply.

## Trading invariants

- Hyperliquid execution remains native perpetuals only. Polymarket is separately scoped to verified BTC/ETH/SOL up/down contracts; it is not a generic multi-venue router.
- Commands are read-only or paper by default. Tests and verification never submit orders.
- The SDK signer reads credentials from the environment. At the owner's request, the ignored local `state/wallet.json` can also hold a replacement key, but public research commands do not use it to sign. This file must have mode 0600; examples have empty keys. Never print credentials or signed payloads.
- Use `Decimal` for price, size and exposure. Convert at the SDK boundary only after exact round-trip checks.
- Reject unknown assets, stale data, malformed responses, invalid precision, uncertain order state and missing limits.
- Every submission passes risk. A reduce-only exit must reduce exposure and cannot flip it.
- Persist intent before submission. A timeout is unknown; reconcile client ID rather than resend.
- One process and dedicated API wallet per account. The exchange is account truth.
- Decisions use only data available at the decision timestamp. Fees, slippage and funding are explicit.
- History already inspected cannot become an untouched holdout again. Keep all trial results, including failures. Freeze candidate lists and screening thresholds before evaluation; require new prospective data before claiming consistency beyond the historical sample.
- The objective is positive long-run net expectancy with measured uncertainty and drawdown risk, not every trade or period winning. Preserve existing frozen gate results; a revised research objective requires a new declaration, never relabeling a rejected study.
- Whale leaderboards are selected historical outcomes, not strategy proofs. Preserve zero-volume winners, missing/censored history, unrealized exposure and unknown hedges. Maker fills alone do not establish spread capture; leader fills are not executable follower prices. Use public historical Polymarket archives without accessing blocked live APIs.
- Fill count is not bet count. Same-timestamp trade IDs do not establish execution order; inventory discontinuities inside such groups may be ordering artifacts. Report fill and funding coverage separately. Known spot dust conversions stay excluded from perpetual PnL.
- Pair research must stay read-only. Its bounded collection stops on the first HTTP 429 or request-budget exhaustion; `--replay` never queries Hyperliquid. Keep failed runs, and do not retune parameters against inspected reports.
- Published-rule replications must name every adaptation and retain unavailable trials. A high win rate or positive total cannot override a failed chronological or cost gate.
- Carry research is a separate mechanism study, not a pass of the 30-trade directional-strategy gate. Spot gains cannot rescue perpetual collateral. Fee-token inventory and oracle funding proxies must remain visible limitations, and live eligibility stays false.
- Unit spot tickers are not token identities. Require the official token ID and USDC token-0 pair; equal quantities do not remove wrapper custody, redemption or depeg risk.
- Daily IBS ranks completed UTC days only. Preflight both legs, count a daily pair once, include all daily close/reopen costs, and never treat reused history as an untouched holdout.
- Tick capture completion is a runtime/protocol condition, not proof of continuous usable coverage. Preserve failed recordings. Review receipt/source gaps offline; quote touches never prove maker fills. Freeze collector source during a recording.
- Bound capture duration by both wall and monotonic clocks. Host suspension can pause monotonic time; report clock divergence and never hide silent periods behind short reconnect intervals. Trade sides use `B`/`A`, and fast book messages/acknowledgements carry explicit speed fields.
- Changed code hashes invalidate earlier studies under current code. Preserve their declarations and results; use frozen original source for replay or a new directory for a new study. Never restamp old hashes.
- Current HIP-3 growth-mode discounts do not prove historical fee regimes. Require dated authoritative evidence before applying discounts across a cached window; missing activation times stay unknown.
- Polymarket keys are environment-only and separate from Hyperliquid credentials. Never bridge, approve allowances, deploy wallets or transfer funds implicitly. SDK convenience order methods can submit approvals and retry; do not use them.
- Honor geographic restrictions. HTTP 451 or blocked/unknown geographic eligibility stops live access; never change endpoint, proxy or location to work around it. This environment returned 451 during the first Polymarket discovery probe.
- Bind every outcome token to its exact condition and rules. Current 5m/15m/4h Chainlink TWAP contracts and hourly Binance-candle contracts are different payoff definitions. A perpetual price is not a binary probability or a guaranteed hedge.
- Complete-set and cross-contract candidates require executable depth, current nonlinear fees and matched payoff rules. Separate orders are not atomic. Pending/unknown legs consume risk budget. Never equate matched status with final settlement.
- Incremental entries use capped equal-size tranches after a fresh conservative probability edge. No martingale or adding merely because a position lost value. Synthetic scenarios prove accounting only, never profitability.

## Code and tests

Python 3.12+, `uv`, Ruff, strict mypy and pytest. Typed signatures; small dataclasses; stdlib before dependencies. Co-locate tests as `*_test.py`. Mock only network edges. JSON/config schemas reject unknown fields. No silent exception handlers or implicit financial defaults.

## Scope boundaries

No public webapp, customer auth, billing, waitlist, visual strategy graph or generic multi-venue router. Polymarket crypto up/down execution is the explicit exception added by the owner, not permission to restore the retired product.

Research results viewer: the owner allows a local, read-only viewer and static reports for the research framework (issues #128 and #157). It binds to loopback or an explicitly chosen tailnet address and has no authentication, accounts, order submission, wallet access, signing or outbound calls. It must never import the execution or wallet modules. It is not the retired webapp and is not permission to restore it. Do not restore archived code without a concrete need and a GitHub issue.
