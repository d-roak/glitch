# BTC EMA(9) / UTC VWAP decision replay

Replay one recorded decision with a dedicated local SQLite journal.

```sh
cargo run --locked --offline -p glitch-cli -- replay-btc-ema-vwap \
  --record decision.json --journal btc-replay.sqlite3
```

The JSON input requires `market: "BTC"`, a recorded `decision_ms`, a
`snapshot` and `candles`. All times are Unix milliseconds and financial
values are decimal strings.

| Object | Required fields |
| --- | --- |
| Snapshot | `observed_ms`, `positions: []`, `open_orders: []`, `equity`, `available`, `entry_limit`, `baseline` |
| Baseline | `utc_day` as days since the epoch, `opening_equity`, signed `net_transfers` (deposits positive), `transfers_through_ms` equal to `observed_ms` |
| Each 3-minute candle | `start_ms`, `high`, `low`, `close`, `volume` |

Supply contiguous candles from the previous midnight through the latest
completed bar. At midnight the latest bar belongs to the session that just
ended. The flat account snapshot has to be in the decision's UTC day and
within five seconds of the recorded decision time. These checks are relative
to the recording clock, and the inputs are operator-supplied evidence.

A direction change with a non-flat target can produce an entry proposal at
the recorded limit. The calculation uses at most 10% of available capital
in limit notional, rounds down to BTC's five size decimals and requires a
10 USDC minimum. The paired reduce-only trigger levels assume a full fill at
that limit. The 0.45% target and 0.30% stop are theoretical prices without
venue rounding. Replay models neither fill costs nor performance.

Daily P&L is current equity less UTC opening equity and net transfers. A
loss of at least 5% of opening equity latches the journal. Invalid or stale
input, non-flat state and missing reconciliation evidence also latch it.
The next run returns the recorded halt before reading the decision file.
Successful replay emits a report only, so repeating it can reproduce the
same proposal without creating a send permit.

The paper study in #39 starts its EMA at the beginning of a longer data
window and evaluates at the next open with simulated fees, slippage and
funding. This replay seeds EMA from the previous midnight. Its regression
extends the committed #39 midnight vector with an earlier flat warm-up,
which leaves the expected EMA and direction at the midnight crossing
unchanged. The next-session result is EMA 105.2, VWAP 110, short. The
committed comparison covers signal math. A venue recording, native trigger
payloads, verified client-ID reconciliation and position lifecycle are
follow-up work. Live eligibility is always false.
