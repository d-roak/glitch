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

The library currently keeps rows in memory. Durable recording and the runtime
adapters for placement, deadline and settlement evidence remain follow-up work.
The evaluator runs without RPC, signing or submission.
