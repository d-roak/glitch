---
title: "Add a connector or venue"
description: "Check source rules, validation, provenance, and user-facing coverage before extending data support."
order: 90
---

# Add a connector or venue

- [ ] Define the dataset, native instrument and units. For a pool, identify
  the chain, contract, token addresses, decimals and token order.
- [ ] Review source terms, permitted use, access restrictions, publication
  cadence and retention. Add a versioned acceptance notice where required.
- [ ] Set bounded read-only requests, deadlines, response caps, pacing and
  stop conditions. Use fixtures to exercise wire formats offline.
- [ ] For managed backfill, connect the
  [connector schema](../../../crates/glitch-feeds/src/user_feeds.rs) to its
  fetcher and coverage rules. Specify what a complete unit means. Preserve
  source identity, hashes, rejected units and timestamps needed for replay.
- [ ] For Markets, wire the [catalog and routes](../../../crates/glitch-feeds/src/markets.rs)
  and the [dashboard contract](../../../web/src/markets/api.ts). Declare
  supported views, the source clock and freshness, size units and fees.
- [ ] Test malformed and regressed input, missing data, restart behavior,
  rate limits and coverage gaps. For quotes, test fee handling, insufficient
  liquidity, rounding and the supported sampling window.
- [ ] Document what users can see, what works only in mock mode and any
  missing costs or coverage. Keep the research boundary paper-only.
