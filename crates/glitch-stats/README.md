# Offline research guards

## Blocked permutation

Freeze a plan before scoring. Give each feature or variant its own trial ID.
Supply a regular chronological evaluation panel, one label per bar, and a
deterministic higher-is-better score gain against the same baseline. The callback
uses the supplied source indices to align labels to fixed predictions and
baseline predictions. Recalculate both scores for every ordering. Keep the
panel, scoring rule, score unit and quantization rule fixed across all draws.

Blocks start at the declared first bar and have equal length. Partial blocks
are rejected and the block duration must cover the label horizon. Continuous
blocks can exchange across the panel. Within-day blocks exchange only on the
same UTC date and cannot straddle midnight. Whole UTC days exchange as intact
blocks and require a midnight-aligned panel of complete days. Intensity
matching further restricts exchanges to blocks with the same caller-declared
bin. For flow studies, derive and freeze those bins using pre-outcome intensity
information. The caller must validate regular cadence, chronological split,
label availability, and the suitability of the exchangeability assumption.

The null preserves serial structure inside blocks. It can disrupt dependence
across block boundaries. A long label horizon alone gives no guarantee that
blocks are exchangeable. The calibration fixture models independent blocks
with strongly dependent bars within each block.

Each draw starts with the original ordering in every stratum. Strata are
visited in ascending (UTC day, intensity bin) order, with blocks originally
in time order. Seeded ChaCha20 drives descending Fisher–Yates swaps using
unbiased rejection sampling. A draw can repeat the observed or a previous
ordering. Put the observed gain into the simulated reference distribution as
one additional value. Counting entries at least as large as the observed gain
then gives the conservative upper-tail rank (1 + exceedances including ties)
over (1 + draws). The report stores that ratio exactly and compares it to the
declared significance level in parts per million by cross multiplication.
This follows the conservative Monte Carlo reference test in
[Phipson and Smyth, §6](https://gksmyth.github.io/pubs/PermPValuesPreprint.pdf).
[Jeon, §4.3](https://arxiv.org/html/2607.09230v1#S4.SS3) rescored feature
shuffles within condition-matched groups. Here intact label blocks move and
the scorer stays fixed.

## Parameter stability

Freeze a complete Cartesian grid of increasing numeric axes, including any
tuned window length. Call `validate` before scoring. Give every grid point
a unique trial ID and supply one outcome per point in declaration order.
Keep failed and unavailable outcomes in the report. At an endpoint, evaluate
the one existing neighbour along that axis. Everywhere else evaluate both
adjacent grid indices with other coordinates held fixed. This is the
one-axis neighbourhood in [Pham et al., §3.3.2](https://arxiv.org/html/2603.09219v1#S3.SS3.SSS2).
Equation 8 measures the largest one-way score drop. This guard adapts it to
the issue's symmetric tolerance: compare every neighbour's absolute score
difference to the declared tolerance. Equality passes. The chosen point or a
neighbour below the catastrophic floor vetoes the choice. A failed or
unavailable score at the chosen point or any neighbour also vetoes it.

Both guards use integer statistical score units and exact integer
comparisons. No values in their schemas are floats or money amounts. The
null guard reports a per-feature p-value. Multiple-testing adjustment and
holdout admission are separate decisions. Runs on reused data are exploratory.

The APIs run offline in Rust. Runner-owned declaration hashing, durable
`TrialLedger` writes, and Python exposure still need integration. Keep trial
identities and all outcomes when connecting a study to these APIs.
