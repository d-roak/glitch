# Public-wallet research

Requested on 2026-09-17; tracked in [issue #36](https://github.com/glitch-trading/glitch-core/issues/36). This is a research protocol, not a wallet recommendation or an implemented copy executor. No current wallets were ranked because direct international market access returned HTTP 451.

## Skill is not insider evidence

Useful public patterns include repeated positive after-cost returns within one contract family, favorable delayed markouts, concentrated directional entries and unusual pre-event timing. A new account making one large winning bet is a screening flag at most. It can also be luck, a hedge, a transfer between accounts or incomplete history.

[Nechepurenko's methodological comparison](https://arxiv.org/abs/2605.02287) separates persistent directional skill, suspicious account-lifecycle heuristics and market-level information timing. A skill test does not establish possession of non-public information. The paper also warns that pooling unrelated market categories makes the mechanism ambiguous. We will use labels such as `unusual_timing` or `candidate_directional_skill`, never an unsupported insider accusation.

Short BTC/ETH/SOL contracts are especially sensitive to oracle rules and execution timing. A wallet winning near expiration could be responding to public price information faster than a follower. That pattern is not evidence of private news. There is no reason to expect an event-market specialist's advantage to transfer to crypto up/down contracts.

## What people are trying

[Oliphant's April 2026 working paper](https://papers.ssrn.com/sol3/papers.cfm?abstract_id=6670318) reports a 1.62-percentage-point advantage for copied trades over the same follower's other trades in the same market. Only its indexed author abstract was accessible during research. This relative result does not establish positive net copying returns or transfer to short crypto contracts. Full-method replication remains unavailable.

The [June revision by Gómez-Cram and coauthors](https://papers.ssrn.com/sol3/papers.cfm?abstract_id=6617059) studies persistent directional skill rather than equating every profitable wallet with an insider. [Mitts and Ofir's August screening study](https://papers.ssrn.com/sol3/papers.cfm?abstract_id=7259741) includes realized profitability among anomaly criteria. Selecting those ex-post winners as historical copy targets would leak outcome information. Neither source validates our proposed crypto copying parameters.

The [April 2026 Polymarket/Stand interview](https://news.polymarket.com/p/copycat) discusses category-specific following, copying only a trader's area of expertise, and the difficulty of following crypto bots. It identifies split activity across wallets and merge transactions as reasons a visible trade feed can misrepresent inventory. This is an operator interview with commercial interests, not a controlled performance study. Its wallet examples are not our recommendations.

A related [OpenMarket study](https://arxiv.org/abs/2607.26245) tested BTC 15-minute prediction using Binance/Polymarket microstructure and reported a null out-of-sample forecasting result with negative simulated trading returns. Its pre-August data predates current TWAP rules. It supports testing delayed executable prices, not assuming an observed price lead survives as profit.

Blind leaderboard copying and contrarian copying of losers are both rejected as defaults. Ranking by lifetime PnL selects survivors and rewards account size. Maker fills, complete-set merges and cross-venue hedges are not standalone directional recommendations. A high win rate can still lose: at an ask of 0.95 and exponent 1, the unrounded per-share costs are 0.953325 at the historical 0.07 synthetic input, 0.952375 at 0.05, and 0.950475 at 0.01. A 95% success rate has negative expected value in all three accounting examples before other costs. The [official fee schedule](https://docs.polymarket.com/trading/fees), retrieved 2026-12-03, lists 0.05 for BTC 5m/15m and 0.01 for other crypto. Confirm the condition’s dated fee parameters before using either rate in observed research. Historical condition fees and rebate eligibility are unverified.

## Candidate to test first

The candidate is delayed, category-specific following of persistent directional wallets. It is our proposed adaptation, not a reproduced profitable result. Begin with 1-hour and 4-hour BTC/ETH/SOL contracts; shorter intervals remain separate diagnostic groups because the public signal may decay before copying is possible.

Freeze the following before collecting outcomes:

1. Build the eligible wallet universe from public activity observed before a cutoff, retaining disappeared and losing wallets. Freeze a 30-day selection window and a subsequent 14-day evaluation window. Do not select today's winners and backfill their old trades as if they were known earlier.
2. Require at least 100 fully accounted resolved contract episodes on at least 10 distinct days in the relevant family. Outcomes must have resolved and become publicly available before selection. An episode groups all fills for the same wallet and condition; splitting an order is not multiple independent successes. This is a coverage screen, not proof of skill.
3. Rank on net directional returns after reconstructing buys, sells, merges, splits, transfers, redemptions and fees. Include open liabilities and mark them conservatively. Missing cost or inventory history makes a wallet unavailable, never profitable by default. Keep market-making and externally hedged-looking activity in separate, explicitly uncertain groups.
4. Select at most 5 candidates using only that window. Use day-clustered uncertainty estimates and a held-out next window; retain every tested wallet and account for the selection search. Require positive delayed-copy net returns in each of the two consecutive 7-day evaluation blocks, not only positive aggregate PnL.
5. Timestamp the first local receipt of a confirmed public trade. Evaluate the first complete book at least 30 seconds afterward, and stress at 60 and 120 seconds. Exchange trade timestamps alone cannot prove when a follower learned of the trade. Do not replay entry at the leader's price.
6. Copy at most one 5-share BUY per condition, only if full depth is available and the copied entry is no more than 0.01 above the leader's price. This price cap is a filter, not proof of positive value. Require at least 5 minutes to expiry, reject unknown rules or settlement state, and charge current fees plus modeled costs. No copied short sales, averaging down or martingale.
7. Use a separate 100-pUSD hypothetical account with a maximum aggregate 10-pUSD acquisition-cost reserve and a 3-pUSD cost cap per entry. Skip the trade if the exchange minimum would violate either cap. Correlated BTC/ETH/SOL positions share the same budget; budget is reserved until settlement. These are test settings, not authority to fund an account.
8. Hold the copied clip through the contract's verified settlement for the first experiment. Do not invent an exit from an isolated leader SELL: that could reduce a hedge or reflect an incomplete wallet view. Exits and inventory mirroring are different strategies that need separate declarations.

Report attempted signals, unavailable and skipped trades, realized returns, worst drawdown, fee costs, return by asset/timeframe and results at every delay. Compare against a same-time market-price baseline and a matched random-wallet baseline. Publish losses and insufficient samples. Fewer than 100 copied resolved episodes or an unobserved fee regime means no promotion.

Two evaluation weeks can reject a weak candidate; they cannot establish consistent returns. No synthetic wallet leaderboard or fabricated copy return will substitute for this missing evidence.

## Required data

The current [official Data API v2 specification](https://data-api.polymarket.com/v2/docs) uses cursor pagination and distinguishes missing values from zero. Capture public activity, positions, fees and resolution records with receipt times and service freshness. Archive each cohort and cursor; deduplicate records by stable trade identity. The API does not prove that several pseudonymous wallets belong to different people, so an apparent wallet consensus cannot be treated as independent votes.

Book snapshots at the follower's decision times and authoritative contract opening/settlement prices are also required. Historical wallet trades alone are insufficient for a realistic copy backtest. No live or historical copy returns have been measured here, and there is no copy-trading process running.

## Offline cost grid

The Rust `CostGrid` declares one market, one caller-supplied regime identifier, a set of
remaining-expiry points in milliseconds, one role, a half-spread and a buffer. Each expiry
has one ledger row per interior market tick. The report retains the market and declared
charges, and every row carries its coordinates even if its calculation returns an error.
The caller supplies the identifier from dated regime evidence. The grid alone does
not verify that evidence. The same charges apply across this declaration's expiry
axis. Use separate declarations for different charges or regimes.

On the [official fee schedule](https://docs.polymarket.com/trading/fees), fees at exponent
one are shares × fee rate × price × (1 − price). The grid uses the declared market
exponent through `fee_for`, with the existing conservative rounding up to 0.00001
collateral units for a single share. At 0.95 this yields break-even probabilities of
0.95333, 0.95238 and 0.95048 before buffer for the three rates above. With a one-unit
winning payout and a zero losing payout, expected collateral per share is probability
minus all-in cost. A positive edge is impossible when all-in cost reaches one.

The grid's price is an execution price. For a taker grid, fee plus declared half-spread
is the minimum calibration edge relative to the midpoint before buffer and depth.
The half-spread is not added again to break-even. Maker rows are labelled `assumption`
and add the explicitly declared fee per share and conditional markout loss to
break-even, with no rebate. These inputs are accounting scenarios.

For a real book input, `net_buy_edge` takes the conservative probability for the chosen
side and subtracts the depth-weighted, fee-inclusive cost from `estimate_buy` per
share, plus the explicit buffer. The five-share paper entry uses the same edge
calculation with zero buffer and retains its separate tranche policy. All financial
values are decimal. The grid and fixtures are offline accounting evidence only.

### Archive-backed cost ledgers

Use `glitch_data::pm_archive::cost_ledger::CostStudy` for serialized research
evidence. Load the local archive with the study's pinned manifest SHA-256,
then call `CostStudy::from_json` with the exact declaration bytes and their
independently recorded SHA-256. A version 1 declaration has this shape
(the hash, condition ID, and regime below are placeholders):

```json
{
  "schema_version": 1,
  "archive_manifest_sha256": "<pinned archive manifest SHA-256>",
  "condition_id": "<archived condition ID>",
  "regime": "<documented regime ID for that condition>",
  "expiries_ms": [1000, 300000],
  "half_spread": "0.01",
  "buffer": "0",
  "role": {"kind": "taker"}
}
```

The archive validator checks the regime's dates and its fee, oracle and tie
rules against the condition. Each ledger selects exactly one condition and
its matching regime, including when the archive covers multiple regimes.
For a maker scenario, specify
`{"kind":"maker_assumption","fee_per_share":"0","adverse_selection":"0.02"}`.
This archive-backed format supports documented zero maker fees. The markout
charge remains a declared assumption, and the ledger uses no rebate.

Serialize the result of `evaluate()` with Serde and retain it alongside the
pinned declaration and archive manifest. Each row gives the expiry, tick,
and either calculated metrics or a failure reason. `verify_report()`
checks the strict report schema and replays every row against the pinned
inputs, rejecting missing, extra, reordered, or altered rows. Financial
values are decimal strings throughout the wire format. The ledger records
deterministic accounting and always has `live_eligible: false`.

For a price-band view, run the offline Lab command with the same pinned inputs:

```sh
glitch-lab polymarket-costs payload.json manifest.json "$manifest_sha256" declaration.json "$declaration_sha256" > summary.json
```

The version 1 summary emits ten lower-inclusive, upper-exclusive price deciles
per declared expiry, in ascending expiry and price order. Each band counts all
grid ticks, failed calculations, and calculated ticks where a strictly positive
edge is impossible even at probability one. Break-even and minimum calibration
edge ranges use exact decimal extrema over calculated ticks. An empty band or
one with only failed calculations has null ranges. Retain the full ledger for
individual tick results and failure reasons. `CostStudy::verify_summary()`
replays the summary against the pinned archive and declaration.

### Register a full cost ledger

To register a cost grid in the shared append-only Lab registry, use the same
five pinned inputs and supply a local SQLite path and an existing artifact
directory:

```sh
glitch-lab polymarket-costs publish payload.json manifest.json "$manifest_sha256" declaration.json "$declaration_sha256" registry.sqlite3 artifacts
```

The command stores the original declaration bytes and full tick ledger by
SHA-256, then appends their references to the registry's `artifacts` table.
The version 1 `polymarket_cost_ledger` record contains the engine, regime, and
archive manifest hash. The same engine and exact declaration identify a
publication, so retries return the same record. A conflicting record for
that identity fails. If the registry write fails after the artifact writes,
a retry can reuse the already stored blobs.

Keep the original pinned archive manifest and payload for replay. Read both
published blobs through `ArtifactStore::get` to verify their hashes, then
replay with `CostStudy::verify_report`. The publication includes all ticks
and their outcomes. The summary command still provides the decile view.
