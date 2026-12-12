---
title: Quickstart
description: Run a paper backtest with mock data in the dashboard or from a terminal.
order: 2
---

# Quickstart

Allow about five minutes for a first run once dependencies or containers are
ready. A cold build takes additional time.

```sh
git clone --depth 1 https://github.com/glitch-trading/glitch-core.git
cd glitch
```

## Dashboard

Use the [Compose deployment](../container-deploy.md#deploy-through-a-private-https-proxy)
with an existing private HTTPS proxy, feeds in **mock** mode, and the
**strategy-runner** service. The standalone feeds dashboard can display data.
Completing a dashboard backtest requires the isolated runner.

1. Open **Strategies**, enter a name under **New strategy**, choose the **Hourly
   momentum** template, and click **Create and open editor**. Close the editor
   window to return to the strategy.
2. Open **Backtests** and check for the **MOCK** badge. Under **Hourly candle
   feed**, choose `hl-btc-1h`. If it is missing, let the initial mock archive
   sync publish coverage and reload the page.
3. Keep the prefilled UTC range, the **4.5** basis-point fee, and **{}** in
   **Parameters (JSON)**. Record these inputs if you plan to do the tutorial.
   The end of the range is exclusive. Click **Run backtest**.
4. Wait for **done**. Read **Trades** for completed round trips, **Fills** for
   simulated executions, and **Equity** and **Drawdown** for how the paper
   account changed. The 48-hour default on a ready archive produces 49 equity
   points, including starting equity. Mock replay assumes zero funding.

## Terminal

With Python 3.12–3.14, `uv`, and the repository's [pinned Rust toolchain](../rust.md),
run this offline replay over four mock hourly candles. It uses a fixed signal
vector so the entry, exit, and fees can be checked by hand.

```sh
uv run --locked --no-dev --package glitch python - <<'PY'
import json
from decimal import Decimal
from glitch.engine import replay_hourly

hour = 3_600_000
candles = [(i * hour, "100", "101", "99", "100") for i in range(4)]
result = json.loads(replay_hourly(
    candles, [], [0, 1, 0, 0],
    initial_cash="100", exposure="0.25", min_notional="10",
    size_decimals=2, fee_bps="10", slippage_bps="0", credit_funding=True,
))
for fill in result["fills"]:
    print(fill["time_ms"] // hour, Decimal(fill["fee"]).normalize())
print(Decimal(result["equity"][-1]).normalize(), result["live_eligible"])
PY
```

```text
2 0.024
3 0.024
99.952 False
```

The long signal from the second candle takes effect at the next open, hour 2.
The flat signal closes the position at hour 3. Prices stay at 100 at both
opens, so two fees of 0.024 account for the difference between 100 and 99.952.
This terminal example uses its own in-memory inputs and creates no dashboard
trial.

Both runs demonstrate paper replay on synthetic inputs. They provide no
evidence of real-world profitability or live eligibility.

[Change one strategy input next](strategies/first-strategy.md).
