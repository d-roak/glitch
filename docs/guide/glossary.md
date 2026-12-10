---
title: Glossary
description: Canonical terms for market data, paper runs, and research evidence in glitch.
order: 30
---

# Glossary

| Term | Meaning |
| --- | --- |
| [Feed](concepts/feed-archive-dataset.md) | A declaration of what to collect, including the source, instrument and data type. |
| [Archive](concepts/feed-archive-dataset.md) | Stored records from collection or fixture generation, with provenance and coverage. |
| [Dataset](concepts/feed-archive-dataset.md) | An identified collection of records of one type for a feed. A run can select a window of a dataset from the archive and record the exact input hash. |
| [Mock mode](concepts/mock-real.md) | A mode that uses synthetic fixtures for the documented mock paths. |
| [Real mode](concepts/mock-real.md) | A mode that uses configured sources or supplied artifacts. Coverage and evidence still need verification. |
| [Venue](concepts/venues.md) | A market source with its own pricing mechanism. |
| [Order book](concepts/venues.md) | A central limit order book (`clob`) with bid and ask levels and available size. |
| [AMM](concepts/venues.md) | An automated market maker (`amm`) whose public pool state supports quotes at size. |
| [pAMM](concepts/venues.md) | A proprietary automated market maker (`pamm`) represented by sampled quotes without a public depth curve. |
| [Quote at size](concepts/venues.md) | A price for a specified side and quantity, with its source time and cost assumptions. |
| [Strategy](concepts/strategies.md) | Versioned decision logic that turns inputs into a signal or target. |
| [Backtest](concepts/backtests-trials.md) | A historical replay of a strategy using a paper fill model. |
| [Trial](concepts/backtests-trials.md) | A recorded research attempt, whether it completes, fails, is cancelled or cannot run. |
| [N](concepts/backtests-trials.md) | The count of distinct attempts in the research record, including failed and abandoned attempts. |
| [Evidence status](concepts/evidence-statuses.md) | A label that describes the provenance or validation limits of a result. |
| [Point-in-time data](concepts/point-in-time.md) | Records eligible for use at the decision time under the applicable visibility rules. |
| [Look-ahead](concepts/point-in-time.md) | Use of information that was unavailable at the decision time. |
| [Paper](concepts/paper-live.md) | Simulation without submitting real orders. Paper-forward collects new observations under a frozen plan. |
| [Live](concepts/paper-live.md) | Execution with real orders and capital. |
| [Live eligibility](concepts/paper-live.md) | The research result flag for whether a run can advance to live execution. It stays `false`. |
| [Crypto](concepts/asset-classes.md) | The market data class for instruments such as BTC perpetuals. |
| [RWA](concepts/asset-classes.md) | The market data class for instruments on crypto venues that reference a real-world asset or index. |
| [Fee](concepts/fees-cost-stress.md) | A charge included in or applied to a modeled transaction. |
| [Slippage](concepts/fees-cost-stress.md) | A modeled execution cost attributable to a worse price than the reference price. |
| [Cost stress](concepts/fees-cost-stress.md) | Recomputing net results under higher modeled costs. |
