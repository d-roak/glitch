# Polymarket binary book replay

`glitch_polymarket::binary_book` exposes the offline Rust `binary_book_v1`
engine for one validated BTC, ETH or SOL binary market per invocation. It
uses typed inputs and exact decimal amounts throughout. Each invocation binds
to the supplied market's condition, outcome tokens, rules and taker fee
schedule. The current slice accepts a 50 ms delay and explicitly zero maker
fees and models no rebates.

Pass the events in collector receipt order, retaining the collector's
original order within each millisecond. A callback scheduled at time
`t` receives only the prefix through `t - 50 ms`, inclusive. The callback
receives no simulated fills or settlement results from the future. Submit
the returned limit buy at `t`, after applying receipts through `t`. Takers
walk the latest fresh two-sided snapshot at or below their limit. Each level
uses the existing per-level fee and collateral rounding. Unfilled taker
size expires immediately. Takers share the remaining displayed depth in
their scenario until a snapshot replaces it.

Every declared maker fraction has its own scenario with the same frozen
decisions. A passive order must start below the displayed ask, and only one
passive order may rest per outcome in each scenario. Only a sell trade
strictly below the resting price with source time strictly after submission
can contribute size. Its receipt must be strictly before expiry. The
declared fraction applies to the observed sell size, capped at the remaining
order size, with accounting at the resting limit. Zero is the baseline.
These scenarios are sensitivity assumptions. The source stream cannot identify
queue position. Quote touches and equal-price prints contribute zero. A
marked gap invalidates the outcome book and censors any resting order for
that outcome. An order still resting at the recording horizon is
right-censored if its declared expiry falls after the horizon.

The report counts attempted callbacks that return an order, skipped
callbacks that return no order, attempted orders unavailable due to modeled
book or placement constraints, and filled orders whose settlement input
is missing. Rejected input returns an error. Settlement accepts a final
contract reference value bound to the exact rule hash and honors the
contract's tie rule. The caller must attest the reference's source and
coverage. The engine does not derive a Chainlink TWAP or Binance candle
from other feeds. The payout field is entitlement before redemption.

The synthetic tests exercise accounting and timing. They provide no
performance evidence. This slice returns typed reports with deterministic
ordering for deterministic callbacks. Archive loading and provenance,
canonical report bytes and schemas, code and data hashes, persistent trial
ledgers, and redemption accounting remain separate integration work.
