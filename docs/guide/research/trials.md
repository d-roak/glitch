---
title: Trial counting and multiple testing
description: Keep the full census of attempted comparisons and account for selection when evaluating the surviving ideas.
order: 4
---

Each new candidate, combination, parameter set, universe or separate performance replication adds to the research trial count (`N`). Keep rejected, unavailable, interrupted and abandoned attempts. Count each identity once across cohorts and preserve the original verdict. An exact reproduction for an accounting check supplies no new independent evidence.

The shared Lab ledger counts reserved attempts and recorded trial cells. The current gate reserves eight trials before it reads either archive, one candidate plus seven baseline rules. Its delayed replay is a control inside that reservation. A hypothesis that dies before a reservation or cell exists still counts in the file-backed journal. Reconcile both records at validation time. If the gate cannot reflect the true `N`, retain its verdict and block approval.

The [new-pair ledger](../../experiments/solana-new-pair-001-ledger.md) has 3 rules × 3 delays × 2 cost settings × 2 windows = 36 declared cells. All 36 were unavailable at preflight. There is no measured result to summarize, and the unavailable cells remain in the census.

As more rules are tried, the best observed score can rise by chance. Shared histories can make trial scores dependent, so the raw count is a ledger total. The gate uses this count for deflated Sharpe without a correlation discount.

The separate [multiple-testing report](../../multitest-report.md) expects every declared trial on the same chronological score grid and a common benchmark. It estimates how often the in-sample winner ranks poorly in held-out blocks, tests the best trial against the benchmark using a block bootstrap, and reports adjusted comparisons and false discovery rate flags. Missing scores make the report unavailable. Keep missing trials and their reasons. These diagnostics have no promotion effect.

The [one-minute volatility suite](../../volatility-benchmarks.md) declares its control and candidates in memory before scoring. It evaluates each candidate on the same input bars and retains each paired report even when no rows can be scored. Use the control scores and coverage from the same comparison when interpreting a candidate. The suite is exploratory and has no promotion effect.

The [same-close minute proxy replay](../../polymarket.md#chronological-minute-close-proxy-replay)
can retain each attempt in a new local directory. Its declaration is stored
before replay. The result preserves all cells, including unavailable rows,
or records why the input was rejected. An interrupted attempt keeps the
declaration. The offline command freezes the dataset reference and whole-file
checksum alongside the recipe before it reads the minute-close CSV. Keep the
original dataset for reproduction. Use a new directory for a retry and keep the
original attempt.

For a paired diagnostic, declare `fair_value.same_close_minute_proxy@2`.
On each 5m, 15m and 4h row, it scores the TWAP model, a point-price model
and a fixed 0.5 forecast against the same terminal-close proxy and strike.
Use rows with all three scores when comparing models. Rows with unavailable
volatility still retain the constant score and the recorded failure.
