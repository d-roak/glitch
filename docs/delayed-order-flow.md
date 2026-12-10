# Delayed order-flow features

The Rust feature API in `glitch_data::tick::order_flow` works on a single market's
typed snapshots and trades. It is an offline input to a future probability
challenger. The study prior is no out-of-sample score gain, motivated by
[OpenMarket's BTC 15-minute result](https://arxiv.org/abs/2607.26245).

- Book updates contribute the current queue size when price improves, the
  change in size when price stays equal, and the negative previous queue size
  when price worsens. Subtract ask flow from bid flow. These branches follow
  [Cont, Kukanov and Stoikov, §2.1](https://arxiv.org/pdf/1011.6402). Apply the
  rule separately at each rank. On strict price changes the previous queue is
  the one removed. This follows the indicator equation in §2.1 where the
  later paper's displayed branches use current size for that removal.
- Divide each rank's sum by the mean of both sides' sizes across the selected
  ranks and in-window updates. This extends
  [Cont, Cucuringu and Zhang, §2.1, equations 2–3](https://arxiv.org/pdf/2112.13213)
  to one BBO rank or five fast-book ranks. Finite-frequency snapshots omit
  intervening changes, so both results carry the `approximate` flag.
- [Cont, Kukanov and Stoikov, §4.1](https://arxiv.org/pdf/1011.6402) define trade
  imbalance as buyer-initiated volume minus seller-initiated volume. The
  study adaptation divides that difference by total classified volume. Use
  only the declared Hyperliquid side (`B` or `A`). Count other sides
  separately and treat zero classified volume as an unavailable ratio.

For decision time `t`, delay `d` and width `w`, the receipt window is
`(t - d - w, t - d]`. Require `d >= 1000 ms + measured latency`. The last
quote at or before the left boundary seeds the first transition. Its size
does not enter mean depth. Prices, sizes, sums and ratio terms use exact
`BigDecimal` arithmetic. The API returns ratios as numerator and denominator,
so repeating quotients need no rounding. This slice uses no floating-point
values.

For a finalized Hyperliquid recording, call
`glitch_collect::ticks::order_flow::replay_order_flow::<1>` for BBO or
`replay_order_flow::<5>` for five-rank fast L2. The caller supplies the market,
decision time, window width, latency allowance, delay, maximum quote gap,
maximum source age and wall-versus-monotonic clock tolerance. Replay checks
archive integrity, including the source and chunk hashes, before returning a
result with archive provenance. It preserves capture completion flags.

Replay needs a quote at or before the window start and a qualifying update
inside the window. It also needs a trade subscription acknowledgement by the
window start in the same connection. It withholds the paired features across
a disconnect, an incomplete or crossed selected book, excessive quote gaps,
stale source timestamps or clock divergence. The quote at the cutoff must
still be fresh. Other markets and the unselected book channel cannot fill
gaps. Feature inputs stop at the delayed cutoff. Later records still undergo
archive integrity checks.

Trade identity within the selected market and continuous segment is
`(source time, trade ID)`. Replay keeps the first receipt, counts duplicate
receipts in the window, and rejects conflicting payloads for that identity.
Trade IDs do not order events. A covered window with no classified volume
carries an unavailable TFI ratio. The archive frame validator rejects
unknown trade sides at ingest. The lower-level feature API counts unknown
sides if supplied by another adapter.

For a schedule, use `replay_order_flow_batch::<1>` or
`replay_order_flow_batch::<5>`. A batch accepts 1–32 requests for one market
with strictly increasing decision times and delayed cutoffs. The limit bounds
the number of window states retained during a scan. The result shares one
archive verification record and keeps one row per decision, including
unavailable windows. Receipts equal to a cutoff remain eligible. The first
receipt beyond a cutoff closes that row permanently, and the verifier still
checks the entire archive. The single-decision API uses the same replay path.

## Integrated five-level OFI

Use `glitch_stats::integrated_ofi::IntegratedOfi` on covered rows of
`replay_order_flow_batch::<5>`. Pass each row's `decision_ms` and
`features.book` as an observation. Select one market and one delayed feature
definition, and fit once per frozen split. Every training decision must be
strictly earlier than the evaluation boundary and appear in increasing order.
Projection accepts decisions at or after the boundary. Keep uncovered replay
rows in the study census.

[Cont, Cucuringu and Zhang, §2.1, equation 4](https://arxiv.org/pdf/2112.13213)
project each normalized OFI vector onto the first historical principal vector
divided by its L1 norm. Here the five-rank weights come from centered training
covariance. The projection uses the uncentered input vector as in equation 4.
A deterministic Jacobi eigensolver fits the leading axis. The largest absolute
loading is oriented positively, with the earlier rank preferred on an exact tie.
Fewer than two covered training rows, zero variance and a numerically tied
leading eigenvalue yield explicit errors.

The statistical boundary converts each exact decimal numerator and positive
depth denominator to `f64` only if its shortest float decimal representation
parses back to the same decimal value. This check is on the terms. The derived
ratios, covariance, eigenvectors, weights and integrated score are statistical
floats. Prices, sizes and depth aggregation remain decimal. Projection preserves
the snapshot approximation flag.

A prospective comparison using purged validation and blocked permutation
remains open. Treat inspected ticks as exploratory and any
Hyperliquid price labels as settlement proxies. The Polymarket adapter needs
ground-truth signed fills and an archive.

## Fixed probability challenger and paired controls

`glitch_stats::order_flow_challenger` provides a fixed forecast transform for
one delayed feature per variant. Use `Feature::from_bbo`,
`Feature::from_trades`, or the existing past-only `IntegratedOfi` projection.
A trade window with zero classified volume yields no forecast input. The
adapter retains unknown-side counts in the original replay row and keeps the
snapshot approximation flag with the OFI feature.

The probability transform is a study adaptation. Given a prior in `(0, 1)`,
add `direction × haircut × flow` to its log odds and apply the logistic
function. Declare continuation (`+1`) or reversal (`−1`) and a haircut in
`(0, 1]` before evaluation. Zero flow preserves the prior. Exact decimal
numerator and denominator terms must round-trip through their shortest
binary64 decimal representation before division. Ratios, prior probabilities,
log odds, forecasts, loss differences and interval bounds are statistical
binary64 values.

`compare` reuses the paired gate on the exact same forecast and outcome rows
for all three controls. Supply the executable baseline at decision time and
the queue probe call from the matched delayed observation. The neutral control
forecasts 0.5. The queue probe forecasts 1 for an up call, 0 for a down call,
and 0.5 for a covered abstention. Retain unavailable rows separately. The
mean difference is challenger loss minus control loss. Each comparison
reports the existing one-sided 95% HAC and block-bootstrap upper bounds and
inherits the gate's minimum day and block coverage requirements. A paired
proxy comparison remains proxy evidence. The forecast transform and controls
have deterministic fixture coverage. A prospective run is still pending.

## Freeze the trial grid

Use the optional `[order_flow]` section of the Lab study declaration to freeze
one Hyperliquid market, receipt window, label horizon, measured latency,
total delay, quote gap, source age, clock divergence and haircut. The haircut
is stored in integer basis points of the dimensionless multiplier and is
converted to binary64 when resolving a challenger. The delay must cover the
one-second probe convention plus the measured latency.

Declare `feature` and `direction` as trial axes. The supported features are
`bbo_ofi`, `trade_flow` and `integrated_ofi`. Directions are
`continuation` and `reversal`. The top-level `delays` array must be empty
because the study uses one delay. Declare the `executable`, `no_signal` and
`queue_probe` controls and select `purged_walk_forward`. The validation
maximum label horizon must equal the declared horizon, and its embargo must
cover that horizon in whole 10-minute units. See the [synthetic declaration
fixture](../crates/glitch-lab/tests/order_flow_study.rs) for an example.

The canonical declaration digest covers the settings and grid. Open the Lab
`TrialLedger` with that declaration before evaluation to store the exact
declaration artifact. Resolve variants through
`StudyDeclaration::order_flow_variant` and record one outcome for every cell.
An export with missing cells fails and leaves a ledger entry. Rejected,
failed, unavailable and untestable cells all count toward completion.

The declaration and ledger cover the study plan and variant outcomes. The
archive runner must still bind code and data provenance, enforce the frozen
settings when constructing replay and scoring requests, apply time-bin
purging and blocked permutation, and retain every split result. No market
observations or scores were used to choose the synthetic fixture values.

## Replay a frozen archive schedule

Add one or more `[[order_flow.archives]]` tables to bind replay inputs to the
same declaration digest as the trial grid. Each table contains the lowercase
SHA-256 of the archive's raw `summary.json` and an ascending `decision_ms`
array with 1–32 Unix receipt-clock decision times. Use distinct summaries
and keep the decisions strictly increasing across tables. Declarations that
omit archive tables keep their original canonical encoding.

Call `glitch_feeds::order_flow::replay_order_flow_archive` with the declaration,
one declared summary digest and the local archive directory. This adapter
lives in the feeds crate, which already depends on Lab and the collector. The caller
supplies no market, schedule or timing overrides. Replay validates the archive
and compares its verified summary digest before returning any rows. The
summary commits to the collector declaration and compressed event chunks.
The return value retains the study digest, the archive completion flags,
and one row per frozen decision, including unavailable windows. Replay
always returns the BBO and trade path and requests a separate fast-book
scan when the grid includes integrated OFI. Each scan verifies the archive
against the same digest.

Each covered BBO row now carries a `queue_probe` using the last qualified
quote at or before that row's delayed cutoff. The probe includes its quote
receipt time. Calls use the inclusive ±0.6 queue imbalance thresholds. In
exact decimal terms, a side must have at least four times the opposing
size. An inside-threshold quote gives a covered abstention. An unavailable
BBO window has no probe result, including when a fast-book row is covered.
Pass only matched, covered probe calls to the paired scoring API.

This API prepares feature inputs only. The evaluator still needs to bind its
code manifest, construct verified labels and controls, use the frozen purged
splits and permutation plan, and retain every scoring result in the ledger.
An archive digest identifies bytes and carries no evidence of when researchers
first inspected them.

## Plan purged folds from the frozen schedule

Call `StudyDeclaration::order_flow_split_plan` before replay or scoring.
Ranges index every declared decision in chronological archive order, including
rows that later prove unavailable. Keep the original indices when matching
replay rows to folds.

The planner groups occupied UTC-aligned 10-minute bins chronologically using
the frozen validation group count. It assigns the same number of bins to each
group, with any remainder in the final group. A bin can span archive boundaries.
Each test group after the initial training groups gets an expanding walk-forward
fold. The planner drops an entire training bin if any closed label interval
reaches the start of the first test bin, including an endpoint exactly on the
boundary. All training decisions precede the test group, so the declared
post-test embargo has no training rows to exclude. A fold with no training rows
stays in the plan for the evaluator to record as untestable. A schedule with too
few occupied bins cannot produce a plan.

## Prepare held-out features

Use `OrderFlowReplayRow::feature_input` to borrow exact replay features.
Concatenate inputs from all verified archives in the declaration's order,
including decisions where coverage is missing. Pass the resulting slice and
one declared trial cell to `StudyDeclaration::order_flow_features`. It
rejects omitted, reordered or mismatched decision times. Archive verification
remains the caller's responsibility and belongs before feature preparation.

Each fold exposes its original test indices and one feature result per test
decision when preparation succeeds. BBO OFI and trade flow use fixed
transforms. Integrated OFI fits on covered fast-book observations within the
purged training indices and projects only test decisions. A failed fit
retains the fold and its test indices. Missing coverage or zero classified
volume remains an empty feature slot. Numeric conversion errors stay
separate from missing coverage. The returned feature values are statistical
binary64 values and retain the OFI approximation flag.

Use those indices to match delayed queue calls, labels and baseline
probabilities. The prepared features contain no labels, probabilities or
scores.

## Pair held-out forecasts with their controls

Call `OrderFlowReplayRow::forecast_input` with an optional label and
decision-time executable baseline from a separately verified source.
Pass one input per frozen decision, including unavailable rows, to
`StudyDeclaration::order_flow_forecasts` with the declared cell and
explicit label source. Use `hyperliquid_proxy` for perpetual-derived labels
and `synthetic` for fixture labels.

Each supplied target must match the decision timestamp. The executable
baseline timestamp must equal the decision, and the label must close after
the decision and within the frozen horizon. The queue observation must come
from at or before the delayed cutoff and meet the declared quote gap bound.
Use the same fee-inclusive executable probability as the prior for the
challenger's log-odds shift. The prior and resulting probability are
dimensionless binary64 values.

A paired row carries the forecast, label, executable control, matched queue
call and approximation flag. A covered queue abstention can be scored.
An absent queue observation, target or feature yields an explicit census
slot at the original test index. Numeric errors and failed PCA fits stay
visible. These rows are inputs to paired scoring. The API checks alignment
and chronology. A future runner must verify label and baseline provenance,
bind the evaluator code, and record inference and ledger results.
