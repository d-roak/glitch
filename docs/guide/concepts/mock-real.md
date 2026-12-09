---
title: Mock and real mode
description: Identify the origin of the data a service is serving before interpreting its output.
order: 20
---

# Mock and real mode

[Mock mode](../glossary.md) serves generated data for supported mock paths.
Use it to check interfaces and paper accounting. Real mode uses configured
sources or supplied artifacts. Check coverage and provenance before making an
evidence claim.

**Worked example (mock).** The archive loader fixture contains four hourly
candles. Loading it as a real archive fails because it carries a mock
marker. Removing the marker still fails the source identity check.
The copied file supplies zero eligible replay candles.

See the [archive loader fixture](../../../python/tests/feeds_backtest_test.py) and
[Lab snapshot modes](../../container-deploy.md).
