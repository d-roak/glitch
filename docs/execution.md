# Execution

The execution adapter uses Hyperliquid Python SDK 0.22.0. It has offline regression coverage, including actual SDK signing with a public test scalar and an intercepted HTTP boundary. No funded exchange submission is part of verification. The repository does not yet provide an automatic live strategy runner or an authoritative account snapshot loader.

## Submission contract

`create_exchange(network=..., account_address=..., timeout_seconds=10)` reads `HYPERLIQUID_PRIVATE_KEY` from the environment. The account address is the trading account, not the approved API wallet address. Network must be `testnet` or `mainnet`; timeouts must be positive and at most 30 seconds. The wrapper omits the wallet from its representation and suppresses the SDK's signed-payload debug logging. Never paste an API-wallet key into chat, source code or a shell command. Revoke any exposed key before replacing it.

`OrderJournal(path, network=..., account_address=...)` persists its network/account binding and takes an exclusive file lock. Use one dedicated journal path and one API wallet per trading account. Opening the file for another account/network, or opening it twice concurrently, fails. Different paths cannot coordinate the same account; the operator must enforce the single-runner rule. Legacy unbound journals are refused and must be preserved for manual reconciliation.

`submit_limit_order(exchange, journal, order, now=..., live=True, risk=..., time_in_force="Ioc")` checks risk and binding, converts the ID to the SDK's `Cloid`, and exercises actual SDK wire conversion before recording an intent. Conversion errors therefore do not create ambiguous exchange outcomes. `now` and the quote/account timestamps must come from the operator's synchronized clock; a caller-supplied snapshot is not proof of exchange state.

IOC is the default: any unfilled remainder cancels immediately. Explicit `Gtc` first requires the exchange to confirm a 30-second scheduled cancellation deadline. Failure to confirm prevents submission. This deadline cancels all open orders on that account, including orders from another process. It does not close filled positions. Native perpetuals are the only supported instruments.

The intent is committed before transmission. A valid single-order response returns `Submission.outcome` as `filled` or `resting`. The parser validates nested result shape, order ID, filled amount and price against the intent. An explicit rejection raises `OrderRejected`; malformed responses and transport failures raise `SubmissionError` and leave the intent unknown. Exchange-provided error text is not echoed. [Exchange response formats](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/exchange-endpoint).

## Reconciliation

Pending, accepted and unknown intents block further orders that increase exposure. A valid exchange-enforced reduce-only exit remains available. An accepted order still needs reconciliation because even an immediate fill changes account exposure.

`journal.reconcile(info, client_id, now=...)` makes a read-only `query_order_by_cloid` call using the journal's bound account. The `Info` object's endpoint must match the journal network. The reply must match the persisted coin, side, client ID, price, original quantity and reduce-only flag. Unknown IDs, unsupported statuses and failed requests leave the intent unresolved. An unknown ID is not permission to resend.

After a recognized exchange status clears the intent, fetch a fresh account snapshot with a timestamp later than reconciliation before increasing exposure. Include all open orders and positions, fees and funding in the account state. A reconciled `open` order still exists at the exchange and must count toward exposure. [Order status API](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/info-endpoint).

The journal tracks submission uncertainty; it is not a position ledger. Never clear records manually to bypass a failed reconciliation. Keep the database and lock file together, and close the journal when the operator process exits.

## Remaining operating requirements

Before an explicitly authorized funded test, implement and validate the exchange account snapshot loader, reconciliation on restart, clock checks and a controlled operator flow. Verify account/API-wallet approval and permissions without exposing the credential. Record fill-level fees, funding, slippage and final reconciled positions. A passing offline test suite does not establish that live trading is ready or that a strategy has positive expectancy.

Hyperliquid's `scheduleCancel` requires at least 5 seconds of lead time and allows at most 10 triggered deadlines per UTC day. Continuous GTC operation would need a monitored refresh loop, which this adapter does not provide. [Cancellation deadline](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/exchange-endpoint#schedule-cancel-dead-mans-switch).
