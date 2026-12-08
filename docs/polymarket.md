# International Polymarket

Scope: BTC, ETH and SOL up/down contracts. This is a separate venue from Hyperliquid. Its pUSD collateral and credentials are not the Hyperliquid perpetuals balance.

Live integration is blocked. On 2026-09-17, direct requests to market discovery and the official eligibility endpoint returned HTTP 451 in this environment. No proxy, alternate market endpoint or location workaround was attempted. No Polymarket order, approval, bridge transfer or wallet deployment was submitted.

Issues opened before implementation: [execution #34](https://github.com/ziku-io/glitch/issues/34) and [research #35](https://github.com/ziku-io/glitch/issues/35).

The later [public-wallet and copy-trading request](polymarket-copy-trading.md) is tracked separately in #36. It does not identify or accuse any wallet of insider trading.

## Contract identity first

Each input needs the condition ID, both token IDs, opening strike, start/end timestamps, exact oracle, tie rule, tick size, minimum size and current fee parameters. A ticker or slug is insufficient. Missing authoritative opening data makes a contract unavailable for the directional strategy.

The [predictions changelog](https://docs.polymarket.com/changelog/predictions), retrieved 2026-12-03, records opening and settlement TWAP adoption on August 7, 2026 (30 seconds for 5m, 60 seconds for 15m and 4h), and the move of 5m to 60 seconds on August 14 at 00:00 UTC. Crypto taker delay fell from 250 ms to 50 ms on August 17 at 11:00 UTC and rose to 150 ms on September 4 at 14:00 UTC. From December 1 at 19:00 UTC new crypto markets began using Protocol V2, while existing CTF contracts persisted. CLOB generation and settlement contract generation are distinct.

Hourly contracts must be checked separately. The [SOL hourly example](https://polymarket.com/event/solana-up-or-down-september-11-2026-12am-et) specifies a Binance SOL/USDT candle. It cannot be substituted for a Chainlink settlement event. The library supports explicit hourly candle metadata, without claiming all hourly contracts use identical rules.

The [official TWAP stream](https://docs.polymarket.com/market-data/chainlink-twap) publishes source timestamps and exact E18 values. It has no historical replay after disconnect. Local Hyperliquid tick averaging is not an authoritative replacement: the complete sampling and missing-data rules are not published. Never reconstruct the opening strike from a convenient nearby futures tick.

## Declared strategies

These are our fixed adaptations, declared in #35 before scenario results. No parameter search or fitted profitability claim is attached to them.

### Complementary outcomes

Buy equal shares of Up and Down for the same condition only when total executable ask-depth cost, taker fees and a 0.01-pUSD-per-pair buffer fit below the payout floor. The research clip is 5 shares per side, subject to the market minimum.

The [fee schedule](https://docs.polymarket.com/trading/fees), retrieved 2026-12-03, lists 0.05 for BTC 5m/15m and 0.01 for other crypto, with zero maker fees. The [November 20 changelog](https://docs.polymarket.com/changelog/predictions) dates the revised coefficients and tiered rebates to 23:59 UTC. The rates in the table are category guidance. Confirm each condition’s fee coefficient and exponent from dated market metadata, including ETH/SOL 5m/15m. Historical per-condition fees, actual rebate eligibility and the originally reported volume threshold remain unverified here.

The estimator uses `shares × fee_rate × (price × (1 − price)) ** fee_exponent` and reserves fees rounded up to 0.00001 per depth level. The rate and exponent come from the contract. Paper accounting credits zero rebates. The offline resolver covers the documented post-reform schedule through the December 3 source snapshot and requires matching condition-specific evidence with fee parameters, protocol generation and validity times. Earlier records and observations without the required evidence are rejected. The older point and 30-second payoff rules are outside the current market model.

The paired payout is supported by [complete-set merging](https://docs.polymarket.com/trading/positions/manage). Acquisition is not atomic. Two FOK orders can leave one filled leg; [batch submission](https://docs.polymarket.com/trading/place-orders) does not remove this risk. Plans are diagnostic only, never an instruction to execute both legs automatically. Network costs, settlement delays and stranded-leg liquidation can consume the buffer.

### Ordered thresholds

For verified strikes K_low < K_high, Up(K_low) plus Down(K_high) has a payout floor of one only when the terminal event, oracle, averaging window and tie conventions agree. The implementation rejects incompatible metadata. Different timeframes are not automatically complements, and opening strikes cannot be guessed.

### Futures-relative incremental entry

An uncalibrated normal-price scenario converts distance to the opening strike into a probability interval. Volatility is in underlying-price units per square-root second, not annualized percentage returns. Futures/oracle basis uncertainty, TWAP uncertainty and a probability haircut are explicit inputs. The observed basis must fit inside the declared allowance. The point-price scenario excludes the final TWAP window and remains available as a comparison benchmark.

`quant.polymarket_fair_value.twap_scenario_up` freezes an arithmetic, continuous,
zero-drift Brownian benchmark in price units. It returns paper-only
`uncalibrated_twap_scenario` bounds with the same basis allowance, TWAP allowance
and probability haircut as the point-price scenario. Before the closing window,
the futures point is a settlement-price proxy. Inside an observed opening or
closing window, conditioning uses the oracle point at the exact decision timestamp.
The caller must independently verify each opening strike and partial average.
Evidence binds the condition, rule hash, oracle, exact covered interval and
receipt time. The verifier and historical source are outside this model.

For standard Brownian motion, [independent increments give covariance
`min(s,t)`](https://ocw.mit.edu/courses/15-070j-advanced-stochastic-processes-fall-2013/6774cb366bae388320c0c8a251ee8daf_MIT15_070JF13_Lec6.pdf).
The variance of a weighted sum of future increments is the integral of the
squared increment weight. Divide variance by sigma squared to express it in
effective seconds:

- Before the closing average, increments have weight 1 until the window starts,
  then weight that falls linearly from 1 to 0 across its width `w`. The result
  is `time_to_window + w/3 = time_to_expiry - 2w/3`.
- After `s` observed seconds, the conditional closing mean is the weighted sum
  of the observed prefix average and current oracle point. Only the remaining
  `r = w - s` seconds contribute noise, with weight falling from `r/w` to 0.
  This gives `r^3/(3w^2)`.
- During the opening lookback, an increment with `u` seconds left until the
  opening strike moves the closing average by 1 and the opening average by
  `u/w`. Integrating `(1 - u/w)^2` for `r` seconds, then adding the gap and
  closing contribution, gives `r - r^2/w + r^3/(3w^2) + gap + w/3`.
  The conditional spread mean is the observed opening fraction times the
  difference between the current oracle point and observed opening average.
  The eventual strike does not enter this calculation.
- The hourly Binance model compares the terminal point to the verified candle
  open. Its effective time is time to expiry. A positive-variance continuous
  model assigns zero probability to equality for either configured tie rule.

Prices, allowances, bounds and paper accounting remain Decimal. Time ratios,
the effective time, volatility, the allowance-adjusted displacement entering
the normal CDF and the CDF itself use float. Decimal estimator inputs must
round-trip through the float's shortest decimal representation. CDF outputs use
the same representation before the Decimal haircut. Partial means keep the
price-times-millisecond numerator in Decimal until that boundary.

Seeded synthetic tests check continuous variance within 3.5% and post-haircut
probability bounds within 0.012 against discretized Brownian paths, with a
geometric control variate. They also check unchanged five-share tranche and fee
accounting before the closing window. This analytical model does not reconstruct
the venue's sampling or missing-data rules. Prospective model scoring awaits
verified observations, the lagged sigma estimator and the walk-forward ledger.
A null result against the market is acceptable.


The entry ladder requires a conservative probability minus all-in acquisition cost edge of 4, 6 and 8 percentage points. Each increment is 5 shares, at least 60 seconds apart, with a maximum of 3 clips. One aggregate cash budget covers BTC/ETH/SOL together. Pending exposure blocks new entries. A falling mark price alone is never a reason to add; there is no size doubling.

Each addition must also strictly exceed the last accepted after-fee edge for its condition. Paper entries record that edge. Older entries without edge evidence still reserve cash but cannot support another tranche for their condition.

These probabilities are scenario assumptions, not calibrated forecasts. A binary token price and a futures price have different units. A perpetual hedge cannot guarantee the binary payout, particularly near expiry or when oracles disagree. Calibration, delayed-book replay and out-of-sample outcomes remain required before any live eligibility.

## Sources and rejected shortcuts

- [Çelik, September 2026 working draft](https://www.erenege.dev/writing/polymarket-5min-microstructure): investigates BTC five-minute price information and maker decisions. Predictive price information did not validate the fixed quoting candidate. This motivates testing execution costs and selection bias; it does not establish a profitable maker bot for current TWAP contracts.
- [Portnaya, June 2026](https://arxiv.org/abs/2606.19517): compares matched Bitcoin threshold claims with Binance option-implied probabilities. Its small hedged sample is not evidence that short-horizon Hyperliquid-perpetual price differences are risk-free.
- [Historical dependency-arbitrage research](https://arxiv.org/abs/2508.03474): motivates testing logical payout relationships. Historical opportunity counts do not establish current executable opportunities after fees.

We did not implement latency races, pretend queue fills, reward farming, automatic rebalancing across chains or martingale recovery. There are no captured Polymarket books or measured live profits from this session.

## Run the offline diagnostics

```sh
uv run glitch research-polymarket --output reports/polymarket-scenarios.json
```

The output file must be new, its parent must already exist, and symlink paths are rejected. This command reads no credentials and makes no exchange requests. It runs 5 fixed cases for each of 3 assets and 4 contract intervals: 60 synthetic checks. The JSON includes source hashes and all assumed inputs needed by the fixed generator. Re-running the same source produces identical output.

The cases show when fees erase a nominal two-cent paired discount; a deliberately larger paired discount; compatible ordered thresholds; an uncalibrated probability interval; and three equal increments followed by a refused fourth. Invented books with abundant depth cannot establish execution quality or a real opportunity frequency. There is no realized PnL or success-rate estimate.

The [first synthetic result ledger](experiments/polymarket-scenarios-001.md) preserves the historical fixture. The current schema declares a regime covariate and records 180 checks, 60 each at coefficients 0.07, 0.05 and 0.01. Every row carries its synthetic regime, and the ledger retains failed checks. Each group uses exponent 1 with matching synthetic market parameters. At paired 0.49 asks for 5 shares per side, the costs are 5.07494, 5.02496 and 4.92500 respectively. Only the 0.01 fixture clears the paired payoff and its 0.01-per-share buffer. Three ladder entries at 0.50 cost 7.76250, 7.68750 and 7.53750. The fourth entry exceeds the position cap in every variant.

Monetary values use Decimal and serialize as strings. The report lists the float inputs and outputs of the normal CDF estimator, whose Decimal inputs are checked for a round-trip through the shortest float string. The fixture uses invented oracle and futures inputs. A Hyperliquid price used in future settlement research would be a proxy for Chainlink or Binance. Report validation checks the full current report and source hashes. Use a fresh path for new results and preserve earlier reports alongside their original source.

## Execution limits

The official `polymarket-client==0.10.0` SDK is pinned. Its [convenience order path](https://github.com/Polymarket/py-sdk/blob/polymarket-client-v0.10.0/src/polymarket/_internal/actions/orders/place.py) can recover allowance failures by approving funds and retrying. Our adapter uses explicit signing and one plain submission instead. Existing API credentials are required; no credential creation is implicit.

The audit also found that the SDK's public `SecureClient.create()` can replace invalid API credentials or deploy a deposit wallet. The reviewed constructor is therefore EOA-only and uses the pinned private `_create` with credential validation disabled during bootstrap, followed by a read-only key check. Explicit credentials and wallet address are mandatory. An SDK upgrade requires repeating the side-effect and wire-format tests before changing the pin.

The controlled boundary is single-leg, paper-first and fail-closed. A durable account-bound intent must precede submission. Unknown responses remain locked for reconciliation; a timeout or 404 is not evidence that an order never existed. An accepted or matched response is not confirmed settlement. Unpaired inventory is not called arbitrage.

Use one canonical journal path and one process for a dedicated wallet. The file lock is local, not distributed. The module deliberately cannot clear accepted or ambiguous submissions: verified settlement reconciliation is unfinished. SDK-normalized rejections also remain locked because normalization can discard conflicting acceptance evidence. Only a proven pre-submission local failure can release an intent. Do not delete or replace the journal to resume trading.

For offline recovery, inspect the recorded status with `Journal.get(client_id)` while the runner is stopped. For new orders, `prepared` means the process never passed the durable pre-send checkpoint. `submitting` means the checkpoint committed and the request may have been sent. A legacy `intent` is ambiguous because older versions could send directly from that state. All three statuses block new orders, along with `unknown` and `accepted`. Neither the checkpoint nor an exchange acknowledgement establishes final settlement. The journal stores no signed payload.

Execution reservation is more conservative than the research fee estimate. Unknown fill fragmentation can create extra fee-rounding increments. Until the exact aggregation rule is verified, the boundary reserves the worst rounding cost for six-decimal share units, up to 10 pUSD per share in addition to the fee curve. This is a safety ceiling, not an estimate of actual fees, and can make small-account orders unavailable. Relaxing it needs evidence and new tests.

An authoritative live snapshot verifier is still required. The accessible SDK metadata does not provide a verified mapping for the opening strike, and HTTP 451 prevented checking the live discovery contract. The default factory must refuse live setup without this verifier. Supplying credentials does not remove the blocker.

Read [pUSD collateral documentation](https://docs.polymarket.com/concepts/pusd) before funding a separate account. No setup step here authorizes moving the user's Hyperliquid funds. Never reuse the private key previously pasted into chat; treat it as exposed.

## Rust paper settlement accounting

Use `glitch_polymarket::settlement_entry` with an empty `PaperPortfolio` and
one declared `SettlementPolicy` per replay. Declare annual rate, expected
redemption lag, dispute-tail allowance, and probability haircut separately for
5m, 15m, and 4h Chainlink TWAP and 1h Binance candle contracts. The hourly
haircut must exceed the Chainlink haircuts. Parameters have no defaults.
The existing fixed-scenario entry point uses its original nonrecycling budget.

Gebele and Matthes §4.3 derive the implied rate from
`D(tau) = exp(-r * tau)` and annualize the frontier in their empirical
estimate. For a one-unit payout, the first-order expansion around zero gives
`1 - D(tau) ≈ r * tau`. This paper engine uses that linear term with a
declared annual rate, as a required-edge add-on. The horizon is remaining time
to expiry plus both declared delays, divided by a 365-day year. First subtract
the family haircut from the conservative side probability, floored at zero,
then subtract the all-in cost per share and the lock-up charge. The engine
rounds the charge upward and the decision edge downward at 18 decimal places.
The scorer returns the horizon and both edges for descriptive comparisons.
All fixture and accounting arithmetic uses decimal amounts and integer
milliseconds. There are no float fields.
[Capital Lock-Up and Settlement Discounting, §4.3 and §9.9](https://arxiv.org/html/2605.31431).

Replay settlement observations in availability order. Proposals and disputes
keep the full entry cost open. Protocol finality gives the payout per share.
The portfolio derives entitlement from those payout terms and its own shares.
A cumulative cash observation may be partial, and repeated snapshots never
credit cash twice. Proceeds become available at the later of full observed redemption and
the declared release time. A zero-entitlement position needs
an explicit zero closeout. The liability snapshot lists status and cost by
condition, including disputed positions. The paper clock never infers
redemption from expiry or from the passage of the declared delay.
[Protocol Finality and Observed Redemption, §4.6](https://arxiv.org/html/2609.15373).

The fixtures exercise accounting with synthetic inputs. They contain no
measured redemption delays or market results. Historical survival counts,
Python bindings, and frozen study declarations and trial-ledger integration
remain separate work. Any replay of inspected history is exploratory.

### Same-close horizon coherence

The offline Rust `horizon_coherence` diagnostic compares simultaneous Up
probability intervals for different 5m, 15m, or 4h contracts with the same
asset, terminal Chainlink TWAP window, and tie rule. The caller must independently
verify both opening strikes and the settlement definitions. Each interval must
match its own condition and rule hash, and both must describe the same instant
while the contracts are open.

For a common terminal value X and strikes K_low < K_high, the event
X >= K_high is a subset of X >= K_low (the same implication holds with strict
ties). Therefore P(Up at K_high) <= P(Up at K_low). If even the lower bound
for the higher strike exceeds the upper bound for the lower strike, their
difference is the smallest forced violation. Equal strikes require a common
probability, so either direction of interval separation counts. Arithmetic is
decimal throughout, and the diagnostic flags a gap only when it strictly
exceeds the caller's explicit cost tolerance per unit payout.

This ordering follows from the payoff definitions. The
[deadline ladder study](https://arxiv.org/abs/2610.36639) uses different
events with a common occurrence and ordered deadlines. Contracts with different
closing windows do not inherit that ordering. This diagnostic is an offline
API for supplied intervals. Conditional TWAP forecasts, a declared walk-forward
trial ledger, and comparison with independently verified simultaneous books
require separate validation.
