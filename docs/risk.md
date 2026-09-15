# Risk and accounting

`check_order` validates Decimal inputs, client ID shape, native perpetual symbol, exchange lot and price precision, fresh quote/account snapshots, allowlisted assets, price deviation, daily loss, position limits and gross exposure. Gross and position checks include every non-reduce-only resting order in the adverse fill direction.

Reduce-only orders must oppose an existing position, stay within its size and cannot flip it. Valid exits remain available when an account is halted or over a limit. Risk data must come from current exchange account state; local accounting is for research and reconciliation checks only.

`Ledger` handles long, short, cover and flip fills with Decimal arithmetic, charges fees, rejects a conflicting duplicate fill and tracks realized P&L by UTC day. It expects chronological fills. The production runner must reconcile positions and fills with Hyperliquid before accepting a new order.
