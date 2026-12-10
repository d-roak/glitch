# International Polymarket

Scope: BTC, ETH and SOL up/down contracts. This is a separate venue from Hyperliquid. Its pUSD collateral and credentials are not the Hyperliquid perpetuals balance.

Live integration is blocked. On 2026-09-17, direct requests to market discovery and the official eligibility endpoint returned HTTP 451 in this environment. No proxy, alternate market endpoint or location workaround was attempted. No Polymarket order, approval, bridge transfer or wallet deployment was submitted.

Issues opened before implementation: [execution #34](https://github.com/glitch-trading/glitch-core/issues/34) and [research #35](https://github.com/glitch-trading/glitch-core/issues/35).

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

The original #71 benchmark, including its pre-opening and hourly variants,
is preserved in [PR #244](https://github.com/glitch-trading/glitch-core/pull/244).
The current same-close research benchmark is described below.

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
API for supplied intervals.

#### Archived book comparison

`horizon_book_coherence` accepts four archived ask books (Up and Down for
each contract), a share clip, an explicit receipt cutoff and freshness
limit, and an additional cost tolerance per share. All four books must share
one source timestamp while both contracts are open. Each market declares
its fee evidence ID and half-open validity period covering both the source
timestamp and decision cutoff. The caller verifies the cited rates, market
rules, opening strikes and common source clock.

The diagnostic walks each ask book for the entire clip and includes
nonlinear taker fees at each depth level. If an Up share costs `U` and a Down
share costs `D` on average, the interval is `[max(0, 1 − D), min(1, U)]`.
These are the values at which buying Up or Down would break even on a unit
payout. Unit costs round upward to 18 decimal places, widening the interval
conservatively. Crossed implied intervals, insufficient depth and
incompatible contracts are rejected. The existing strike-order check
reports the minimum gap and flags it only if it strictly exceeds the
declared additional tolerance. Price, size, fees and gaps use Decimal
throughout. The report retains the four depth estimates, fee evidence IDs,
source time, and decision cutoff.

The fixture uses synthetic books and exercises fee and depth arithmetic.
The output is labelled `same_close_book_diagnostic`. Real comparisons still
require an independently verified archive, and replay must account for
quote changes between observation and any hypothetical fill.

#### Conditional TWAP benchmark

`glitch.models.twap_fair_value.twap_up_diagnostic` estimates an Up probability
for an open BTC, ETH, or SOL 5m, 15m, or 4h contract under the zero-drift
continuous arithmetic Brownian model from #71. Supply the same underlying
closing state and lagged price-unit volatility to each contract sharing a
close. Each opening observation binds its own condition, rule hash, asset,
oracle, exact 60-second opening window, receipt time, and strike. The caller
must verify the original market metadata, source values and window coverage
before using the `caller_verified_chainlink` provenance. Fixtures use
`synthetic`. The output records when the underlying was observed and when the
inputs were available, so delayed receipt can be respected in a replay.

The model conditions on the underlying point and the exact observed prefix
of the closing average once it starts. Completed 5m Up/Down signs alone leave
the point and prefix unknown. Before the closing window, independent Brownian
increments give conditional mean equal to the current point and effective
variance time equal to the gap to the window plus `w/3`, for window width
`w = 60` seconds. Inside the window, with `r` seconds remaining, the
conditional mean is `((w-r) × prefix_average + r × point) / w`. A future
increment at offset `u` enters the average with weight `(r-u)/w`, so
integrating the squared weight gives effective variance time `r³/(3w²)`.
Multiplying this time by lagged volatility squared gives the variance.
The Up probability is the standard normal CDF of mean minus strike divided
by standard deviation. Positive variance makes equality a zero-probability
event in this model. The derivation uses the
[Brownian covariance identity](https://ocw.mit.edu/courses/15-070j-advanced-stochastic-processes-fall-2013/6774cb366bae388320c0c8a251ee8daf_MIT15_070JF13_Lec6.pdf).

Price and price-times-millisecond displacement stay Decimal until the
statistical boundary. Effective time, volatility, displacement and the CDF
use float inside the estimator. Decimal inputs to the estimator must survive
an exact shortest-decimal round trip. The returned Decimal probability uses
the float's shortest round-tripping representation. The result is labelled
`conditional_twap_diagnostic`.

The fixed synthetic tests use 12,000 seeded paths per observation time and
compare all three horizons to simulated closing averages within 0.015. They
cover the final 5m segment start, the start of the closing window, and a
partially observed window. The fixture checks the model's arithmetic.
Venue sampling, an independently verified archive, simultaneous books,
dated depth and fee allowances, and a declared chronological trial ledger
remain outside this benchmark. Any future Hyperliquid inputs must be
explicitly identified as proxies.

#### Synthetic conditioning on completed 5m signs

`glitch.models.twap_segment_signs.segment_sign_diagnostic` takes a synthetic
opening point, shared opening strike, and fixed price-unit volatility. It
estimates the 15m Up probability after zero, one or two consecutive 5m signs.
The first 5m segment shares the 15m strike. The second segment compares its
closing average to the first closing average. The 15m outcome compares the
third closing average to the original strike. Each synthetic close uses the
last 60 seconds of its segment, with Up on equality. This fixed payoff
definition accepts no venue contract metadata or market data.

Under the #71 arithmetic Brownian model, start each 60-second window after a
240-second independent increment. For unit volatility and window width
`w = 60`, write `E = B(w)` and `A = ∫ B(t) dt / w`. Integrating the
[Brownian covariance identity](https://ocw.mit.edu/courses/15-070j-advanced-stochastic-processes-fall-2013/6774cb366bae388320c0c8a251ee8daf_MIT15_070JF13_Lec6.pdf)
gives `Var(E) = w`, `Var(A) = w/3`, and `Cov(A,E) = w/2`. Thus
`A = E/2 + R`, with independent Gaussian residual `R` of variance `w/12`.
The shared increment preserves dependence between the average and the point
that carries over to the next segment. This is a model adaptation to ordered
price changes. The cited deadline ladder study orders occurrence events by
deadline.

The fixed recipe declares seed 101, 32,768 paths and all seven sign histories
before simulation. Each row gives the number of matching paths and 15m Ups.
A row without matching paths has no estimate. Opening displacement and
volatility round-trip at the float boundary. Gaussian sampling and price
offsets use float, and probabilities are Decimal ratios of integer counts
at 28-digit precision. Tests reconcile the counts and compare every row
against an independent seeded five-second path simulation.

The result is labelled `synthetic_segment_sign_diagnostic`. Real segment
events still require independent verification of strikes, windows, receipt
times and settlement rules. The historical walk-forward, append-only trial
ledger, labelled Hyperliquid proxy and synchronized archive study remain open.

#### Chronological minute-close proxy replay

`glitch.models.twap_proxy.replay_proxy` takes a frozen `ProxyDeclaration` and
contiguous `MinuteClose` observations. Declare the asset, provenance, inclusive
UTC 15-minute close range and a Decimal probability-gap tolerance before
looking at results. The fixed recipe evaluates the existing trailing
60-return and EWMA 0.94 estimators at every declared close, five minutes
before settlement. Both use only closes through the forecast timestamp.
The earliest warm-up starts at the first declared 4h opening. The recipe
keeps both variants and every timestamp, including unavailable estimates.

A completed minute close stands in for each opening or terminal average.
The forecast-time close stands in for the current point. At this lead the
Brownian TWAP benchmark uses 260 effective seconds (240 to the last minute
plus 60/3). The event used for scoring compares the terminal close proxy
against each horizon's opening close proxy, with Up on equality. This
approximates the observation process and assumes availability at the
minute boundary. The 5m strike proxy equals the forecast-time point by
construction, so its forecast is always 0.5 when volatility is available.
The 4h windows overlap, so the trial rows are dependent.

The typed report includes a digest of the consumed timestamp/price pairs,
the two trials per close, three per-horizon Brier contributions per trial,
and the largest breach of the shared-close strike ordering. A breach must
strictly exceed the declared tolerance to be flagged. This tolerance is
a model diagnostic threshold. Venue fees and executable depth belong to
the separate archived-book diagnostic. Prices and gaps are Decimal, and
Brier contributions use 28-digit Decimal arithmetic. The report lists
the float quantities used by the volatility and TWAP estimators. Incoming
prices, displacement and sigma are checked at the float boundary.

Every report is exploratory. The typed API emits a complete per-run trial
ledger. To retain it, call
`glitch.models.twap_proxy_archive.archive_proxy_replay(run, declaration, closes)`
with a new directory under an existing local archive directory. It writes
`declaration.json` before inspecting the observations and publishes the
complete `result.json` after replay. Decimal values are stored as strings.
A rejected dataset publishes the validation error and re-raises it. A run
directory with a declaration and no result marks an incomplete attempt.
Use a fresh directory for each retry. Existing attempts are preserved.

To replay a frozen local dataset from the shell, use:

```sh
uv run --locked python -m glitch.models.twap_proxy_cli study.json closes.csv reports/new-run
```

The declaration must contain exactly these fields:

| Field | Required value |
| --- | --- |
| `asset` | `BTC`, `ETH`, or `SOL` |
| `source` | `synthetic` or `hyperliquid_settlement_proxy` |
| `first_close_ms`, `last_close_ms` | Inclusive UTC 15-minute trial boundaries as JSON integers |
| `gap_tolerance` | Probability-gap threshold as fixed-point decimal text |
| `recipe_id` | `fair_value.same_close_minute_proxy@1`, `fair_value.same_close_minute_proxy@2`, or `fair_value.same_close_minute_proxy@3` |
| `input_sha256` | Lowercase SHA-256 of the entire CSV file, including its header and line endings |
| `source_reference` | A nonempty reference to the dataset's origin and minute-close construction |

Use an ASCII CSV with header `as_of_ms,price`, UTC millisecond timestamps at
completed minute boundaries, and fixed-point price text. Record the source
reference and checksum before evaluation. The command freezes the declaration and
the estimator list before opening the CSV. It checks the raw file checksum before
parsing prices and records input failures in `result.json`. The report retains
the existing separate digest of the observations consumed by the model. The
source reference is supplied by the operator and requires independent verification
for a historical study. Every local run remains exploratory.

For a raw archived Hyperliquid one-minute candle response, pass its
`response.json` in place of the CSV and add these two declaration fields:

| Field | Required value |
| --- | --- |
| `input_format` | `hyperliquid_candle_snapshot_1m` |
| `retrieved_at_ms` | Archive retrieval time from the capture manifest, as a UTC millisecond JSON integer |

Use `hyperliquid_settlement_proxy` as the source and freeze the SHA-256 of
the raw response bytes. Record the original capture reference and use the
retrieval time from that capture. Each row must match the declared asset,
carry interval `1m`, and be an aligned, completed candle in a contiguous
sequence. The venue's inclusive last millisecond `T` becomes the completed
minute boundary `T + 1`. The replay rejects candles completing after the
declared retrieval time. Forecasts still assume historical availability at
the minute boundary. The capture timestamp documents when the archive was
retrieved.

The `@2` recipe predeclares two controls on each estimator and horizon
row. The constant control predicts 0.5. The point-price control uses the
same forecast-time point, opening proxy and lagged volatility as the TWAP
model. Under driftless arithmetic Brownian motion, the terminal increment is
normal with variance equal to volatility squared times 300 seconds. The
point-price Up probability is the standard normal CDF of the displacement
from strike divided by that standard deviation. This adapts the point
diffusion in [Çelik, §3.1, equation 1](https://www.erenege.dev/writing/polymarket-5min-microstructure#31-a-diffusion-probability-and-a-fitted-price-description)
to the replay’s minute-close inputs. The TWAP model continues to use 260
effective seconds.

Each horizon in the `@2` report adds Decimal `point_probability`,
`point_brier`, `constant_probability` and `constant_brier` fields. The
point control uses float standard deviation and CDF arithmetic with
round-trip-checked Decimal inputs, as the TWAP estimator does. Both models
and the constant control use the same binary outcome and Brier formula.
Pairwise comparisons use rows with all scores present. An unavailable
model pair retains the row, the reason and the constant score. The
`@1` report format is unchanged.

The `@3` recipe keeps the same forecasts and trial rows as `@2` and adds
six summary cells, one per declared estimator and horizon. Each cell reports
`trials`, `paired`, and `unavailable`. The `twap_brier`, `point_brier`, and
`constant_brier` fields are arithmetic means of the corresponding Decimal
row scores over the same complete pairs. All three are null when there are
no complete pairs. This uses the existing 28-digit Decimal context and keeps
all failure reasons in the trial rows. Read the means with their coverage.
Overlapping horizons and shared observations make these descriptive scores
dependent.

A historical proxy dataset run and a comparison against independently verified
simultaneous venue books remain open. The tests use synthetic closes and
exercise causal ordering, proxy scoring, unavailable trials and archive
publication.

#### Conditional forecast versus archived books

The Rust `horizon_model_book_gap` diagnostic compares a supplied
`TwapForecast` with the same contract's dated Up and Down books. To use the
Python benchmark, carry over its probability as exact decimal text, its
observation and availability times, its source label, and the original
contract metadata used to compute it. The Rust API checks its standard
Decimal precision and range limits and rejects values outside those limits.
The forecast and both books must share a source timestamp, and all evidence
must be available by the specified cutoff. The caller verifies the clocks
and original evidence. Synthetic inputs retain their label.

The gap is the Decimal distance from the probability to the nearest point
in the existing fee- and depth-adjusted interval. The distance is zero
inside the interval. Only a gap strictly above the declared additional cost
per share sets the diagnostic flag. Depth and fees are already included in
the interval. Repeat for each horizon and use `horizon_book_coherence` for the
cross-contract strike-order check. This API has fixture coverage and requires
verified simultaneous books and underlying observations for an empirical study.

## Paired execution-risk sensitivity

In Rust, declare an `ExecutionRiskGrid` of explicit decimal probability points
and a collateral cost per attempt that incurs a chain revert. Evaluate the grid
against `PairedBooks::CompleteSet` or `PairedBooks::ThresholdDominance` with the
existing clip, buffer and quote-time inputs. The typed report carries the engine
ID, pair and quote-time inputs, plus an ordered row for each declared point.
Rows retain negative and zero EV, a failed floor or buffer gate, and pricing
errors such as insufficient bid depth. All quantities, fees, probabilities and
outputs are decimal. This API has no serialized configuration or CLI surface.

The paired plan supplies the after-fee payout floor. When only one leg settles,
the unwind sells that token into its own bid side, consuming the best levels
first. Proceeds round down to six decimal places and the existing taker fee
rounds up per level. Stranded loss is the greater of zero and entry cost minus
net sale proceeds. Both legs must have sufficient bid depth for the full clip.
A snapshot prices a counterfactual unwind at displayed depth. Later bid depth
and actual fills are unobserved.

By linearity of expectation, multiply the paired plan's net floor by the
probability of both legs settling, then subtract each leg's unwind loss times
the probability of only that leg settling. Subtract the incremental revert
cost times the probability of a revert. These are unconditional probabilities
for one paired attempt. The two one-leg outcomes and the both-settled outcome
are mutually exclusive. A revert may overlap a one-leg outcome, in which
case both charges apply. Attempts with no settlement and no revert contribute
zero. Only strictly positive EV on an available plan marks a paper candidate.

The depth walk follows the distinction between ask costs and bid proceeds in
[Gebele, Mutzel and Matthes](https://arxiv.org/html/2608.00666v1). The separation
of off-chain matching and chain reverts follows the transaction lifecycle in
[Shen et al.](https://arxiv.org/html/2606.16852v2). The EV is a deterministic
accounting adaptation of those mechanisms. The grid probabilities and
incremental revert cost are scenario inputs with no empirical estimates.

Multi-strike optimization and the monotone KL diagnostic remain out of this
slice. The checked [Chainlink opening-price rule](https://docs.polymarket.com/changelog/predictions)
and [hourly Binance example](https://polymarket.com/event/bitcoin-up-or-down-september-14-2026-4pm-et)
use the opening reference for the named window. A set of three distinct
strikes sharing a verified in-scope settlement rule was not established.
