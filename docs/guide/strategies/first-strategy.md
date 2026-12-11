---
title: First strategy
description: Change the hourly momentum lookback and track both attempts in Backtests.
order: 3
---

# First strategy

Start with the **Hourly momentum** draft and completed mock trial from the
[quickstart](../quickstart.md). The template goes long when the current close
is higher than the preceding close and stays flat otherwise.

1. Open **Code** and select **Open editor**. In `signal`, insert `lookback_hours = 2` just before the
   `for` loop. Replace the `rising` line with this line at the same indentation.

   ```python
   rising = i >= lookback_hours and candle.close > candles[i - lookback_hours].close
   ```

2. Click **Save as new version**. In **Backtests**, use the same mock feed,
   UTC range, fee, and JSON parameters as before. Click **Run backtest**.
3. Open both trials from the run history. Verify **Provenance** shows different
   strategy hashes and the same data hash. Compare **Trades** and **Fills**.
   The results can coincide even when individual signals differ.

For hourly closes of 100, 103, and 102, the first version is flat at the third
close because 102 is below 103. The revised version signals long because 102
is above 100. The first two candles have too little history for the two-hour
comparison.

Call the number of recorded attempts **N**. In a fresh mock ledger with no
other submissions, the first run records trial **#1** and this rerun records
**#2**, so N grows from 1 to 2. Saving source alone adds no attempt. Submitting
a backtest that is accepted adds one attempt, even if it later fails or is
cancelled. Trial numbers are shared across drafts, so an existing ledger may
show higher numbers. A mock rerun is a comparison on the same inputs and
provides no independent evidence of strategy performance.
