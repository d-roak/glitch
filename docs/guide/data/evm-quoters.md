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

## Node-local execution fixtures

The `glitch_feeds::chain_stream` consumer is an in-process boundary for
paper and unsigned shadow development. It starts at the retained start of
the exact block already read by a caller's pinned snapshot. Replay validates
the anchor's continuity and suppresses its updates because those effects are
already in the snapshot.

Mutation payloads are buffered per transaction and emitted in record order
at completion. Across transactions, pure balance deltas can arrive in either
order. An inversion involving any other mutation invalidates the affected
pool until the caller installs a rebuild pinned to a completed block and
acknowledges that exact block. Apply pool invalidations before using speculative
updates. Tracked sender completions include reverted transactions and carry
their canonical transaction index so a lane consumer can retain the latest
state by block and transaction position. Exact account and slot matches are
checked before decoding storage payloads.

A sequence gap, malformed lifecycle, capacity exhaustion, payload loss or
disconnect closes readiness until a fresh snapshot and consumer are
installed. An idle stream leaves the cursor in place. During an idle period
the consumer cannot infer whether an open block is complete. A later
conflicting lifecycle record or a transport failure closes readiness.

This library boundary has no node transport, pinned-read client, wrapped-native
decoder, consensus adapter, or searcher runtime wiring.

## Speculative fork fixtures

`glitch_feeds::fork_state` tracks normalized proposals by permanent chain ID.
A completed block advances paper or unsigned shadow state only when its
parent is the active tip and the gate is open. Other proposals retain their
metadata for selection by consensus. A parent-hash break or a switch closes
the gate. A switch within the profile depth replaces the state through a
recovery callback at the selected block-end hash. Failed recovery leaves
state unavailable. Crossing the configured reorg depth halts the consumer.

The state view pairs the data with its intent basis. Check that basis again
at handoff while holding the same stream owner. Finalization drops abandoned
branches and expires intent bases below the new finalized anchor. Staging
capacity is explicit and exhaustion halts the consumer.

The existing node-local stream still uses its linear validator. An adapter
must supply permanent IDs and consensus events, enforce canonical reads on
one endpoint for each recovery, and rebuild from a fresh snapshot once the
profile's state lookback expires. This component has no signing or send path.
