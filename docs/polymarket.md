# International Polymarket

Scope: BTC, ETH and SOL up/down contracts. This is a separate venue from Hyperliquid. Its pUSD collateral and credentials are not the Hyperliquid perpetuals balance.

Live integration is blocked. On 2026-09-17, direct requests to market discovery and the official eligibility endpoint returned HTTP 451 in this environment. No proxy, alternate market endpoint or location workaround was attempted. No Polymarket order, approval, bridge transfer or wallet deployment was submitted.

Issues opened before implementation: [execution #34](https://github.com/glitch-trading/glitch/issues/34) and [research #35](https://github.com/glitch-trading/glitch/issues/35).

The later [public-wallet and copy-trading request](polymarket-copy-trading.md) is tracked separately in #36. It does not identify or accuse any wallet of insider trading.

## Contract identity first

Each input needs the condition ID, both token IDs, opening strike, start/end timestamps, exact oracle, tie rule, tick size, minimum size and current fee parameters. A ticker or slug is insufficient. Missing authoritative opening data makes a contract unavailable for the directional strategy.

The [dated predictions changelog](https://docs.polymarket.com/changelog/predictions) records opening and settlement TWAP adoption on August 7, 2026, and the move of all 5-minute markets to 60 seconds on August 14. The 15-minute and 4-hour contracts also use 60-second windows. The August 17 taker-delay update is 50 ms; do not copy stale 250-ms assumptions into an execution model.

Hourly contracts must be checked separately. The [SOL hourly example](https://polymarket.com/event/solana-up-or-down-september-11-2026-12am-et) specifies a Binance SOL/USDT candle. It cannot be substituted for a Chainlink settlement event. The library supports explicit hourly candle metadata, without claiming all hourly contracts use identical rules.

The [official TWAP stream](https://docs.polymarket.com/market-data/chainlink-twap) publishes source timestamps and exact E18 values. It has no historical replay after disconnect. Local Hyperliquid tick averaging is not an authoritative replacement: the complete sampling and missing-data rules are not published. Never reconstruct the opening strike from a convenient nearby futures tick.

## Declared strategies

These are our fixed adaptations, declared in #35 before scenario results. No parameter search or fitted profitability claim is attached to them.

### Complementary outcomes

Buy equal shares of Up and Down for the same condition only when total executable ask-depth cost, taker fees and a 0.01-pUSD-per-pair buffer fit below the payout floor. The research clip is 5 shares per side, subject to the market minimum.

Under the current [fee schedule](https://docs.polymarket.com/trading/fees), the crypto coefficient is 0.07: fee = shares × coefficient × price × (1 − price). The implementation takes fee parameters from the contract and conservatively rounds each depth-level fee upward to 0.00001. It assumes no rebates. At 0.50 on both sides, 5 paired shares cost 5.175 before other costs, against a 5 payout.

The paired payout is supported by [complete-set merging](https://docs.polymarket.com/trading/positions/manage). Acquisition is not atomic. Two FOK orders can leave one filled leg; [batch submission](https://docs.polymarket.com/trading/place-orders) does not remove this risk. Plans are diagnostic only, never an instruction to execute both legs automatically. Network costs, settlement delays and stranded-leg liquidation can consume the buffer.

### Ordered thresholds

For verified strikes K_low < K_high, Up(K_low) plus Down(K_high) has a payout floor of one only when the terminal event, oracle, averaging window and tie conventions agree. The implementation rejects incompatible metadata. Different timeframes are not automatically complements, and opening strikes cannot be guessed.

### Futures-relative incremental entry

An uncalibrated normal-price scenario converts distance to the opening strike into a probability interval. Volatility is in underlying-price units per square-root second, not annualized percentage returns. Futures/oracle basis uncertainty, TWAP uncertainty and a probability haircut are explicit inputs. The observed basis must fit inside the declared allowance. The final TWAP window is excluded because partial-window conditioning is not implemented.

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

The [first synthetic result ledger](experiments/polymarket-scenarios-001.md) records the historical inputs, exact costs and interpretation limits. The revised ladder fixture uses assumed lower probability bounds of 0.70, 0.75, 0.80 and 0.85 with the same 0.50 ask and 60-second spacing. The accepted after-fee edges are 0.1825, 0.2325 and 0.2825. The fourth clip still exceeds the position cap. The three accepted clips still cost 7.762500 pUSD in total. Use a new report path with the revised source.

## Execution limits

The official `polymarket-client==0.10.0` SDK is pinned. Its [convenience order path](https://github.com/Polymarket/py-sdk/blob/polymarket-client-v0.10.0/src/polymarket/_internal/actions/orders/place.py) can recover allowance failures by approving funds and retrying. Our adapter uses explicit signing and one plain submission instead. Existing API credentials are required; no credential creation is implicit.

The audit also found that the SDK's public `SecureClient.create()` can replace invalid API credentials or deploy a deposit wallet. The reviewed constructor is therefore EOA-only and uses the pinned private `_create` with credential validation disabled during bootstrap, followed by a read-only key check. Explicit credentials and wallet address are mandatory. An SDK upgrade requires repeating the side-effect and wire-format tests before changing the pin.

The controlled boundary is single-leg, paper-first and fail-closed. A durable account-bound intent must precede submission. Unknown responses remain locked for reconciliation; a timeout or 404 is not evidence that an order never existed. An accepted or matched response is not confirmed settlement. Unpaired inventory is not called arbitrage.

Use one canonical journal path and one process for a dedicated wallet. The file lock is local, not distributed. The module deliberately cannot clear accepted or ambiguous submissions: verified settlement reconciliation is unfinished. SDK-normalized rejections also remain locked because normalization can discard conflicting acceptance evidence. Only a proven pre-submission local failure can release an intent. Do not delete or replace the journal to resume trading.

For offline recovery, inspect the recorded status with `Journal.get(client_id)` while the runner is stopped. For new orders, `prepared` means the process never passed the durable pre-send checkpoint. `submitting` means the checkpoint committed and the request may have been sent. A legacy `intent` is ambiguous because older versions could send directly from that state. All three statuses block new orders, along with `unknown` and `accepted`. Neither the checkpoint nor an exchange acknowledgement establishes final settlement. The journal stores no signed payload.

Execution reservation is more conservative than the research fee estimate. Unknown fill fragmentation can create extra fee-rounding increments. Until the exact aggregation rule is verified, the boundary reserves the worst rounding cost for six-decimal share units, up to 10 pUSD per share in addition to the fee curve. This is a safety ceiling, not an estimate of actual fees, and can make small-account orders unavailable. Relaxing it needs evidence and new tests.

An authoritative live snapshot verifier is still required. The accessible SDK metadata does not provide a verified mapping for the opening strike, and HTTP 451 prevented checking the live discovery contract. The default factory must refuse live setup without this verifier. Supplying credentials does not remove the blocker.

Read [pUSD collateral documentation](https://docs.polymarket.com/concepts/pusd) before funding a separate account. No setup step here authorizes moving the user's Hyperliquid funds. Never reuse the private key previously pasted into chat; treat it as exposed.
