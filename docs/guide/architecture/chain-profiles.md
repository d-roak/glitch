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

## Offline access lists

For an unsigned type-2 call, pass the block-selected profile to
`glitch_mev::access_list::plan` with the guaranteed cold account accesses
and cold storage reads for each address. Derive those guarantees across all
paths, including early exits and reverts. Exclude touches that may already
be warm without the list and account for warmth rolled back by failed call
frames. The planner consumes the evidence supplied by the caller. A profile
without a base-fee market and type-2 transactions returns
`Reject::UnsupportedEnvelope`, matching the gas evaluator.

The gas schedule supplies the account and per-unit savings. Slot-priced
profiles consider each distinct slot. Page-priced profiles keep the lowest
observed key per page, including for keys above 64 bits. Keys with zero or
negative savings are omitted. Each address entry must pay for its intrinsic
address charge. For an already-warm address, the selected storage keys must
cover that full charge and still save gas.

Use the returned keys in the unsigned access list and pass one key count per
listed address to the gas evaluator, including zero for an address-only
entry. Use measurements from the matching call and warmth. The planner
estimates access costs. Target-chain simulation measures the complete
transaction, including intrinsic gas and the signed gas limit needed for
forwarded calls.

The fixtures cover two synthetic schedules. Real profiles await the owner's
chain selection. The EVM ledger, signing journal and unsigned shadow consumer
are outside this foundation and will need to carry the selected profile hash.
