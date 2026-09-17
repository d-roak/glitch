# Internet strategy research

This series starts from published rules and names the changes needed for Hyperliquid. Ideas are declared before their evaluation. Rejected and unavailable comparisons stay in the denominator. Repeated replay or an accounting-only rerun does not count as a new strategy.

## Completed comparisons

| Study | Intended comparisons | Outcome |
| --- | ---: | --- |
| [Published price rules](replication-001.md) | 42 | 36 rejected; 3 missing hourly SP500 inputs; 3 inactive source-bar histories |
| [HYPE funding carry](carry-001.md) | 1 | Rejected: 4 of 5 stressed blocks positive |
| [BTC/ETH funding carry](unit-carry-001.md) | 2 | Both rejected: 2 of 5 stressed blocks positive |
| [SOL funding carry](unit-sol-001.md) | 1 | Rejected: full-period stress loss and 0 of 5 positive stressed blocks |
| [Daily BTC/ETH/SOL IBS reversal](ibs-001.md) | 1 | Rejected: base -18.40%, stress -36.82%; all blocks negative |

These 47 comparisons are additional to the repository's earlier technical-strategy and relative-value screens. They are not 47 independent statistical tests: assets and histories overlap. All 41 completed comparisons were rejected; 6 were untestable. No passing strategy or consistent future return has been established by these studies.

The later [public-tick diagnostic](ticks-001.md) adds 8 market comparisons under a different evidence standard: quote markouts, not account returns. Its fixed delayed queue-imbalance rule completed 640 observations. Every market's mean was negative after the 9-bps round-trip stress. The report preserves the two acquisition gaps and the empty third time bin; it establishes no passing strategy.

## Sources and selection remarks

- The price-rule batch includes source-backed RSI, Bollinger squeeze, session and short-interval reversal rules. [Its protocol](../replication.md) links each original source and distinguishes daily-equity rules from our hourly perpetual adaptations.
- [The session paper](https://www.mdpi.com/1911-8074/19/9/692) searches 300 configurations and does not establish statistically significant superiority after adjustment. Its illustrative fee analysis omits slippage and funding. Our saved ledger retains the local failures.
- [The IBS paper](https://arxiv.org/html/2306.12434) searches ETF baskets, uses same-close signals/fills in its headline tests and excludes commissions, though it includes assumed borrowing costs. Its next-open results are weaker. Our fixed three-crypto basket and later execution are material adaptations.
- [Noon's HYPE assessment](https://forum.noon.capital/t/risk-assessment-basis-trading/101) publishes sizing and margin guardrails but not its complete synchronized execution algorithm. Our unconditional hold tests the carry mechanism, not its full strategy.
- [Neutral Trade](https://docs.neutral.trade/for-capital-allocators/market-neutral/hyperliquid-funding-arb) describes automatic rebalancing, funding-based adjustments and an HLP allocation. Those policies are absent from our fixed-hold studies. Neither their claims nor our failures establish the other's performance.

## Ideas not passed off as tested

[Funding-aware market making](https://arxiv.org/html/2605.06405) needs historical L2 books and crossed trades to calibrate its fill model. Its execution model still omits queue position, cancellation behavior and adverse selection conditional on fills. Its reported win rate compares simulation seeds against a benchmark; it is not a profitable-trade fraction. Many seeds reuse one historical window. Our hourly candles cannot reproduce this evidence, so no market-making return is claimed.

[Weekly cross-sectional crypto momentum](https://www.nber.org/system/files/working_papers/w25882/w25882.pdf) uses a broader universe and quintile portfolios. Three cached coins cannot reproduce those portfolios, and 200 days supplies fewer than 30 independent weekly outcomes. Replacing its universe, weighting and evidence requirement to obtain a pass would change the experiment materially.

For RWA perpetuals, current growth-mode discounts do not prove which fees applied throughout a historical window. The saved metadata lacks activation times for the relevant markets. Issue 28 tracks dated fee-history evidence; no historical discount was invented to rescue a failed result.

## Evidence limits

Repeatedly searching until a backtest passes increases false-positive risk. A future historical pass in this series is a research lead, not untouched validation or permission to trade. Require separately frozen prospective evidence before calling returns consistent.

The carry runs used 18 public Hyperliquid requests in total: 15 for HYPE, 2 for BTC/ETH and 1 for SOL. The 42 price-rule comparisons used cached data only. Shared weighted pacing and first-429 stopping remained active. No wallet was read and no order was placed by these research commands.

The IBS comparison also used cached data only. Final code verification passed 896 tests, strict typing, lint/format checks and both package builds. Dependency audit reported no known advisories; the local project itself is not a PyPI package and is excluded from that advisory lookup. Exact replay passed for every completed study under its recorded source version. No continuous collector is running.
