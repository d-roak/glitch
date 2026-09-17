# Daily relative reversal

This study tests one fixed Internal Bar Strength (IBS) rule on BTC, ETH and SOL perpetuals. Each contract is USDC-collateralized. The algorithm ranks the three contracts; it does not trade a BTC/ETH exchange pair.

## Source and adaptation

[Pandey and Joshi's paper](https://arxiv.org/html/2306.12434) ranks country ETFs by where their daily close falls within the daily high–low range, then buys the lowest-ranked ETF and shorts the highest for one day. The source searches baskets, initially assumes same-close execution and omits commissions. Its next-open comparison is weaker. Reported source returns are not evidence of a Hyperliquid edge.

Our economic hypothesis is that relative buying and selling pressure reverses over the next day. This is an inference to test. The crypto basket, UTC sessions, delayed fills, sizing and transaction costs are our adaptations.

The basket and rules were recorded in GitHub issue 30 before evaluation. There is no threshold, basket or holding-period search. The history was already inspected for other strategies; results remain adaptive research, not untouched validation.

## Frozen rule

For each complete UTC day, calculate `(close - low) / (high - low)` for all three contracts. Buy the unique lowest value and short the unique highest. Stay flat if any daily range is zero or an extreme is tied. Partial source days do not produce a signal.

Enter at the next hourly open, 00:00 UTC, after the signal day finishes. Exit 24 hours later after that boundary's funding settlement. A separate execution-delay check shifts both fills to 01:00 UTC. Entries with an uncovered exit are omitted. Close and reopen at each daily boundary even if ranks repeat; every modeled daily pair pays four fills.

## Account and costs

Each full run or chronological block starts with 100 simulated USDC. At each entry, split realized cash equally into two separately collateralized sleeves. Each sleeve uses 50% entry exposure including its fee, equivalent to about 25% of total account capital per leg. Merge realized cash only after both exits. An intraday gain on one leg cannot rescue the other.

Quantities round down to the cached native lot precision. Skip both legs if either entry is below 10 USDC or their rounded entry notionals differ by more than 5% of the larger notional. Never simulate an accidental one-legged position. Equal-dollar exposure does not remove market, correlation or liquidation risk.

The existing next-open paper engine applies 4.5 bps fees and 2 bps adverse slippage per fill at base. Stress uses 9 bps fees and 10 bps slippage, discards positive funding receipts and retains funding payments. Funding uses actual cached rates with candle opens as historical oracle proxies. No historical order-book depth or atomic two-leg fills are assumed.

At roughly 25 USDC per leg, four unchanged-notional fills cost about 0.065 USDC at base and 0.19 USDC under stress, before funding. Exit notionals change with price, so actual modeled costs differ.

## Acceptance and reproduction

The unchanged directional research gate requires positive full-period base and stress returns, positive returns in at least 4 of 5 chronological blocks in both cost cases, drawdown no worse than 5%, at least 30 closed daily pairs and base net profit factor at least 1.2. The extra-hour delay must also remain profitable. A daily pair counts once, not once per leg. Blocks independently reset cash and require a complete prior signal day inside their own window.

```sh
uv run glitch research-ibs --data-root . --output reports/ibs-001
uv run glitch research-ibs --data-root . --output reports/ibs-001 --replay
```

The run reads the existing BTC/ETH/SOL 200-day hourly caches and native metadata. It makes no exchange requests, reads no wallet and cannot submit orders. It declares code and input hashes before computing returns. A new run requires a new directory; replay verifies immutable saved artifacts without rewriting them. Keep missing data and rejected outcomes in the research ledger.

Even a historical pass is only a lead. Live eligibility and demonstrated future consistency remain false until separate prospective and execution evidence exists.

## First result

[The first comparison](experiments/ibs-001.md) was rejected: -18.40% at base costs, -36.82% under stress and 0 of 5 positive chronological blocks in either cost case. Its 198 paired trades, cost breakdown and timing check are retained. The existing local `ibs-001` directory is immutable; use `--replay` rather than rerunning collection into it.
