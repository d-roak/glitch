---
title: Offline ordering bids
description: Fit and evaluate unsigned EVM bids with separate evidence for each ordering mechanism.
order: 9
---

# Offline ordering bids

`glitch_mev::bid` evaluates an explicit discrete grid with a validated chain
profile for the target block. `BidConfig::new` requires a maximum bid fraction
in parts per million, a minimum expected value in wei, and a minimum winning
profit in wei. The evaluator applies a strict expected-value threshold and an
inclusive profit floor. If bids tie on expected value, it chooses the smaller
bid.

| Mechanism | Grid units | Cost when the attempt loses |
| --- | --- | --- |
| Limit-billed priority fee | Wei per gas | Full gas limit at base fee plus tip |
| Used-billed priority fee | Wei per gas | Revert gas at base fee plus tip |
| Builder bundle | Total wei | Zero when excluded |
| Pay-on-success auction | Total wei | Full gas limit at base fee, plus the expected bid charge if a late callback still succeeds |

The priority-fee cap uses the tip multiplied by the signed gas limit, including
under used-gas billing. The winning-profit check charges each mechanism's modeled
winning gas cost. The auction's expected-value model charges base fee as in the
research hypothesis, and its winning-profit check also charges the configured
inclusion-floor tip. Auction quotes use that tip and exactly one target block.
The caller supplies the section and late probabilities and the conditional
probability of unsorted success. It must independently establish the inclusion
floor and verify the callback enforces minOut and the bid plus minimum profit.
The evaluator rejects pay-on-fail, zero minOut and callback profit floors below
the configured minimum.

The observation table partitions evidence by Rust mechanism type, chain, leader
or builder, block and profile digest. Use only outcomes available before the
decision. The fit excludes the target block and later blocks and, for auctions,
learns the conditional win curve from outcome evidence in the sorted section.
An explicit conservative prior shrinks each distinct observed bid, and weighted
isotonic pooling enforces a nondecreasing win curve. Probabilities are rounded
down to parts per million. Between observations the curve uses the lower bid's
estimate. Above the sample range it holds the last estimate.

For each opportunity, call `evaluate` before observing the result. Attach the
winning bid when visible and append the row even if the decision declined or
rejected the opportunity. Only attach our own bid, result, placement and billed
gas when independently observed. A shadow suggestion and the winner's bid do
not establish our result. Record each opportunity once.

## Finalized placement

`glitch_mev::placement` classifies one attempt against a finalized block. The
caller supplies the complete canonical transaction list, including system
transactions, with each effective tip and any bid decoded from an auction
call. `FinalizedPlacement::new` rejects a block without a finality attestation,
a chain or height outside a validated profile, duplicate hashes, a sender nonce
that does not increase, and an auction profile with more than one handler or a
section other than before-public.

The auction prefix is the run of handler calls with decoded bids directly after
the system transactions. It counts as a sorted section only when its bids are
non-increasing and at least one member paid a lower effective tip than some
sender's first transaction after the run. A sender's later nonce becomes
eligible only after its earlier nonce, so a nonce dependency may place a lower
bid first. A run that also matches tip order is coincidence and does not count.

| Result | Meaning |
| --- | --- |
| `Landed` / `AuctionSorted { rank }` | Inside the sorted prefix |
| `Landed` / `AfterAuction` | A decoded auction call after the sorted prefix |
| `Landed` / `Bundle { contiguous_with_target }` | A bundle attempt; requires a builder-bundle mechanism in the profile |
| `Landed` / `PriorityOrdered` or `Fcfs` | The profile's first non-bundle mechanism |
| `Reorged { seen_in }` | Only in a supplied losing sibling at the same height and parent |
| `NotIncluded` | In neither the finalized block nor a supplied sibling |

`Landed` lists the non-system transactions ahead of ours. With a target, it
also records the signed distance from the target and every transaction between
them. A missed winner is attached only when independent attribution names a
transaction in the finalized block. Wait for the inclusion deadline before
treating `NotIncluded` as terminal, and reconcile an attempt across every
height in its inclusion window.

`LeaderHistory` keeps a rolling height window of finalized observations per
chain, and heights must strictly increase. `Request::with_observed_leader`
multiplies the auction section probability by the leader's observed sorted
rate in that window, whatever its listing says. It returns `None` when the
leader showed no sorted section; price that block with the priority model.

The library currently keeps rows in memory. Durable recording, finalized block
ingestion, and the runtime adapters for deadline and settlement evidence remain
follow-up work. The evaluator and classifier run without RPC, signing or
submission.
