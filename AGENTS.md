# Glitch quant

## Objective

Research Hyperliquid crypto and USDC-collateralized RWA perpetual algorithms. Profitability is a hypothesis until reproducible out-of-sample results include fees, slippage and funding. The public trading product has been retired. The execution library currently supports native perps only.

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

## Workflow

1. Preserve existing user changes.
2. Open a GitHub issue in `glitch-trading/glitch` before a fix or feature. Record the failure and verification.
3. Write rejection and accounting regression tests before financial behavior changes.
4. Review signing, orders, risk and credentials with the audit skill.
5. Run `just verify`. Commit, push, deploy and remote repository changes require explicit instructions.

## Trading invariants

- Hyperliquid is the only execution venue. Native perpetuals only.
- Commands are read-only or paper by default. Tests and verification never submit orders.
- The SDK signer reads credentials from the environment. At the owner's request, the ignored local `state/wallet.json` can also hold a replacement key, but public research commands do not use it to sign. This file must have mode 0600; examples have empty keys. Never print credentials or signed payloads.
- Use `Decimal` for price, size and exposure. Convert at the SDK boundary only after exact round-trip checks.
- Reject unknown assets, stale data, malformed responses, invalid precision, uncertain order state and missing limits.
- Every submission passes risk. A reduce-only exit must reduce exposure and cannot flip it.
- Persist intent before submission. A timeout is unknown; reconcile client ID rather than resend.
- One process and dedicated API wallet per account. The exchange is account truth.
- Decisions use only data available at the decision timestamp. Fees, slippage and funding are explicit.
- History already inspected cannot become an untouched holdout again. Keep all trial results, including failures. Freeze candidate lists and screening thresholds before evaluation; require new prospective data before claiming consistency beyond the historical sample.

## Code and tests

Python 3.12+, `uv`, Ruff, strict mypy and pytest. Typed signatures; small dataclasses; stdlib before dependencies. Co-locate tests as `*_test.py`. Mock only network edges. JSON/config schemas reject unknown fields. No silent exception handlers or implicit financial defaults.

## Scope boundaries

No webapp, customer auth, billing, waitlist, visual strategy graph, Polymarket execution or multi-venue router. Do not restore archived code without a concrete need and a GitHub issue.
