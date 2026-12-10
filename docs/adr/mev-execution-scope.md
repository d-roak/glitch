# Per-chain EVM MEV scope

**Status** Proposed for owner approval in the #755 pull request. The owner
requested this scope on 2026-12-10 in
[#754](https://github.com/glitch-trading/glitch-core/issues/754) and
[#755](https://github.com/glitch-trading/glitch-core/issues/755). This ADR records the
architecture decision for review and grants no phase or live approval.

## Scope

Research backruns, arbitrage and liquidations using atomic transactions and
the ordering mechanism of one EVM chain at a time. Each chain has its own
execution boundary and collateral. Code may be reused across chains. Keep
Hyperliquid native perpetuals and verified Polymarket BTC/ETH/SOL up/down
contracts within their existing boundaries. Exclude non-EVM chains from this
scope, along with a generic venue router, cross-chain atomic arbitrage and
netting, hedging a bundle against a perpetual position, and any shared key store.

## Crate and credential boundaries

| Crate | Responsibilities | Signing | Network |
| --- | --- | --- | --- |
| `glitch-chain` | Validated chain execution profiles, gas schedules and fee math | None | None |
| `glitch-mev` | Opportunity detection, simulation, bid models, placement analysis and the opportunity ledger | None | Read-only through `glitch-feeds` |
| `glitch-exec-evm` | Signer, sender lanes, nonce manager, submission clients and journal binding | Isolated executor only | Chain-scoped submission and reconciliation |

Keep research, bindings and the viewer independent of execution. Route public
reads through the existing feed boundary and pass captured evidence into
offline research. The opportunity ledger is distinct from the private execution
journal.

Inject environment-only key sets (namespace `GLITCH_EVM_KEY_`) into the matching executor, separately for
each chain, network and lane kind (taker, maker/update, maintenance). Isolate
the runtime environments so Hyperliquid and Polymarket code have no access to
EVM keys and EVM code has no access to theirs. Keep testnet and mainnet
identities separate. No implicit funding, bridging or approvals.

## Phases and evidence

Apply the [phased execution ADR](phased-execution.md) per chain and strategy.
Paper and shadow are the maximum scope of this decision. Its ordinary approval
and evidence gates still apply to entry into each phase.

- Phase B detects and simulates each candidate, constructs and prices the
  exact unsigned transaction, and records it without signing or sending.
  Preserve missed opportunities and skipped candidates.
- Phase C uses the chain's suitable public testnet. If none exists, require a
  separate owner-approved fork plan under the missing-testnet clause with
  audited equivalent evidence and an explicit account of residual gaps. Local
  tests and routine verification never sign or submit. Phase C is a separate
  controlled exercise.

## Accounting and recovery

- Reject unknown chains, invalid profiles and blocks outside a profile's
  validity window. Never substitute Ethereum defaults.
- Every simulated, submitted and landed record carries the profile hash used
  for its pricing. Keep simulated profit, bid, billed gas and realized profit
  separate. Never sum simulated and realized profit.
- Use checked integer wei math throughout bids, gas and profit. Reject overflow
  or a value outside the supported width.
- An unknown send locks its lane until reconciliation. Never resend blindly.
- A fork switch closes the chain's submission gate atomically. Reopen only
  after recovery pinned to the new canonical state reconciles affected lanes
  and reconciles or invalidates decisions from the old fork.

## Dependency and tooling decisions

Keep the existing execution-only Alloy rule. Use minimal local types outside
execution, starting with checked `u128` where the supported range fits. Neither
`glitch-mev` nor `glitch-feeds` may depend on Alloy primitives or its RLP or
ABI crates. Full-width inputs that exceed the chosen representation fail
explicitly. A full-width dependency would require a separate allowlist decision.

Use Foundry for isolated searcher contract compilation and fork testing in
[#763](https://github.com/glitch-trading/glitch-core/issues/763), with versions and fork
inputs pinned in that issue. This tooling decision adds no workspace dependency,
CI install, contract, deployment or hosted service. Contract audit and any
Phase C deployment authorization remain separate gates.
