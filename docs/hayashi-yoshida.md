# Shifted Hayashi–Yoshida estimator

The offline `glitch_stats::lead_lag` API evaluates a predeclared, strictly
increasing grid of integer millisecond lags. Each row gives the overlap count,
covariation and normalized score when measurable, or a status explaining why
the lag has no score. The report retains all lags and all exact ties at the
nonzero maximum absolute score. A plateau yields a set of lags.

[Hoffmann, Rosenbaum and Yoshida (2013), section 3.2](https://arxiv.org/pdf/1303.4871)
form increments on half-open observation intervals and multiply increments
whose intervals overlap after shifting. On the full series supplied to this
API, a positive lag shifts follower intervals earlier. Equivalently, it shifts
the leader intervals later. Intervals that share only an endpoint contribute
zero pairs. This API uses one caller-supplied window for each stream for both
signs. The paper's finite observation design uses sign-dependent boundaries.

Normalization divides covariation by the product of the square roots of the
two full-series sums of squared increments. The denominator is fixed across
the grid, so it preserves absolute covariation rankings in exact arithmetic.
Asynchronous intervals can reuse increments in several products, so the
normalized score can exceed one in magnitude. It is an exploratory contrast
score.

The estimator uses binary64 for dimensionless levels, increments,
squared-variation norms, covariation and normalized scores. Timestamps and
counts are integers. Raw midpoint prices stay in exact decimal arithmetic.

## Reading archived observations

Use `glitch_collect::ticks::lead_lag::read_pair` with a local finalized capture
and a `PairRequest` declaring BTC's follower (ETH or SOL), an inclusive
receipt-time window and quote-gap, source-age and clock-divergence limits in
milliseconds. Both markets must be declared in the verified archive. The
adapter returns the verified archive hashes alongside the request.

Both BBO streams must span the window within the declared limits on one
connection. The adapter withholds paired quotes on gaps, invalid BBOs, receipt
or source time reversals and excessive clock divergence. It records source
and receipt timestamps separately and preserves timestamp ties in archive
order. Maximum receipt age combines exchange clock offset and transport lag.
Wall/monotonic divergence measures recorder clock behavior. Neither quantity
identifies true one-way latency or provides a bound on exchange clock offset.

Each midpoint is the exact decimal average of the best bid and ask, encoded
as a string. This adapter uses no binary64 values.

## Comparing the two clocks

Freeze a `glitch_lab::lead_lag::Declaration` with `grid.lags_ms` and an
explicit `quantum_exponent` before evaluating the archive. Pass the
`PairReplay` from `read_pair` and the declaration to
`glitch_lab::lead_lag::evaluate`. The report retains the archive hashes,
window and coverage limits, observed age and divergence maxima when available,
and one trial for every lag on each clock. If coverage is unavailable or
sample preparation fails, the affected rows retain that outcome.

For each clock and series, keep the last archived book at a tied timestamp.
Subtract the series' first retained midpoint in exact decimal arithmetic.
Convert the resulting changes into counts of the declared power-of-ten
quantum. Require an exact decimal → binary64 → decimal round trip, and
bound the centered counts to ±2^52 so increments between any two retained
levels are exact in binary64. The report's covariation is in squared quantum
counts. The normalized contrast is dimensionless. Do not review a failed
conversion and choose a new quantum under the same declaration.

The clocks can produce different peaks on the same books. Source time is an
exchange timestamp. Receipt time includes transport and recorder behavior.
This comparison is retrospective and exploratory. Hyperliquid BBO observations
are venue-local proxies for external settlement sources.

## Comparing chronological blocks

Before scanning a capture, freeze a `ChronologicalDeclaration` with the
estimator settings, the first `PairRequest` and `later_start_ms`. The two
inclusive requests from `requests()` have equal duration, matching coverage
limits, and a receipt-time separation strictly greater than the maximum
source age. This keeps the original source timestamps disjoint as well.
Call `read_pair` for each request against the same finalized capture and pass
the resulting replays to `evaluate_chronological` in chronological order.

Both blocks keep every lag on both clocks with their own coverage diagnostics.
Compare the same clock across blocks. `same_peaks` means both complete sets
of nonzero absolute-score maxima contain exactly the same lag values.
`changed_peaks` includes cases where tied sets overlap but differ. If either
block has no peak, the comparison is `unavailable`. Read the signed scores
and overlap counts from the trial rows when interpreting identical peaks.
The comparison is descriptive and carries an explicit exploratory label.

Synthetic fixtures check distinct source and receipt peaks, changes across
blocks, and failure retention. The companion `lead_lag::returns` API builds
delayed BTC returns and best-book OFI with future ETH or SOL midpoint targets.
Durable trial registration and evaluation on real recordings remain open.

## Shifted-timestamp placebo

Freeze a `ShiftDeclaration` before reading the specified archive window.
Pass the matching verified replay to `evaluate_shifts`. Each signed
millisecond shift is added to the follower's timestamps on both clocks.
Increments, source/receipt timestamp ties and normalization stay the same.
The original window selects the observations once. The estimator then uses
the overlap of the translated intervals without clipping them back to the
archive window.

At grid lag θ and follower shift s, the placebo's overlap contrast is the
original contrast evaluated at effective lag θ − s. Require |s| to exceed
the grid span so the effective grid and the observed grid are disjoint.
This checks sensitivity to alignment away from the original grid. It
provides no independent null distribution or p-value. Interpret the scores
alongside overlap counts, since large shifts can leave little or no overlap.

The exploratory report records the original replay and its clock diagnostics
along with all declared shifts and lags. A failed clock retains its rows,
including invalid samples if a translated timestamp cannot fit in an i64.
The synthetic regression checks interval accounting.

## Ten-minute follower-block placebo

Freeze a `blocked::BlockDeclaration` with the estimator, two or more
nonoverlapping UTC-aligned 10-minute receipt windows from one finalized
capture, and the follower orders to try. All windows use the same follower
and coverage limits. Each order lists the source follower bin index for
each destination BTC bin. For two bins, `[[1, 0]]` is the only placebo
order. The report evaluates the identity order separately. Duplicate
orders, malformed permutations, and lags at least as large as a bin are
rejected.

Use `read_pair` for every declared window, in order, and pass the replays
to `blocked::evaluate_blocks`. Each replay must match its request and
the common archive provenance. Translate the selected follower bin's
source and receipt timestamps by destination start minus source start.
This preserves the within-bin sampling intervals and source-to-receipt
differences. Compute the existing normalized HY contrast separately for
each destination pair on both clocks. No increment or overlap calculation
joins observations from successive bins.

The report includes the observed replay diagnostics and every declared
order × destination bin × clock × lag result, including unavailable rows.
It is a descriptive comparison. Hyperliquid quotes are venue-local proxies
for external settlement sources.

## Shuffled-day placebo

Freeze a `blocked::DayDeclaration` with one 10-minute window per UTC day
at the same time of day, the corresponding verified archive provenance,
and explicit follower day orders. Use chronological window order and
common coverage limits. This design accommodates short captures and
controls for UTC time of day within the selected slot. It requires a
distinct archive per window.

Pass the matching local replays to `blocked::evaluate_days`. The report
retains the declared archives, identity comparison and all placebo
rows. Each follower day moves to the destination window by an integer
number of UTC days on both clocks. Missing coverage remains visible in
every affected lag row. The same binary64 statistical fields and exact
decimal conversion apply as in the within-capture comparison. The
placebo is exploratory. Matching the UTC slot leaves differences in
market regime, archive coverage and recorder clock behavior possible.


## Aggregate contrast across complete bins

For either block placebo, declare
`"aggregate_statistic": "max_absolute_mean_signed_hy_v1"` before reading
the windows. Omitting the field preserves the per-bin report. The aggregate
uses the existing normalized HY contrast in each bin. Equal weighting and
aggregation across bins are study adaptations.

For each declared order (including identity), clock, and lag, take the
arithmetic mean of the signed bin contrasts at that same lag. Then take the
largest absolute mean over the declared grid. This treats bins equally and
requires sign agreement at a common lag for the bin scores to reinforce each
other. The grid maximum retains all exact nonzero ties in grid order. An
all-zero grid has a zero maximum and no peak. A lag with an unmeasured bin has
an unavailable mean, and a grid with any unavailable mean has an unavailable
maximum. Per-bin outcomes and every lag remain visible.

The signed means and maximum are dimensionless binary64 statistics computed
from the already checked HY scores. Timestamp, overlap-count and exact decimal
input handling follow the existing replay. Interpret observed and shuffled
scores descriptively. Dependence within a capture, differences across days,
and uneven coverage can invalidate exchangeability. The report gives no
p-value or significance decision.

## Exhaustive permutation rank

Declare `"aggregate_statistic": "exhaustive_max_absolute_mean_signed_hy_v1"`
to rank the observed grid maximum among all follower orders on each clock.
List every nonidentity order explicitly before evaluation. For n bins the
order list must contain n! − 1 distinct permutations. The observed identity
completes the census. This mode is intended for small sets of bins because
the number of evaluations grows factorially.

For each clock, `permutation_rank` counts all orders, orders with a measured
grid maximum, and orders whose maximum is at least the observed maximum.
The upper-tail count includes exact ties and the identity. It is unavailable
if any order lacks a maximum, even if the other orders score successfully.
These fields are integers. The underlying maxima are the dimensionless
binary64 contrasts described above.

The count and census size describe the rank under the specified rearrangements.
Statistical inference would require exchangeability of the follower blocks
under the null. The report makes no significance decision.
