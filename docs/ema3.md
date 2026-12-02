# EMA(3) offline verification

Run against a local Hyperliquid dataset produced by the existing [market data tools](data.md):

```bash
uv run glitch evaluate-ema3 --dataset datasets/btc-1m.json --as-of-ms 1767225600000
```

Choose a UTC minute boundary inside the archive at least 30 minutes after its start. At that boundary the command uses the 30 contiguous one-minute bars ending there, including the bar that closes exactly at the boundary. It validates the full archive using the existing dataset schema and coverage checks. Prices from earlier or later bars never contribute to the signal.

Seed the EMA with the first close in the selected window, then update it with `(previous EMA + close) / 2` at each subsequent close. The calculation uses 50 significant decimal digits with round-half-even. Compare each of the last two closes with its own EMA from this same window.

| Previous close | Final close | Signal |
| --- | --- | --- |
| At or below EMA | Above EMA | `long` |
| At or above EMA | Below EMA | `short` |
| Any other combination | | `none` |

This is a fixed research rule. It uses neither EMA(9) nor VWAP. The command prints both close/EMA pairs, the dataset's network and market, the window bounds, and `live_eligible=false`. The archive can be historical and those labels convey provenance only. A signal is a historical observation. The command reads the archive and writes JSON to stdout without account state, credentials, network requests, simulated fills, or orders.

## Live prerequisites

The operator must approve the execution network, allowed native market, per-entry and aggregate exposure ceilings, daily loss cap and accounting basis, take-profit and stop-loss geometry, and the start, halt, reconcile, and recovery procedures before live implementation. The strategy also needs a fresh closed-bar input and durable prevention of duplicate action after restart. Sandbox smoke testing requires separately authorized credentials.

For a future integration, [the native execution boundary](execution.md) already binds the account and network, validates an authoritative snapshot and checks risk before recording intent and sending an order. Unknown outcomes require client-ID reconciliation. Its current cancellation deadline is armed inside the GTC path only. An EMA(3) integration must require a confirmed bounded deadline before every order, including any IOC path it uses, and account for open positions separately from order cancellation. The offline evaluator does not call the signer, account reader, journal, or submission functions.
