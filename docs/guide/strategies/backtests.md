---
title: Configure a backtest
description: Select an hourly archive, UTC window, fee and parameters for paper replay.
order: 50
---

# Configure a backtest

| Field | What to enter |
| --- | --- |
| Version | Select a saved hash from **Versions** before opening **Backtests**. |
| Asset class | Filter the hourly feed list. |
| Hourly candle feed | Select an archive. Check **Available UTC ranges** for contiguous coverage. |
| Start / End (UTC) | Whole hours within one covered range. Start is inclusive, end exclusive. Use 2–512 hours and an end no later than now. |
| Fee (basis points) | Enter a value from 0 inclusive to 10,000 exclusive. One basis point is 0.01% of fill notional. |
| Parameters (JSON) | Enter an object such as `{}`, or `null`. The server caps serialized parameters at 4,096 bytes. |

For a worked input, 00:00 through 06:00 UTC on a covered past date selects six candles. A fee of 4.5 basis points on a fill of 2,500 costs 1.125 in quote currency.

The dashboard starts with 10,000 cash, uses 25% exposure, a minimum notional of 10, five size decimals and zero modeled slippage. Funding uses the containing candle's open as a price proxy. Funding at an open settles before fills there. Mock mode supplies a mock archive, defaults to 4.5 basis points and uses zero funding rates. Mock results demonstrate the workflow.

Select **Run backtest** to record a trial. Failed and cancelled trials remain in the history and in the trial count. [Read the result](results.md) when processing ends.
