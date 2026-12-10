# Invariant ledger

This inventory uses [the trading and research rules](../AGENTS.md) as the
starting specification and records additional conditions relied on by the
implementation. It covers the offline and paper paths. Operational controls
still require evidence from their own boundaries.

## Formal results

[Binary cash model](../tools/hardening/proofs/binary_cash.smt2) uses Z3 4.15.4.
It models the integer guards and branch updates in
[`BinaryExposure` and `PolymarketCollateral`](../crates/glitch-risk/src/binary.rs).
Each proof first checks that its preconditions are satisfiable and then
checks that the negation of its claim is unsatisfiable.

```sh
z3 tools/hardening/proofs/binary_cash.smt2
```

All seven preconditions returned `sat` and all seven counterexample queries
returned `unsat`. The model proves the following over the full `u128` amount
range, under the encoded validity and state conditions.

- Admission charges exactly cost plus fee and preserves the cash bounds.
- Rejected admission leaves cash unchanged.
- Confirmed unfilled finality can restore the full debit when no other operation intervenes.
- A valid redemption credits a positive amount bounded by its shares and the remaining integer headroom.
- Verified zero payout leaves available cash unchanged.
- Failed finality preserves cash and the active reservation.
- Successful finality disables a second credit on that reservation.

The proof translates checked arithmetic to unbounded integers constrained to
the Rust amount range. The model uses boolean projections of the leg state.
The result establishes the transition equations under those projections.
Rust map behavior, identifier provenance, venue evidence, cross-process
coordination, and the complete implementation-to-model correspondence
remain unproven.

[Decision guard model](../tools/hardening/proofs/decision_guards.smt2) uses the
same Z3 version. In the quote-time model, the future-timestamp counterexample
is unsatisfiable and the exact allowed maximum age is accepted. The
reduce-only model proves that one exact signed fill, opposite in sign and
no larger than the current position, strictly reduces absolute exposure and
cannot flip its sign. All three applicability queries returned `sat` and
the three negated conclusions returned `unsat`. These proofs model the
checked subtraction in [the public quote guard](../crates/glitch-polymarket/src/lib.rs)
and sign/size constraints in [the frozen risk guard](https://github.com/glitch-trading/glitch-core/blob/python-final/quant/risk.py).
They exclude stale snapshots at fill time, other fills and SDK conversion.

## Rules from AGENTS.md

| Rule | Evidence and proof status |
| --- | --- |
| Hyperliquid execution is native perpetuals only. Polymarket is limited to verified BTC, ETH and SOL up/down contracts with separate collateral. | Unproven end-to-end. The repo separates venue types and adapters. Actual venue eligibility and market rules are trust boundaries. |
| Commands are read-only or paper by default. Verification submits no orders. | Unproven. Offline fixtures and source/dependency checks exercise selected workflows. |
| Hyperliquid signer input is environment-scoped except for the owner-approved local wallet file, which requires mode 0600. No credentials or signed payloads in logs. | Unproven. Environment provenance, local file permissions, signer wiring, and logs need separate validation at the execution boundary. |
| Prices, sizes, and exposure use exact decimals. SDK conversion must round-trip exactly. Reject invalid ticks, lots and precision. | Unproven across the entire boundary. `glitch-num` and current Rust/Python parity tests exercise exact representations and rounding cases. |
| Reject unknown assets, stale data, malformed responses, uncertain order state, and missing limits. | Unproven as a combined rule. Most validators have examples, and the external venue evidence remains a caller responsibility. |
| Submission passes risk. A reduce-only exit strictly reduces an existing exposure and cannot flip it. | **Single-fill rule proved in the exact-arithmetic model.** End-to-end execution remains unproven. The paper engine emits an exact liquidation size. Concurrent positions and actual exchange execution are outside those checks. |
| Persist intent first. Unknown timeouts require reconciliation by client ID before any new send. | Unproven end-to-end. Journal recovery and commit-before-permit checks cover durable fixtures. They do not model venue delivery. |
| Use one process and dedicated wallet per account. Exchange state is authoritative. | Unproven. Local locks cover the journal within their process/file boundary. Wallet ownership and authoritative exchange evidence are operational assumptions. |
| Decisions only see available data. Fees, slippage and funding stay explicit. | Unproven for arbitrary strategies. Time-visibility checks and exact-accounting fixtures cover defined engine entry points. |
| Keep all trials and freeze the candidate list and thresholds. Inspected history cannot become unseen again. Require new prospective evidence. | Unproven. The registry records declarations and inspection events. Completeness and prior knowledge outside the registry are external. |
| Preserve frozen gate results and declare new objectives separately. Substantiate net expectancy with uncertainty and drawdown. | Unproven. This combines storage behavior, operator choices, and statistical evidence that finite mechanical tests alone cannot establish. |
| Whale results preserve selection and censoring caveats, zero-volume winners, unknown hedges, and unrealized exposure. Leader prints and maker fills are insufficient follower or spread evidence. | Unproven. Offline analysis has fixture coverage for inventory, fees and coverage. The historical data cannot identify missing actions or hedges. |
| Distinguish fills and bets, avoid imposing order on tied timestamps, show fill and funding coverage separately, and exclude known dust conversions. | Unproven. Tied-timestamp and dust examples cover selected paths. Reordering behavior across all combinations has not been modeled. |
| Pair research is read-only, stops at the first 429 or exhausted budget, and replays without network access. Preserve failed runs and the frozen strategy. | Unproven. Public pacing and offline replay have targeted tests. No proof covers every network failure and background path. |
| Published-rule replications name adaptations, retain unavailable trials, and cannot pass on a high aggregate return if chronological or cost gates fail. | Unproven. Historical malformed-cache and classification properties cover specific failures. |
| Carry is a separate mechanism study. Spot gains cannot subsidize perpetual collateral. Fee and oracle limitations remain visible, and live eligibility stays false. | Unproven end-to-end. Separate balances and those reporting limits are checked in selected fixture paths. |
| Unit spot tokens require official identity and the USDC token-0 pair. Equal quantity does not remove custody, redemption, or basis risk. | Unproven. Identity is validated against supplied evidence. The economic risks are external. |
| Daily IBS uses completed UTC days, preflights both legs, counts each daily pair once, and includes all entry and exit costs. Reused history stays reused. | Unproven. Existing daily replay fixtures cover accounting and review flags. |
| Tick completion is a protocol condition. Preserve failed captures, clock divergence and source/receipt gaps. Freeze capture source and never infer fills from touches. | Unproven. The paused-clock property and archive integrity checks establish selected behavior. Market continuity and maker fills require external evidence. |
| Both wall and monotonic clocks bound capture. Use the specified trade-side and fast-book fields. | Unproven. Capture clock and wire validation tests cover selected cases and synthetic input. |
| Code hash changes invalidate current-code replay. Preserve declarations and frozen artifacts without restamping. | Unproven across all artifacts. Historical hash properties and provenance checks cover named source files and manifests. |
| Current growth-mode fees cannot stand in for dated historical fee regimes. | Unproven. Inference depends on archival evidence of effective times. |
| Polymarket signer keys remain separate and environment-only. Money movement and approval must never happen implicitly. | Unproven. Current dry-run boundaries and source checks do not model a live signer, wallet, or bridge. |
| Blocked or unknown geography stops live access without endpoint or location workarounds. | Unproven. Eligibility is a caller and operator dependency in the offline work. |
| Outcome tokens bind to exact conditions and payoff definitions. A perpetual mark is not a binary probability or a guaranteed hedge. | Unproven. Market identity fixtures cover mismatched tokens and condition rules. Payoff evidence comes from external data. |
| Separate binary orders are not atomic. Require matched payoff rules, executable depth, fee coverage and settlement evidence. Reserve pending/unknown exposure. | **Arithmetic model proved** for admission and finality as above. External rule matching, quote evidence, and finality remain unproven. |
| Incremental entries are capped equal tranches requiring a fresh conservative edge. Synthetic scenarios establish accounting properties only. | Unproven as a combined rule. Paper accounting fixtures cover tranche and edge cases, not strategy performance. |
| Registry and evidence ledgers are append-only. Frozen legacy stays intact. | Unproven under arbitrary SQLite access and filesystem mutation. Mutation tests and frozen source hashes check the supported paths. |
| Research, bindings and viewer stay isolated from execution, signing, journal and outbound network. Public collectors stay isolated from signing and keys. | Unproven against arbitrary runtime imports and environment access. Boundary tests exercise the resolved package graph and selected source patterns. |
| Viewer is read-only and binds only to permitted local addresses. Only the owner may unseal holdout material. | Unproven end-to-end. Owner authority, transport and deployment cannot be established from local replay alone. |

## Additional implementation invariants

| Invariant | Evidence and proof status |
| --- | --- |
| A binary reservation survives rejected retries and invalid credits without state mutation. Finalized leg IDs cannot release again. | **Model proved** for arithmetic and the active/inactive projection. Rust map behavior remains unproven. |
| Freshness uses checked subtraction. Future timestamps cannot be turned into recent quotes by arithmetic wrap. Age boundary equality is accepted. | **Guard model proved** for future timestamps and equality at the age boundary. Other quote provenance remains outside the proof. |
| Terminal funding is assigned to the position held at the covered open. Intrabar funding after a terminal exit cannot charge the closed position. | Unproven. Historical red/green and golden accounting evidence exist. |
| A failed control and a malformed input each affect their own outcome without removing other trial evidence. | Unproven. Historical properties cover generated malformed input and control insolvency. |
| A pending durable intent cannot issue another permit on retry. A mismatched halt release leaves the active halt in place after reopen. | Unproven. Rust type and journal behavior tests exercise these cases. Fault injection is not exhaustive. |
| Purged train labels do not touch any closed held-out label or embargo interval. CPCV paths cover each chronological group once. | Unproven. Existing deterministic tests check interval intersection and path construction. |
| Parser schemas reject unknown fields and distinguish valid decimal text from malformed or ambiguous values. | Unproven across all serialization boundaries. The individual parsers and golden exports carry focused checks. |
| Exported artifact hashes are tied to the exact content bytes used by the evaluator. Failed writes leave no partial registered artifact. | Unproven under arbitrary crash points and concurrency. The content-addressed store has deterministic and crash-recovery checks. |
| With an unchanged input, evaluator and toolchain, canonical replay outputs are byte-identical. | Unproven for arbitrary input. The committed parity matrix and frozen artifacts provide finite witnesses. |
