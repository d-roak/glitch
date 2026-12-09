# Execution

The execution adapter uses Hyperliquid Python SDK 0.22.0. Offline tests cover signing with a public test scalar and an intercepted HTTP boundary. Verification never submits funded orders. Read-only account loading and restart reconciliation are available as Python APIs. There is no automatic live strategy runner.

## Account snapshots

`load_account_snapshot(network=..., account_address=..., baseline=...)` in `quant.account` uses public `/info` requests. Use the actual trading account address. The optional `venue` accepts `Venue.DEFAULT` (`"default"`) or `Venue.XYZ` (`"xyz"`). The default sends an empty `dex` for clearinghouse state, frontend open orders and midpoints. The xyz selection sends `dex="xyz"` for those reads and expects qualified symbols such as `xyz:GOLD` in positions, open orders and their midpoint keys. Account abstraction is queried at the account level.

The loader supports segregated accounts with `disabled` or `default` abstraction. Unified accounts, portfolio margin and DEX abstraction fail closed because their collateral accounting differs. Spot and conditional orders also fail closed. Every position and open order on the selected venue counts toward the snapshot, including symbols outside the strategy allowlist. Restart reconciliation and order submission require native account state. The xyz selection is available through the read-only Python API.

Positions and open orders are read twice. A changed position size or order set rejects the snapshot. Position values must sum to the exchange's total notional. Remaining order size, duplicate IDs, decimal values and response shapes are validated. Exposure valuation uses the greater of the position's implied mark and its public midpoint. Order-only symbols require a public midpoint. Orders without a client ID get an exchange-ID-derived local exposure ID; that ID must never be submitted or reconciled as a real client ID.

These REST requests are not an atomic exchange transaction. Equal bracketed reads reduce inconsistent-state risk but cannot prove that no intervening fill occurred. Maintain one process and API wallet per account, disable other writers, and reconcile after every action. A WebSocket state machine would be a separate implementation.

### Daily-loss baseline

`baseline` is a required callback receiving the exchange snapshot timestamp. It returns a `DailyBaseline` with network, trading account, venue, UTC day, midnight opening equity, net deposits/transfers minus withdrawals, and `transfers_through` equal to that exact timestamp. Use `venue=Venue.XYZ` on an xyz baseline and attest equity and transfers for that venue. A venue mismatch, missing data, wrong day or incomplete coverage rejects the snapshot.

The callback is an operator/ledger attestation, not exchange-verified history. Reconstruct midnight equity and complete transfers before providing it. PnL is `current_equity - opening_equity - net_transfers`, so fees, funding and unrealized changes already included in exchange equity are counted once. Do not use a new mid-day balance as opening equity, reset the baseline on restart, or subtract fees/funding again. No callback implementation or zero-PnL fallback is supplied.

### Rust UTC opening equity

The native default-venue Rust adapter applies `glitch_exec_hl::baseline::BaselineStore` to an account obtained with `AccountReader::snapshot_without_baseline`. The [seed template](../examples/ema-vwap-baseline.json) uses the existing six-string JSON format. Seed equity must come from an operator-attested UTC opening. The store verifies that transfer history since the attested timestamp is empty before calculating PnL.

Pass the same account-bound journal and seed path across restarts and strategy changes. The journal pins the opening by venue and UTC day. The store archives a new opening only when equal flat snapshots bracket midnight, no intents are unresolved, and the complete transfer, fill and funding responses are all empty. Without a journal the store can use and extend a seed or archive, and it skips the checkpoint.

An unverified snapshot has no daily PnL. The baseline entry gate returns `awaiting_daily_baseline` for exposure-increasing orders. Reconciliation and separately validated reduce-only protection can use the observed account state. The offline BTC replay also pins its attested opening in its own journal. The first pin adds a table to the existing journal and retains its intents and halts.

### Clock bounds

Acquisition must finish within 5 monotonic seconds. Local wall elapsed time must agree with monotonic elapsed time within 0.5 seconds. Initial and final exchange timestamps must be ordered and within 2 seconds of the relevant local observations. Every submission checks monotonic freshness, wall-clock drift, account/network binding and the UTC daily-loss boundary. GTC orders repeat freshness and risk checks after confirming their cancellation deadline.

Exchange timestamps are a bounded sanity check, not proof of NTP synchronization or negligible latency. Maintain host clock synchronization independently. Long requests, clock jumps and stale snapshots stop submission; they never trigger an automatic order retry. [Account response and collateral modes](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/info-endpoint/perpetuals), [open orders and abstraction states](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/info-endpoint).

## Submission contract

`create_exchange(network=..., account_address=..., timeout_seconds=10)` reads `HYPERLIQUID_PRIVATE_KEY` from the environment. The account address is the trading account, not the approved API wallet address. Network must be `testnet` or `mainnet`; timeouts must be positive and at most 30 seconds. The wrapper omits the wallet from its representation and suppresses the SDK's signed-payload debug logging. Never paste an API-wallet key into chat, source code or a shell command. Revoke any exposed key before replacing it.

`OrderJournal(path, network=..., account_address=...)` persists its network/account binding and takes an exclusive file lock. Use one dedicated journal path and one API wallet per trading account. Opening the file for another account/network, or opening it twice concurrently, fails. Different paths cannot coordinate the same account; the operator must enforce the single-runner rule. Legacy unbound journals are refused and must be preserved for manual reconciliation.

`submit_limit_order(exchange, journal, order, now=..., live=True, risk=..., time_in_force="Ioc")` checks risk and binding, converts the ID to the SDK's `Cloid`, and exercises actual SDK wire conversion before recording an intent. Conversion errors therefore do not create ambiguous exchange outcomes. `RiskContext.snapshot` must contain the loaded `AccountSnapshot`, and `RiskContext.account` must be that snapshot's account object. Passing a standalone caller-built `Account` is refused. Snapshot classes are in-process data contracts, not a security boundary against code that fabricates their fields.

IOC is the default: any unfilled remainder cancels immediately. Explicit `Gtc` first requires the exchange to confirm a 30-second scheduled cancellation deadline. Confirmation must leave at least 5 seconds before that deadline, regardless of configured account/quote ages. Late or failed confirmation prevents submission. This deadline cancels all open orders on that account, including orders from another process. It does not close filled positions. Native perpetuals are the only supported instruments.

The intent is committed before transmission. A valid single-order response returns `Submission.outcome` as `filled` or `resting`. The parser validates nested result shape, order ID, filled amount and price against the intent. An explicit rejection raises `OrderRejected`; malformed responses and transport failures raise `SubmissionError` and leave the intent unknown. Exchange-provided error text is not echoed. [Exchange response formats](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/exchange-endpoint).

## Reconciliation

Pending, accepted and unknown intents block further orders that increase exposure. A valid exchange-enforced reduce-only exit remains available. An accepted order still needs reconciliation because even an immediate fill changes account exposure.

`journal.reconcile(info, client_id, now=...)` makes a read-only `query_order_by_cloid` call using the journal's bound account. The `Info` object's endpoint must match the journal network. The reply must match the persisted coin, side, client ID, price, original quantity and reduce-only flag. Unknown IDs, unsupported statuses and failed requests leave the intent unresolved. An unknown ID is not permission to resend.

After a recognized exchange status clears the intent, fetch a fresh account snapshot with a timestamp later than reconciliation before increasing exposure. Include all open orders and positions, fees and funding in the account state. A reconciled `open` order still exists at the exchange and must count toward exposure. [Order status API](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/info-endpoint).

`reconcile_restart(info, journal, baseline=...)` queries every persisted pending, accepted or unknown intent before calling the account loader. A missing ID or failed status lookup stops recovery without resubmitting anything. The snapshot request start and exchange timestamp must both be later than the last reconciliation. The operator may repeat read-only recovery when the exchange timestamp has not advanced yet. A previously reconciled journal still requires a fresh account load.

`journal.halt("operator stop")` appends a durable stop to the account-bound journal. Exposure-increasing orders are blocked across restarts. Cancellation, reconciliation, and validated reduce-only exits remain available. Once the journal has no unresolved intents, obtain a fresh snapshot through `reconcile_restart` and explicitly call `journal.release_halt(snapshot, maximum_age=limits.max_account_age_seconds)`. Both the snapshot request and exchange timestamps must follow the latest halt and reconciliation. Recovery alone leaves the stop active.

`cancel_order(exchange, journal, client_id, live=True)` cancels only an order already recorded in the account-bound journal. It records unknown state before sending `cancel_by_cloid`. Confirmation does not clear uncertainty: query order status and refresh the account afterward. Rejections, malformed responses and timeouts leave the intent unresolved. Cancellation does not open or close a position and does not need a daily-loss baseline.

The journal tracks submission uncertainty; it is not a position ledger. Never clear records manually to bypass a failed reconciliation. Keep the database and lock file together, and close the journal when the operator process exits.

## Remaining operating requirements

Before an explicitly authorized funded test, supply a verified daily-equity/transfer ledger and a controlled operator flow. Check account/API-wallet approval and permissions without exposing the credential. Source instrument precision and quotes from current exchange metadata/books. Record fill-level fees, funding, slippage and final reconciled positions. Passing offline tests does not establish live readiness or positive expectancy. No funded validation or strategy runner is included.

Hyperliquid's `scheduleCancel` requires at least 5 seconds of lead time and allows at most 10 triggered deadlines per UTC day. Continuous GTC operation would need a monitored refresh loop, which this adapter does not provide. [Cancellation deadline](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/exchange-endpoint#schedule-cancel-dead-mans-switch).

## BTC testnet entry preflight

`quant.btc_guard.btc_entry_budget` reads a dedicated native testnet account and
requires a flat account, no open orders, and no unresolved journal intents. It
returns a gross BTC entry ceiling equal to 10% of the smaller of equity and
withdrawable collateral. The snapshot uses the lower withdrawable amount from
the two account reads. Any future submitter must apply this ceiling to the
actual order alongside the existing price, size, and exposure checks.

Daily loss compares equity adjusted for net transfers with the attested UTC
opening equity. Loss at or above 5%, an unresolved intent, or incomplete or
stale account evidence latches the journal. Restarting or passing midnight
leaves the latch in place for operator review. Preserve the journal and
reconcile exchange state before planning any recovery. This module has no
signing, order submission, or automatic reset entry point.

### Default-venue adoption cycle

`adopt_default_venue(info, journal, baseline=...)` is a read-only readiness
check for the native Hyperliquid account bound to the journal. Run it at
startup and on each subsequent adoption cycle. It uses restart reconciliation
before any snapshot and requires fresh, matching account evidence each time.
Failed reconciliation or an invalid snapshot raises before granting readiness.

A journal starts with a flat expectation. A future daemon can checkpoint
independently accounted exposure with `record_expected_exposure`. Compare
open orders by client ID, symbol, side, remaining size, price and reduce-only
flag, and positions by symbol and signed size. Orders without a real client
ID cannot match. A discrepancy latches a halt in SQLite that survives process
restart and prevents checkpoint replacement. Preserve a halted journal for
investigation.

The adoption cycle grants no signing or submission capability. Wiring it
into the daemon runner and connecting checkpoint writes to that runner's
accounting remain follow-up work.

### Rust journal core

`glitch-journal` is an offline library with a Rust-owned SQLite format. Use a
dedicated database path for each venue, network and account. Keep the adjacent
`.glitch-journal.lock` file in place, including between runs. Open only on
local storage that supports SQLite and exclusive file locks. Separate copies
of a database have separate locks, so the operator must still run one writer
per account. Existing Python databases are refused and preserved.

An adapter must validate order precision and risk before calling
`record_intent`. The journal issues an opaque, single-use `SendPermit` only
after SQLite commits the intent and its pending event with full synchronization.
Future submission APIs should consume the permit and send the exact order it
references. The permit borrows the journal, keeping its writer lock in place
through submission. A missing lookup leaves the client ID unresolved. On restart `recover` requests each outstanding client ID
before invoking a fresh snapshot callback, compares the returned binding and
normalized state with the caller's expected state, and commits a halt on
disagreement or missing snapshot evidence. While halted, the journal blocks
submission outcomes and reconciliation. Clearing a halt consumes an explicit
operator confirmation that matches the active halt and records a release
reason. The operator interface is responsible for authenticating the operator.
A caller must treat any recovery or
database error as a stop. A venue order still reported open blocks new intents.
The adapter is responsible for freshness and for translating venue-specific
statuses. A Polymarket match alone cannot be mapped to terminal fill evidence.

This library has no caller in a live execution path. Venue-specific adoption
policy, daily loss and baseline accounting, wallet configuration, and legacy
audit export remain in the Python path or await a Rust port.
