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

## Paired predictive gate

Declare the trial ID, label source, primary loss, fit cutoff, UTC evaluation
window, HAC lag, bootstrap block length, draw count and seed before evaluation.
Supply at least one matched model and executable baseline decision per declared
UTC day. The fitting cutoff must precede the evaluation window. Every decision
and its outcome slot must fit in that window. Reused history is exploratory.
The caller supplies probabilities, with the baseline derived upstream from a
same-timestamp executable ask and fees. The gate takes no monetary amounts.
All floating fields in the plan's result are IEEE-754 binary64, and timestamps
and counts are integers.

For each paired decision compute model loss minus baseline loss. Brier is the
square of the binary forecast error. Log loss is the negative log probability
assigned to the observed outcome, using the scorer's existing boundary clip.
Sum differences in decision timestamp and event-ID order and divide by the
number of decisions. Repeated decisions for an event must have distinct
timestamps and consistent outcome-slot metadata.
[Proper scoring rules, Gneiting and Raftery §3](https://sites.stat.washington.edu/raftery/Research/PDF/Gneiting2007jasa.pdf)

To adapt the Diebold–Mariano statistic to a UTC-day panel with unequal row
counts, let the day contribution be its sum of paired losses minus its row
count times the overall mean difference. Apply the Newey–West Bartlett weights
`1 - lag/(lags+1)` to the lagged products of those contributions. Divide the
square root of their weighted sum of squares and cross-products by the total
number of rows to get the HAC standard error. The statistic is the mean
difference divided by that error. The one-sided 95% upper bound is the mean
plus the 95th standard-normal percentile times the error. The report also gives
unadjusted event- and UTC-day-clustered standard errors as diagnostics.
[Diebold and Mariano §1.1](https://users.ssc.wisc.edu/~behansen/718/DieboldMariano1995.pdf)
and [Newey and West equation 5](https://users.ssc.wisc.edu/~kdwest/publications/1980/A%20Simple%20PSD%20HAC%20Covariance%20Matrix.pdf)

For the bootstrap, partition the evaluation window into consecutive,
nonoverlapping blocks of whole UTC days and draw the original number of blocks
with replacement. Recompute the row-weighted mean in each replicate using its
own row count. The basic upper bound reflects the empirical fifth percentile
through the observed mean. This resampling preserves dependence within each
block. The frozen block length and HAC lag need to cover the relevant time
scale, and dependence across block boundaries can affect coverage.
[Lahiri, §2](https://projecteuclid.org/journals/annals-of-statistics/volume-27/issue-1/Theoretical-comparisons-of-block-bootstrap-methods/10.1214/aos/1018031117.pdf)

Both upper bounds must be strictly below zero and the daily HAC diagnostic must
be nondegenerate. For a separate sample-size diagnostic, merge intersecting
decision and outcome spans across all events into connected components. Use
`N² / sum(component_size²)` as the effective count under perfect within-component
dependence. This count can collapse when overlaps chain across the sample and
does not estimate dependence between components.

The synthetic Brier fixture uses 128 days and 2,048 independent binary
outcomes per trial with two nested slots per outcome. At nominal 5%, the
predeclared acceptance range is 4–18 false passes in 160 equal-loss null trials
(2.5–11.25%). It requires at least 144 of 160 passes for a planted two percentage
point calibration edge. Those checks characterize this synthetic design.

Study integration still needs a sealed chronological declaration and durable
writes of every attempted trial and failure. Verified contract identity,
settlement and executable quote provenance, plus exact monetary conversion
upstream, belong at the caller boundary. Keep Hyperliquid proxy labels visible.

## Engine metric providers

Freeze the provider list with each study and validate it with
`MetricRegistry::validate` before replay. `MetricRegistry::baseline` registers
version 1 of net PnL, candle bar-close drawdown, executed turnover and ledger
coverage counts. A report pairs each metric with its provider name and version.
Additional providers implement `MetricProvider` and register by name and version.

Use the engine's declared equity denomination when computing the report.
Amounts are decimal strings. Total return and drawdown use the legacy
28-significant-digit, half-even division followed by subtraction. Drawdown
uses candle equity marks, including the final mark after terminal liquidation.
Period returns are always included as a versioned series over adjacent recorded
equity marks. They divide the equity change by starting equity in the same
decimal context, retain the actual timestamps and use null for a zero starting
balance. A return between marks does not establish regular or gap-free coverage.

Net PnL is the change in marked equity. The report adds back fill fees and
signed funding to reconstruct PnL before those two costs at the executed
prices. Funding receipts have negative amounts paid. Slippage remains
embedded in fill prices. With fills present the ledger cannot quantify it
independently because it lacks benchmark prices. Executed turnover sums
price times filled quantity, excluding settlement fills. The coverage counts
include the opening equity observation and count recorded gap events. They do
not estimate missing bars.

Lab evaluators can use `Outcome::from_engine_result` to persist the report
with the existing study runner. Evaluators using other report shapes keep
their existing registry payload. The current engine ledger has no trusted
bar-level position marks or reference-price series, and this report does
not infer exposure, time in market, or slippage from the cost configuration.
