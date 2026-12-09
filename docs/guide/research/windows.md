---
title: Validation windows and sealed holdouts
description: Separate strategy development from the owner-controlled holdout and keep a permanent record of access.
order: 3
---

Freeze data identities and ranges before evaluation. In the current gate a 400-bar declaration assigns 280 bars to development and the final 120 to the holdout. Both archives warm up independently. Trades cannot cross the split.

- **Development** is where you design and test the rule. The gate evaluates that fixed rule in six chronological test blocks with expanding training coverage and no refitting. Purging removes training labels whose intervals overlap test labels. An embargo excludes nearby training labels after the test interval.
- **Holdout** is the final reserved window. Keep it outside development and tuning. Use a stable source identity across snapshots and the same inspection ledger across studies. Only the owner can authorize unsealing an exact sealed window. The gate records the read before opening the archive. A read consumes the window even if evaluation subsequently fails.
- **Proposer cutoff** is the documented knowledge cutoff of the exact model that proposed the idea. If the holdout or any walk-forward evaluation window begins strictly before it, the verdict is `CONTAMINATED` and usable only as exploratory evidence. Walk-forward starts use the earliest label input timestamp in the window, including delayed-replay lookback.

The [initial screen](../../experiments/initial-screen.md#holdout-results) used a different, 60% / 20% / 20% split. The BTC rule was selected on validation return, then returned −2.55% net on seven simulated holdout round trips. Its [reproduction record](../../experiments/initial-screen.md#reproduction) marks the holdout as already inspected. Keep that evidence for accounting checks and use fresh data for a new unseen evaluation.

See the [inspection implementation](../../../crates/glitch-lab/src/evidence/inspection.rs) and [gate archive contract](../../../crates/glitch-lab/README.md#paper-validation-gates) for access and input details.

For delayed order flow, prepare held-out features against the full frozen receipt schedule. Integrated OFI fits separately inside each purged training fold. Keep unavailable test slots and failed fits keyed to their original decision indices for later scoring and ledger records. [Delayed order-flow fold preparation](../../delayed-order-flow.md#prepare-held-out-features).

For tick lead–lag placebos, freeze the windows, follower permutations, lag grid, and optional across-bin summary together. Keep the two clock reports separate and withhold the grid maximum when any lag lacks a bin score. [Aggregate contrast across complete bins](../../hayashi-yoshida.md#aggregate-contrast-across-complete-bins).

Use the [exhaustive permutation rank](../../hayashi-yoshida.md#exhaustive-permutation-rank) to compare the observed grid maximum with every declared follower order. The upper-tail count requires a measured maximum for every order on that clock.

For synthetic UTC-hour drift, split on the closed interval from hour start
through return availability. Refit the hour means for every fold and
record both signs in the ledger, including untestable variants. See the
[synthetic UTC-hour fixture contract](../../intraday-drift.md#synthetic-utc-hour-walk-forward).
