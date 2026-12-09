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

**Worked example (mock).** Copy the 48-candle hourly mock replay file into a
real archive root in a thought experiment. The file still carries its mock
marker and synthetic source identity. The real replay worker rejects it,
so the copy supplies zero eligible replay candles.

See the [hourly archive reference](../../data-feeds.md) and
[Lab snapshot modes](../../container-deploy.md).
