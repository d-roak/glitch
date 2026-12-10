---
title: Add a venue
description: Model a crypto venue's market data while preserving its identities and units.
order: 8
---

# Add a venue

- [ ] Open a research or market-data issue. Record the venue and instrument
  identity, market type, quote currency, and source. For binary contracts
  record the condition, outcome tokens, and exact payoff and settlement rules.
- [ ] Validate native ticks, lots, timestamps, and fee inputs. Declare which
  observations are available and how stale or missing data is reported.
- [ ] Implement the read path using the [connector checklist](add-connector.md).
  Add feed metadata and, if the dashboard should display the venue, test its
  catalog and route separately. The [market catalog](../../../crates/glitch-feeds/src/markets.rs)
  distinguishes instrument type from native quote currency and advertises
  archive coverage separately from quote providers.
- [ ] Exercise the read path with mock data and keep live eligibility false.
  A market-data addition leaves the
  [execution and collateral boundaries](../../../AGENTS.md#trading-invariants)
  in place.
