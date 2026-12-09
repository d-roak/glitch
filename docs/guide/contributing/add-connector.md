---
title: Add a connector
description: Validate, collect, and archive public data through a bounded connector.
order: 7
---

# Add a connector

- [ ] Check whether [generic REST candles](../../data-feeds/mock.md) cover the
  response shape. Otherwise add provider-specific transport and validation
  near the other [public collectors](../../../crates/glitch-collect/src/).
- [ ] Define source identity, timestamp and interval semantics, precision,
  pagination, and request budgets. Preserve provider-format evidence and
  publish coverage for validated rows. Keep public collection independent of
  signing and credentials.
- [ ] For dashboard feeds, wire the settings and endpoint sample through
  [user feeds](../../../crates/glitch-feeds/src/user_feeds.rs). Use
  [the feed registry](../../../config/data-feeds.toml) for built-in feeds.
- [ ] Mock transport and exercise the real parser. Test malformed rows,
  stale or missing data, rate limits, and incomplete coverage. Verify that
  **Test endpoint** leaves the queue and archive untouched.
