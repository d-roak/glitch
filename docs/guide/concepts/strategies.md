---
title: Strategies
description: See what a strategy decides and how a version is tied to a replay.
order: 40
---

# Strategies

A [strategy](../glossary.md) is decision logic. In the hourly adapter the
strategy runs in a sandbox and supplies a target. The backtest engine handles
fill timing and accounting. The run records the strategy source hash, so
editing a draft leaves earlier run provenance intact.

**Worked example (synthetic).** In the hourly breakout fixture, the strategy
sees a completed candle with a close of 102 against earlier highs of 101.
The engine models entry at the next open of 100, at hour 25 in the fixture.
The example checks the separation between the strategy decision and the fill.

See the [strategy sandbox](../../strategy-sandbox.md) and
[hourly replay fixture](../../../python/tests/hourly_replay_test.py).
