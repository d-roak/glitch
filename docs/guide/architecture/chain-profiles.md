---
title: EVM chain profiles
description: Validate one chain's rules for the block a paper or shadow decision prices.
order: 8
---

# EVM chain profiles

`glitch-chain` validates chain configuration offline. Pass the contents of one
TOML file per chain from `config/chains/` to `ChainCatalog::from_toml`, then use
`catalog.at(chain_id, block)` to obtain the validated profile for the block
being priced. Read its settings through `profile.rules()` and copy
`profile.hash()` into the corresponding evidence record when that consumer
is implemented.

Each document declares its `chain_id` and one or more `[[profiles]]`. Each
profile declares inclusive `valid_from_block` and `valid_through_block`
bounds. Gaps are allowed and lookups within them fail. A duplicate chain
document, overlapping bounds, or any invalid window fails the catalog load.
Append a new window for a fork and retain the original documents with the
evidence they produced.

Each window supplies citations for identity (chain and block bounds), timing,
reorg, gas billing, fee market, transaction types, ordering, mempool, gas
schedule, limits, reserve and node state lookback. Use a quoted calendar date
in YYYY-MM-DD format and an HTTPS URL with a DNS-style host and no userinfo or
custom port. Loading checks the citation format offline. Profile authors
verify the cited constants against chain documentation and client source,
including fork activation and node-specific lookback. Amounts in wei are
quoted unsigned decimal integers and must fit in `u128`.

Hashes are SHA-256 over compact JSON of the chain ID and normalized window,
with a `glitch-chain-profile-v1` schema identifier. Transaction types and
citations are treated as sets. Ordering mechanisms and builder endpoint
order are retained. The digest includes the citations and both bounds.
Appending a separate window leaves preceding digests intact.

The gas schedule computes signed access-list savings per account and per
cold storage unit. The storage unit identifies a slot or page. A positive
per-unit saving does not establish a saving for an entire transaction.

The fixtures cover two synthetic schedules. Real profiles await the owner's
chain selection. The EVM ledger, signing journal and unsigned shadow consumer
are outside this foundation and will need to carry the selected profile hash.
