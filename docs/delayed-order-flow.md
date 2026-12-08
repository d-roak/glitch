# Delayed order-flow features

The Rust feature API in `glitch_data::tick::order_flow` works on a single market's
typed snapshots and trades. It is an offline input to a future probability
challenger. The study prior is no out-of-sample score gain, motivated by
[OpenMarket's BTC 15-minute result](https://arxiv.org/abs/2607.26245).

- Book updates contribute the current queue size when price improves, the
  change in size when price stays equal, and the negative previous queue size
  when price worsens. Subtract ask flow from bid flow. These branches follow
  [Cont, Kukanov and Stoikov, §2.1](https://arxiv.org/pdf/1011.6402). Apply the
  rule separately at each rank. On strict price changes the previous queue is
  the one removed. This follows the indicator equation in §2.1 where the
  later paper's displayed branches use current size for that removal.
- Divide each rank's sum by the mean of both sides' sizes across the selected
  ranks and in-window updates. This extends
  [Cont, Cucuringu and Zhang, §2.1, equations 2–3](https://arxiv.org/pdf/2112.13213)
  to one BBO rank or five fast-book ranks. Finite-frequency snapshots omit
  intervening changes, so both results carry the `approximate` flag.
- [Cont, Kukanov and Stoikov, §4.1](https://arxiv.org/pdf/1011.6402) define trade
  imbalance as buyer-initiated volume minus seller-initiated volume. The
  study adaptation divides that difference by total classified volume. Use
  only the declared Hyperliquid side (`B` or `A`). Count other sides
  separately and treat zero classified volume as an unavailable ratio.

For decision time `t`, delay `d` and width `w`, the receipt window is
`(t - d - w, t - d]`. Require `d >= 1000 ms + measured latency`. The last
quote at or before the left boundary seeds the first transition. Its size
does not enter mean depth. Prices, sizes, sums and ratio terms use exact
`BigDecimal` arithmetic. The API returns ratios as numerator and denominator,
so repeating quotients need no rounding. This slice uses no floating-point
values.

A recording adapter must validate symbol, channel, receipt-clock coverage and
source freshness, split at gaps or incomplete books, and deduplicate trades
before using these functions. Preserve recorder order for equal book receipt
times. Trade aggregation within the window is order independent. The existing
Hyperliquid frame validator rejects unknown sides at ingest, while the feature
API counts unknown sides if provided by a future source adapter.

Remaining study work includes archived-tick adaptation, past-only integrated
OFI PCA, a frozen declaration and trial ledger, and prospective comparison
against the no-signal and top-of-book controls using purged validation and
blocked permutation. Treat inspected ticks as exploratory and any Hyperliquid
price labels as settlement proxies. The Polymarket adapter needs ground-truth
signed fills and an archive.
