# Offline gas research

The evaluator selects the chain profile for the candidate's target block and
produces an unsigned fee and gas quote or a rejection row. Limit billing uses the full
signed gas limit, including on reverts. Used billing takes the chargeable gas
after refunds from the simulator or the receipt. Type 2 quotes price the
projection over the landing window plus one block. The caller's budget caps
the tip available at that projected base fee. For priority-fee ordering, priority cost reports the tip budget multiplied by
the signed limit. The profit-per-gas field divides
simulated pre-fee profit by that same limit.

Build each table entry from at least 1,000 successful inner-frame measurements
from the target chain's current gas schedule. Use one cohort per chain, profile
digest, venue, code digest, path shape and warmth. Include wrapper and
implementation code in the digest so deployments invalidate the relevant
entries. The nearest-rank p99.9 is an empirical statistic. Size the gas limit
by applying the forwarding factor over the full call depth, rounding once and
adding the intrinsic cost of the call and its encoded access list.

For shadow comparisons, pass the whole-transaction trace total, including
intrinsic gas and before refunds. The comparison retains the chosen limit, the
receipt gas when present, the trace total, gas billed, and unused gas paid for.
A negative trace headroom records an uncapped simulation that exceeded its
modeled limit. A limit-billed receipt that equals the signed limit can represent
any execution status.

The current entry points accept in-memory measurements and explicit base
transaction and calldata charges. Chain profiles supply access-list rates, fee
market, ordering and the transaction limit. Further integration needs trace
provenance checks and extraction, candidate production, and target-chain
validation of complete transaction gas, including wrapper work and any
additional intrinsic floors. Profiles outside the supported call envelopes
reject explicitly.

## Durable shadow records

Open a `GasLedger` in an existing local artifact directory. Pass every
`evaluate` result to `record_evaluation` with a stable candidate attempt ID.
Keep the returned digest with the opportunity. The same row can be written
again after an interrupted run and yields the same digest. Different content
creates a separate record even when it shares a candidate ID.

For a landed or simulated transaction, pass that evaluation digest, a stable
observation ID, and the meter readings to `observe`. It loads the persisted
quote and records both the inputs and the comparison or metering rejection.
A rejected evaluation has no quote to compare against. Existing records can
be read by digest after reopening the directory. Use an exact-integer JSON
reader when inspecting the versioned artifacts outside Rust.
