# BTC EMA(9) / UTC-session VWAP paper study

Run the study from a public Hyperliquid cache covering the latest ten completed
UTC days. The window ends at today's 00:00 UTC, exclusive. The cache must have
all 4,800 three-minute bars and 240 hourly funding records. Collect early in
the UTC day so the oldest bars are still within the venue's rolling candle
history limit. An incomplete cache is rejected.

```sh
# Set START_MS and END_MS to the corresponding UTC midnights in epoch milliseconds.
mkdir -p datasets reports
uv run glitch fetch-dataset --coin BTC --interval 3m \
  --start-ms "$START_MS" --end-ms "$END_MS" --output datasets/btc-3m.json
uv run glitch research-ema-vwap --dataset datasets/btc-3m.json --output reports/btc-ema-vwap
uv run glitch research-ema-vwap --output reports/btc-ema-vwap --replay
```

The study and replay are offline. Use a new output directory for each run and
retain the entire directory. It contains the dataset snapshot, declaration
with dataset and source hashes, development ledger and final report. Replay
uses the saved window and checks every artifact against recomputation.

EMA uses candle closes, is seeded with the first close, and has a nine-bar
warm-up. VWAP uses volume-weighted candle typical price (HLC3) and resets at
each UTC midnight. The sign of EMA minus VWAP sets the direction at candle
close. A direction change executes at the next covered open, closing any old
side before opening the new side. An exact tie signals flat. A bracket exit
stays flat until the direction changes.

The UTC splits are 6 days training, 2 validation and 2 holdout. Each split
starts with 1,000 USDC in cash and exits at its final covered open. Indicator
state carries forward causally. The frozen TP/SL pairs in basis points are
30/20, 50/25, 75/35 and 100/50. The top two by training net return advance,
and the better validation result selects the single holdout pair. Grid order
breaks ties. The selection can be negative and is saved before the holdout runs.

Each entry uses at most 25% of current equity including entry fees, with lot
rounding and a 10 USDC minimum. Each fill pays an assumed 4.5 bps fee and 2 bps
adverse slippage. Brackets are measured from the slipped entry. A gap through
the stop uses the opening price and a gap through the target uses the target
price before costs. The stop takes priority if both levels are touched inside
a bar. Intrabar funding is modeled before bracket fills, with the candle open
as a settlement-mark proxy. OHLC cannot resolve the sequence of touches or
establish executable depth. The report's drawdown samples candle closes.

The study reports historical paper results. It has no signer, account access
or order submission and always records `live_eligible=false`.
