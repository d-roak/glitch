# Offline engine contract

`glitch_engine::contract` defines the Rust interface for #139. A study binds an engine ID, costs, terminal policy, reconciliation tolerance and an explicit nullable seed. An adapter supplies its concrete point-in-time feed and bound strategy pipeline through the trait's associated types. New engine IDs require an ADR. The interface serves offline research only.

## Time and feed evidence

Every event has UTC millisecond source, receipt, decision and effective timestamps, in that order. The ledger lists events in effective order and preserves adapter order at ties. A candle adapter uses the completed bar's end for the decision and the feed's next covered open for the fill. Its terminal policy applies boundary funding and permits liquidation at the last covered open without opening new exposure. A binary book walk starts with a decision at receipt time and fills 50 ms later. Execution levels must be available at the effective timestamp. Each book-walk fill references one executable price level, and the sum of fill quantities against that level cannot exceed its depth.

Adapters expose decision data through point-in-time views and record inspected windows in the research evidence ledger. The generic runner checks the returned ledger against the feed's execution evidence. Recording and verifying decision-window coverage, deriving costs from venue data and implementing the policy at the candle boundary belong to each adapter. Synthetic tests supply the feed and pipeline entirely in memory.

## Accounting and failure

Equity starts with the opening balance before ledger events. Closing marked equity minus opening equity must equal realized fill and settlement PnL, minus fees and signed funding paid, plus terminal unrealized PnL on censored positions. A funding receipt has a negative amount paid. Settlement PnL belongs to a settlement event. A settlement-source fill can record quantity and fees with zero realized PnL. An open position stays in the censored list. Gaps record unavailable intervals, and rejections retain their reasons.

The checked runner returns an error for insolvency, mixed regime tags, invalid timestamps, invalid execution evidence or reconciliation outside the declared tolerance. Callers must record errors as failed runs. Successful reports use canonical JSON and preserve decimal scales and signed zero in strings. Decoding validates the schema and ledger arithmetic. Rechecking execution evidence requires the original point-in-time feed.

## Equivalence

- Bitwise equivalence compares canonical report bytes from the same engine, spec and equivalent freshly initialized inputs. Use `check_conformance` for fixture-based adapter tests. For randomized algorithms, all randomness must come from the declared seed.
- Accounting equivalence compares the wrapped engine and the legacy function across their shared accounting outputs and failure cases. Assert this against the legacy goldens in the adapter work tracked by #141. Preserve frozen declarations and results.
