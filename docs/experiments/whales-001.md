# Whale trade reconstruction

Issue [#38](https://github.com/glitch-trading/glitch-core/issues/38). Research date: September 17, 2026. Read-only public records. No orders, account credentials or blocked Polymarket API access.

## Objective

Find rules with positive expected cumulative returns after costs and tolerable drawdowns. Losing trades and losing periods are allowed. Win rate alone is insufficient: a strategy winning 90% of trades can lose money if its losses exceed its gains. Conversely, cheap binary bets can have positive expectancy despite frequent losses.

Existing study declarations and rejected results are unchanged. Their all-period-positive tests are stricter screens, not definitions of profitable trading. Reusing inspected data does not create an untouched holdout.

## What can be reproduced from Git

The repository includes the collector, offline analyzer, accounting tests and observations below. The original Hyperliquid capture directories and result JSON files, and the Polymarket fill extract, are absent from this checkout. Treat the study numbers below as reported observations until the corresponding evidence can be replayed. A new leaderboard snapshot or a new archive extraction is a separate study and cannot validate the original capture.

| Study | Evidence needed to reproduce the reported observations |
| --- | --- |
| Original Hyperliquid cohort | Original `reports/whales-001/` directory, including its declaration, manifest and archived responses. Compare replay with `whales-001-results-v2.json`. |
| Hyperliquid active account | Original follow-up capture, including the cached leaderboard and the follow-up declaration. Preserve `whales-active-001-results.json` (parser rejection) alongside `whales-active-001-results-v2.json`. |
| Polymarket episodes | `whales-polymarket-001-evidence.json` with its exact query, pinned archive paths and source hashes. Verify the input hashes before reselecting fills, then compare wallet side, condition, outcome token, quantity and settlement per episode. |

Run `uv run pytest quant/whale_data_test.py quant/whale_analysis_test.py quant/whale_study_test.py` from the repository root to reproduce the offline collector and accounting tests. These fixtures verify the implementation independently of the original evidence files.

## Polymarket evidence

The evidence extract (`whales-polymarket-001-evidence.json`, absent from this checkout) records 18 actual historical fills, public wallet addresses, transaction identifiers, source hashes and a reproduction query. Source: Vincent Grégoire's [Polymarket users archive](https://huggingface.co/datasets/vgregoire/polymarket-users), pinned revision `91ddb961b090de18fd79e79edd8fa15f36ca11b9`, CC BY 4.0. The extract is a normalized subset with derived wallet-side labels, not the original dataset.

We inspected one February 2, 2026 partition: 3,397,325 fills. The partition and market metadata totaled 154,838,911 downloaded bytes. Raw archives were processed in memory, not retained; pinned URLs and hashes permit reacquisition. Wallet fragments came from [Telonex's published research and notebook](https://telonex.io/research/top-crypto-traders-polymarket-15m). Selection used reported profitable-week examples, so it has hindsight and survivor bias. Two selected fragments had no match that day. No ETH episode was verified.

| Wallet | Observed sequence | What it establishes |
| --- | --- | --- |
| `0x63ce…ba9a` | BTC hourly: sold 201 shares of one outcome for $0.53 each, then 201 complementary shares at $0.51, 150 seconds later | $209.04 proceeds against $201 complete-set terminal value. A positive $8.04 gross settlement contribution, not proven realized wallet profit: starting inventory, acquisition basis and hedges are missing. |
| `0x82a9…c9a1` | BTC 15m: maker bought 50 shares at $0.70, then 50 opposite shares at $0.31 eight seconds later | These excerpts cost $50.50 for $50 terminal payout. Two-sided activity can lose money; the rest of the inventory matters. |
| `0xf49a…f9ba` | BTC 15m: 12 maker buys from $0.03 down to $0.01, approximately 1,399.9528 shares | All sampled tokens lost. Gross contribution approximately −$17.999528. This is cheap-tail accumulation in this episode, not evidence of neutral spread capture. |
| `0x7163…a9e5` | SOL 15m: maker bought 100.39 shares at $0.01 | The sampled token lost; gross contribution −$1.0039. Another cheap-tail observation, not enough to recover an entry model. |

The source publisher reports profitable weekly totals for these wallets, explicitly before fees. We did not reproduce those weekly totals. The hourly BTC example is outside the publisher's 15m study universe even though it belongs to the same public wallet. Some archive fee flags say zero despite the publisher's dynamic-fee caveat; historical fees remain unknown.

The archive's prices and quantities are decoded floats converted to decimal strings. They are not exact original on-chain integer amounts. Block timestamps do not reveal order submission time or ordering within a block. Missing outcome labels remain unknown; token IDs and winner flags are retained without guessing Up/Down.

### Mechanisms worth testing

**Cheap-tail bids.** For a token costing `p` and paying $1 on success, expected profit per share is `q - p - costs`, where `q` is a calibrated settlement probability. A 1-cent token needs a success probability greater than 1% plus costs, not a majority of wins. Quotes should depend on the exact settlement reference, remaining time, volatility and inventory. The losing samples neither prove nor refute the hypothesis. They do not justify buying every 1-cent token or increasing risk after losses.

**Complementary inventory trading.** For matched quantities, buying both tokens below $1 or selling owned complete sets above $1 can leave a gross margin. Actual executable depth, fees, split/merge costs, inventory basis and failed-leg exposure determine net profit. The observed sales occurred 150 seconds apart; they are not proof of simultaneous arbitrage. Never copy just one leg and call it market neutral.

**Inventory-sensitive quoting.** Repeated maker fills may reflect resting bids, rebalancing or directional accumulation. They do not prove the trader captured a spread. Quote cancellations, queue priority and missed fills are absent. Passive execution can still depend heavily on latency when prices move.

Blind copy trading is a different strategy: the follower sees a fill later, pays a different price and may cross a spread the leader earned. Test delayed copies using independently recorded first-seen times and executable follower books. Reject apparent profits that require the leader's historical price or unavailable depth.

February contracts precede later payoff and fee changes. Current short-window TWAP contracts need a new model and fresh evaluation; consult the [official prediction-market changelog](https://docs.polymarket.com/changelog/predictions). Public historical research does not remove this environment's HTTP 451 restriction on live access. No evidence here identifies insiders or private information.

## Hyperliquid collection

The original declaration freezes one official frontend leaderboard snapshot, the top three eligible monthly-dollar-PnL accounts and one high-volume nonpositive-month comparison. Eligible account value is at least $1 million; available all-time PnL must be positive for winners. Selection is purposive, not representative.

The collector permits one leaderboard GET plus four public reads per account: portfolio history, native clearinghouse state, fills and funding. Maximum 17 attempts, one history page, no retry after HTTP 429, and shared weighted pacing. The inclusive 24-hour window is frozen before account reads. Source and response hashes are archived under `reports/whales-001/`.

The three selected winners report zero monthly volume. Preserve this observation rather than silently selecting different winners. Headline PnL may contain marked inventory gains or activity outside the visible native-perpetual window; its source cannot be inferred from the leaderboard alone.

### Original capture results

The full offline results file (`whales-001-results-v2.json`) is absent from this checkout. All 17 requests returned HTTP 200; no HTTP 429 occurred. All four accounts returned empty fill and funding arrays for the declared 24 hours and had zero native perpetual positions at their respective snapshots.

| Public account | Leaderboard monthly PnL | Leaderboard monthly volume | Portfolio monthly PnL change | Portfolio monthly volume |
| --- | ---: | ---: | ---: | ---: |
| `0x393d…2109` | $278.108m | $0 | $279.038m | $0 |
| `0x488d…fe08` | $61.563m | $0 | $60.526m | $0 |
| `0x4eb8…7819` | $48.698m | $0 | $48.757m | $0 |
| `0x87f9…e2cf` | −$1.140m | $24.531b | $10.282m | $0 |

The first three accounts have zero `perpMonth` PnL and volume. The comparison has only $0.024683 `perpMonth` PnL change, zero monthly volume and $60,701.088083 native perpetual equity. Its leaderboard and portfolio figures are not reconciled. They may differ in timing, scope or freshness; these requests do not establish the cause. Do not treat the selected comparison as a confirmed currently losing trader, or the leaders as demonstrated active perpetual strategies.

The top account's portfolio also contains a sampled monthly PnL drawdown of approximately $128.79 million despite positive monthly PnL. This is a dollar drawdown in the API's sampled PnL series, not a cashflow-adjusted investment return or an estimate of risk at our account size.

A separate post-hoc follow-up uses the same cached leaderboard and selects the highest monthly-PnL account with positive monthly volume, `0xe867fbdad3291530e41530301ecb77693850c78e`. Its history window is 30 days, fixed before four additional reads. This changes the sampling rule openly; it is mechanism discovery, not an untouched holdout. The original cohort and its results remain intact.

### Active-account follow-up

The full offline results file (`whales-active-001-results-v2.json`) is absent from this checkout. The first analysis attempt (`whales-active-001-results.json`, also absent) rejected an unrecognized `Spot Dust Conversion` row. A regression test now verifies that this known spot-only event is excluded and cannot enter native perpetual accounting. Earlier results remain preserved; the v2 reports use the revised parser and include record coverage times.

The follow-up completed four additional HTTP 200 requests without another leaderboard GET. Total actual requests across both studies: 21, with no rate-limit responses or retries.

The portfolio reports a monthly PnL change of $20,625,249.50 overall and $488,407.88 for `perpMonth`. Perpetual volume is $63,475,029.69. These are endpoint-reported figures, not independently reconstructed net wallet returns. Perpetual sampled PnL drawdown is $108,696.30; no cashflow-adjusted return is inferred.

The fill response hit its 2,000-record cap:

| Market | Returned fills | Observed activity |
| --- | ---: | --- |
| HYPE | 1,426 | 972 opening-short fills and 454 closing-short fills; 1,041 taker fills and 385 maker fills |
| `xyz:MU` | 219 | RWA-related activity: 173 opening-long, 37 closing-long and 9 closing-short fills |
| `@334` | 355 | 354 spot sales and one spot dust conversion; the token identity was not resolved |

The HYPE fills span August 19, 19:22 UTC through August 22, 03:04 UTC, and correspond to only **12 distinct order IDs**. Many fills are fragments of the same orders, not independent strategy decisions. This account does not demonstrate a latency-independent HFT edge merely because its fill count is high.

The returned HYPE fills report $12,056,857.68 traded notional, $83,818.63 closed PnL and $2,234.63 fees. Maker fills account for 32.535% of notional; the rest is taker activity. The closed-PnL figure excludes the still-open inventory and cannot establish the excerpt's total profitability. A follower would also face its own fees and execution prices.

No unambiguous complete episode qualifies for win-rate statistics. Same-millisecond fragments cannot safely be sequenced by trade ID alone; 1,263 of the 1,324 apparent inventory discontinuities occur within identical timestamps. These diagnostics are not proof of that many missing trades. Win rate and mean episode expectancy remain null rather than fabricated.

The first observed HYPE fill opens a short from flat at $70.141. The last observed fill sells another 8.1 HYPE at $80.75, taking reported short inventory from 63,299.99 to 63,308.09 HYPE. That is substantial directional exposure at the end of the excerpt. Calling it funding carry requires evidence of an offsetting holding, which was not collected. Scaling into a short can reflect hedging or a directional view; it is not a rule to copy blindly.

The final native account snapshot instead holds 500 XMR long, with $248,650 notional and $48,116.61 equity. Snapshot positions are not a reconstruction of the old HYPE fills. The funding response contains 281 records through the later capture window; it must not be combined with the shorter fill excerpt and described as complete 30-day performance.

Among supported native funding records, HYPE received $4,133.48, BTC received $23.69, XMR paid $1,519.66 and ZEC paid $37.14. No BTC/XMR/ZEC fills appear in the capped excerpt. These receipts support funding-aware research; they do not prove a hedged carry strategy. Other funding records reference `xyz:MU`, `xyz:LYTE` and `para:AAOI`, reinforcing the need to keep RWA coverage visible rather than assume the native snapshot covers every venue position.

The RWA and spot rows are preserved but excluded from native-USDC performance totals. This does not mean they are irrelevant: it means their full collateral, token identity and inventory scope are not reconstructed in this analyzer. The sample supplies no untouched forward period and no identifiable entry signal. It does support testing funding-aware inventory management separately from rapid quote racing.

The offline analyzer separates native USDC perpetuals from spot, other DEX assets and other fee tokens. It reports maker/taker notional, funding, reported fees, inventory additions/reductions and incomplete sequences. Only continuous, unambiguous flat-to-flat episodes enter descriptive win/loss statistics. Missing responses stay unavailable, not zero. Closed PnL plus funding minus reported fees is not total wallet profit; changes in unrealized PnL and hidden hedges remain outside that calculation.

```sh
uv run glitch research-whales --capture reports/whales-001 --output reports/whales-001-analysis.json
```

This command is offline. It validates archived provenance, refuses existing output and never loads wallet configuration. An API returning a full page indicates possible truncation; a shorter page still does not prove complete global retention. Builder-fee inclusion uncertainty is explicit. No report grants live eligibility.

For a new bounded public capture, choose a new directory. Run from the repository root:

```sh
uv run python -c 'from pathlib import Path; from quant.whale_data import fetch_leaderboard, collect_accounts; p = Path("reports/whales-new"); m = fetch_leaderboard(p); print(collect_accounts(p) if m["status"] == "leaderboard_ready" else m)'
```

This performs public network reads. Do not run multiple collectors to accelerate it; pacing is shared across processes. A partial capture is preserved and is not silently retried. Portfolio PnL windows and snapshots have their own times, which need not match the fixed fill window. Sampled PnL drawdown is not a cashflow-adjusted equity drawdown.

## Existing carry evidence under the intended objective

The original 200-day studies produced these separate hypothetical-account returns:

| Spot/perpetual hedge | Base return | Stressed return | Positive stressed blocks |
| --- | ---: | ---: | ---: |
| HYPE | 2.4394% | 2.1790% | 4/5 |
| BTC/UBTC | 0.5695% | 0.4209% | 2/5 |
| ETH/UETH | 0.7210% | 0.5652% | 2/5 |
| SOL/USOL | 0.0593% | −0.0905% | 0/5 |

Sources: [HYPE](carry-001.md), [BTC/ETH](unit-carry-001.md), [SOL](unit-sol-001.md). The original rejections remain recorded. HYPE is a historical positive-expectancy lead worth prospective testing, not proof of future returns. Its smallest stressed block was −0.0793%; that alone should not disqualify it under the owner's objective.

Carry seeks funding income with opposing spot/perpetual exposure. It is less dependent on racing other traders than short-window quote capture. It still has basis, collateral and liquidation risks. In the historical HYPE run, a roughly $45 perpetual loss was offset by spot gains; combined equity hides the need to keep the perpetual leg funded. Fixed starting quantity also allowed exposure to grow with price. Spot execution is not implemented, and Unit wrappers introduce separate custody/redemption risk.

## Validation standard for the next study

Freeze rules before collecting new data. Evaluate net cumulative PnL, turnover, cost sensitivity, drawdown size/duration, margin breaches and capital tied up. Use chronological forward data and uncertainty estimates that account for overlapping trades, serial dependence and selecting among many candidates. Do not treat individual fills as independent bets or bootstrap five blocks into false precision.

For binary tails, record all losses and the rare wins with their current payoff rules. For paired trades, account for every unfilled or delayed leg. For carry, keep collateral histories separate and test a predeclared funding-reversal exit. A positive historical total is a lead; it is not yet a quantified probability of future profit.

Predeclare a calendar horizon and a starting capital budget for each forward study. Include inactive intervals, losing periods and the costs of closing any residual inventory at the horizon. Report mean daily net PnL and the fraction of strictly profitable horizon-length windows, alongside maximum drawdown and the lower tail of horizon PnL. Use nonoverlapping calendar windows for the descriptive fraction. Estimate uncertainty by resampling contiguous calendar blocks, preserving the dependence among legs, markets and outcomes within each block. Declare the block length and the minimum number of blocks before seeing the results. Leave the probability estimate unavailable when the data cannot support that analysis.

## Verification

Final `just verify` on September 17, 2026:

```text
80 files already formatted
All checks passed!
Success: no issues found in 80 source files
1316 passed in 35.51s
Successfully built dist/glitch_quant-0.2.0.tar.gz
Successfully built dist/glitch_quant-0.2.0-py3-none-any.whl
```

The new `research-whales` CLI was also invoked against the completed active capture: `analysis_complete=true`, `live_eligible=false`, no analysis errors. This is successful parsing and accounting, not evidence of a profitable strategy. Tests cover invalid timestamps, missing receipts, precise Decimal subtraction, incomplete captures, unknown directions and spot-event exclusions. Independent review found and prompted fixes for censored-direction labeling and portfolio validation.

`pip-audit` found no known dependency vulnerabilities; the local unpublished `glitch-quant` package itself was skipped by that database check. No wallet configuration was read, no trades were submitted, and no commit or push was performed.
