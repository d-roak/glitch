---
title: "Configured EVM quoters"
description: "See which exact-input quotes and swap events the standalone sampler can read."
order: 190
---

# Configured EVM quoters

The operator sampler accepts a configured QuoterV2 exact-input ABI and
an optional compatible single-pool Swap event layout. Verify the chain,
contract allowlist and token order. It reads a block header once and pins
quotes and logs to that block hash. Source time is the block timestamp.

The sampler accepts up to eight increasing positive atomic input sizes
per side and eight venues. A sell supplies base input. A buy supplies
quote input and reports the amount of base received. When reading a
ladder, compare actual base quantities. The sampler preserves RPC
failures and reverts without interpolating between samples.

Configured fee pips are a call argument. Output amounts reflect the
simulation, with itemized fees unavailable. Quoter gas units times the
block base fee estimate only the base-fee component. Optional swap logs
give pool token deltas in log order, with execution costs unavailable.

The sampler writes a one-shot report to stdout. Markets continues to
use fixtures for pAMMs.

[Sampler settings](../../data-feeds.md#collect-a-configured-pamm-snapshot) · [Wire and cost details](../../data-feeds/evm.md)
