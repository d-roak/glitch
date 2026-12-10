# HIP-3 fee evidence for the RWA screens

[Issue #28](https://github.com/glitch-trading/glitch-core/issues/28) tracks fees for a separate reproduction of the fixed RWA screens. Start with the [expanded screen](experiments/strategy-batch-001.md) window, February 27, 2026 19:00 UTC through September 15, 2026 19:00 UTC. For the [published-rule replication](experiments/replication-001.md), check the exact bounds of each cached input separately, including the shorter pair histories.

## Evidence status

| Input | Evidence available | Coverage decision |
| --- | --- | --- |
| XYZ100 growth mode | The original research recorded `growthMode=enabled` in saved metadata; the activation field was missing. The API docs show the field in an example. | State reported at observation; historical interval unknown. |
| XYZ100 deployer fee | The original research recorded `deployerFeeScale=1.0` and a 2025 `lastFeeScaleChangeTime`. | Fee-scale observation only; this field cannot date growth-mode changes. |
| Protocol fees | Hyperliquid publishes tier rates and HIP-3 modifiers in its current docs. | Effective-dated rules covering the study are still needed. |
| Account assumptions | The screens used fixed per-fill research budgets. | A separate declaration must specify the hypothetical account and its fee modifiers. |

The cited local snapshots and caches are outside the tracked repository. The snapshot findings above come from the original research record in issue #28. The [perpetuals API reference](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/info-endpoint/perpetuals) documents field names. The [fee schedule](https://hyperliquid.gitbook.io/hyperliquid-docs/trading/fees) and [deployer action reference](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/hip-3-deployer-actions) describe current mechanics. Their examples have no evidentiary coverage of the cache.

## Historical reconstruction

1. **Establish opening state.** Bind each series to mainnet, the exact DEX and asset, and its collateral token. Obtain authoritative growth-mode state and deployer fee scale effective at the start of the window. An earlier state record needs continuous change coverage between that record and the start.
2. **Verify transitions and continuity.** Hyperliquid documents `explorer_blocks` and `replica_cmds` as historical node data and documents the structure of transaction and state streams. These are candidate sources. Verify actual archive coverage and decode actions using the format effective at the time. Confirm each applied change using its execution result or resulting state, including validator-driven changes when applicable. Retain block time, height, within-block ordering where known, transaction reference, old and new values, source locator, and an artifact digest. Coverage must account for missing blocks, unavailable outcomes and ambiguous ordering at a fill boundary. Record such intervals as unknown. The archive is requester-pays and was not retrieved for this review. [Historical data](https://hyperliquid.gitbook.io/hyperliquid-docs/historical-data), [L1 data schemas](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/nodes/l1-data-schemas).
3. **Version the protocol rules.** Source the effective dates and formulas for each applicable tier schedule, growth-mode multiplier, deployer fee calculation and collateral adjustment. Keep document revisions and effective dates separately. A publication date alone does not establish when a rule took effect. Require coverage through the last modeled exit, including both legs of a pair.
4. **Freeze the account model before computing returns.** Declare maker or taker treatment (retain taker fills for the existing screens), tier and any modeled volume history, staking and referral discounts, builder fees, and any collateral discount. Give an explicit value or applicability rule for each. A hypothetical tier or discount is a scenario assumption; account-specific rates would require separate evidence.
5. **Apply the evidence gate per market.** Join each fill to the effective rules and state at its modeled execution time. Require coverage of the entire declared window, including its opening state. Preserve each unavailable market with its missing interval and reason. A separately declared reproduction may proceed for covered markets with the same candidates, parameters, timestamps and non-fee assumptions. Keep the old ledgers and identify any reuse of inspected history. The conservative no-pass results apply to the original budgets; expectancy at reconstructed fees remains untested.

## Prospective alternative

Use a fresh declaration before the first sample. Freeze the exact assets, start, duration, cadence, expected fields, source and gap policy, fee-rule revision and account assumptions. The existing [public collector](observations.md) can retain per-market growth mode and deployer fee metadata when supplied, with request and receipt times. Archive the applicable protocol rules alongside those samples and preserve missing fields and failed observations. Local request and receipt times bound the observation, while the actual change time may remain unknown. Hourly snapshots alone cannot establish the exact state between polls; obtain timestamped applied changes for those intervals or mark them unknown.

No prospective fee series was started for this review. Historical change records, protocol fee revisions and a separately declared reproduction remain outstanding.
