---
title: "Source terms and consent"
description: "Review the source terms and record the required dataset acceptance in Add feed."
order: 80
---

# Source terms and consent

For a Binance Spot or USD-M connector, open **Dataset terms** in **Add
feed** and review the linked terms and notice. Select **I accept the terms
for these feeds** before creating them. The service requires the current
`terms_acceptance` value declared by the connector schema and stores that
version with the managed feed. Mock mode exercises the consent UI without
sending a Binance request.

Binance live WebSocket collection is separate: the owner accepted Binance's
Terms of Use for public market streams on 2026-12-10, recorded as
`terms = "binance-terms-of-use-v1"` in the live-source configuration. See
[Stream live market data](feeds.md#stream-live-market-data).

Use the source-specific references for direct collection. The dashboard
acceptance field belongs to managed feed creation.

- [Binance archive terms and collection limits](../../data-feeds.md#binance-usd-m-futures-archives)
- [Coinbase backfill source and terms](../../data-feeds/coinbase.md)
- [Hyperliquid public history source and terms](../../data-feeds/hyperliquid.md)
- [Polymarket archive source, licence and retrieval metadata](../../polymarket-archive.md#manifest)

Honor access restrictions and stop when the collector reports an access
block. Keep terms and provenance with the dataset when preparing research
inputs.
