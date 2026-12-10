# Causal features and adaptive estimators

Review draft for [issue #95](https://github.com/glitch-trading/glitch-core/issues/95).
The formulas below are candidate specifications awaiting the human review
called for in the issue. [The purged validation in #264](https://github.com/glitch-trading/glitch-core/pull/264)
is already on main and governs split boundaries. Causal features and label
availability need their own checks within each split.

## Features available at the decision

- **Trailing z-score.** For the previous W observations, define m as their
  arithmetic mean and v as the mean of their squared deviations from m.
  The affine transformation (x − m)/sqrt(v) centers that reference window
  and gives it unit population variance. Apply the same transform to the
  current observation before inserting it. Return a missing feature during
  warm-up or at zero variance, recording the reason. The reference window
  and population divisor are issue adaptations. Tran et al. discuss ordinary
  z-scores and propose bilinear normalization. [Tran et al., §I](https://arxiv.org/pdf/2003.00598)
- **Relative book features.** For a complete snapshot, the midpoint m is
  (best bid + best ask)/2. Dividing the signed difference p − m by m gives
  p/m − 1. The previous midpoint gives the reference for a midpoint return.
  For relative size, divide cumulative size through level k on one side by
  total visible size across the declared levels on both sides. This last
  ratio is an adaptation of cumulative depth. Freeze the depth before
  evaluation. Reject crossed books and nonpositive denominators.
  [Tsantekidis et al., equations 2–7](https://arxiv.org/pdf/1810.09965)
- **Fixed-width fractional differentiation.** Expand (1 − L)^d with L acting
  as a one-sample lag. Dividing adjacent signed binomial coefficients gives
  w₀ = 1 and wₖ = −wₖ₋₁(d − k + 1)/k. Keep the weights before the first
  magnitude strictly below τ and apply Σ wₖ xₜ₋ₖ only after a full window.
  Restrict the proposed first implementation to 0 ≤ d ≤ 1 and 0 < τ ≤ 1.
  Declare a maximum width and report a failed trial if the threshold has
  yet to be reached at that bound. Choose d on training data or fix it
  before evaluation. The paper motivates the transform and threshold, with
  uncertain relevance for short returns. [Stempień and Gajda, §2](https://arxiv.org/pdf/2505.19243)

## State updates

- **Local level.** For a unit-transition scalar state with independent
  process and measurement errors of variances q and r, use predicted
  variance A = P + q. An update with gain K has error variance
  (1 − K)²A + K²r. Minimizing this quadratic gives K = A/(A + r).
  After observing z, set m ← m + K(z − m) and P ← (1 − K)²A + K²r.
  Declare m, P, r and q/r up front. The filtered state may be used for a
  forecast made after z arrives. [Kalman, original paper](https://cs-www.cs.yale.edu/homes/yry/readings/general/Kalman1960.pdf)
- **Discounted Beta cell.** A Beta prior with shapes a₀, b₀ contributes
  exponents a₀ − 1 and b₀ − 1. Raising each Bernoulli likelihood to weight
  δ to the power of its age discounts its success and failure exponents
  by that factor. Keep the base prior fixed and maintain discounted counts
  s ← δs + y and f ← δf + 1 − y, with age measured in resolved labels for
  the cell. The implied shapes are a₀ + s, b₀ + f. Use the inverse Beta CDF
  at tail probability γ for a one-sided 1 − γ bound. This is a proposed
  change from discounting the entire shapes in the issue, which also
  shrinks the baseline prior. Adams and MacKay use run-length inference.
  [Ibrahim and Chen, §2](https://projecteuclid.org/journals/statistical-science/volume-15/issue-1/Power-prior-distributions-for-regression-models/10.1214/ss/1009212673.pdf)
  [Adams and MacKay](https://arxiv.org/pdf/0710.3742)
- **Online logistic.** For score z = wᵀx, the Bernoulli loss is
  log(1 + exp(z)) − yz. Its score derivative is sigmoid(z) − y.
  Adding λ‖w‖²/2 contributes λw to the gradient. With fixed step η,
  the update is w ← w − η[(sigmoid(wᵀx) − y)x + λw].
  With a fixed η, decay of the old weights is already 1 − ηλ.
  A second multiplicative decay applied on the same step would act
  as extra L2. Review whether L2 shrinkage suffices or a separately
  specified discounted objective is required. Compute the prediction
  before the update and evaluate the update gradient at the current
  weights when the label resolves. Declare treatment of any intercept.
  [McMahan et al., §2](https://research.google.com/pubs/archive/41159.pdf)
- **Time-varying regression.** For random-walk coefficients, let
  A = P + Q with proposed isotropic Q = qI and fixed q/r. Predict
  xᵀβ with observation variance xᵀAx + r. The cross-covariance between
  coefficient error and measurement innovation is Ax. Minimizing
  squared posterior error gives K = Ax/(xᵀAx + r). On label release,
  update β ← β + K(y − xᵀβ) and use the covariance update
  P ← (I − Kxᵀ)A(I − Kxᵀ)ᵀ + rKKᵀ. The scalar local-level model
  is the case x = 1. Start validation with an immediate-label synthetic
  stream. Delayed or reordered labels need a declared state-time policy
  before applying this regression to overlapping market horizons.
  The fixed Gaussian model is an adaptation of the general Kalman
  recursion. The crypto paper studies a richer model.
  [Kalman](https://cs-www.cs.yale.edu/homes/yry/readings/general/Kalman1960.pdf)
  [Hotz-Behofsits et al.](https://arxiv.org/pdf/1801.06373)

## Acceptance fixtures before implementation

| Fixture | Expected behavior |
| --- | --- |
| Perturb the suffix after each decision | Feature and prediction prefixes stay identical for each helper. Move a label's release later and confirm it cannot change earlier predictions. |
| Centered quadratic fit at five equally spaced points | On an all-zero window the center is zero. Changing only the next sample to 35 moves the fitted center to 12, so the prefix check detects leakage. [Savitzky and Golay](https://pubs.acs.org/ancham/article/36/8/1627/1020927/Smoothing-and-Differentiation-of-Data-by) |
| Previous values [1, 3], current value 4 | Trailing z-score is 2. A constant reference window has no score. |
| Fractional order 1/2, threshold 0.1 | Weights [1, −0.5, −0.125]. The next coefficient is −0.0625 and is omitted. |
| Local level m = 10, P = 1, q = 1, r = 2, z = 14 | A = 2, K = 1/2, updated m = 12 and P = 1. A one-column TVP with x = 1 agrees. |
| Base Beta(1, 1), δ = 1/2, labels [1, 0] | Shapes are (1.5, 2). A separate Beta(2, 1) quantile fixture has lower bound sqrt(γ). |
| Stationary synthetic stream | With δ = 1, online Beta counts equal the batch posterior. With q = 0, TVP matches batch Gaussian regression with the same prior and r. Fixed-step logistic should approach the same penalized batch optimum within a predeclared tolerance over a seeded stream. |
| Invalid inputs and rejected updates | Reject unknown fields, nonfinite values, invalid variances or bounds, malformed release order, and wrong feature dimensions. Rejected observations leave state unchanged. |

Decisions use snapshots available by their receipt timestamps. Freeze
initialization, warm-up, numeric tolerances and every parameter variant in
the study declaration. Score saved predictions against released labels,
using the purged splits for selection and logging failed and unavailable
variants alongside completed trials. Treat reused history as exploratory.

Keep source prices, sizes, exposure and fees in Decimal at financial
boundaries. Document any round-trip checks and which dimensionless
features, weights, residuals, state covariances, and probabilities are
floats. Label Hyperliquid inputs as settlement proxies if used in a
Polymarket study. The fixtures establish arithmetic and timing only.

The test-only prefix checker in
[`crates/glitch-stats/tests/support/mod.rs`](../crates/glitch-stats/tests/support/mod.rs)
compares each decision prefix after both changing and removing its suffix.
Supply a fresh replay for each run and keep an explicit output slot for
every event, including warm-up and label releases. The fixtures exercise
the checker with a trailing sum, a centered quadratic filter and delayed
label release. Estimator-specific fixtures are pending formula review.

## Replay available to estimator callers

[`adaptive_replay::replay`](../crates/glitch-stats/src/adaptive_replay.rs)
takes chronological decisions with point-in-time features and optional
labels stamped with their actual availability. It predicts before
applying labels that become available at the same millisecond. Earlier
releases update the learner in release order, with ties following input
row order. A label with unknown availability stays unresolved. The
caller owns feature provenance and should use observed label availability
when it differs from scheduled settlement.

The generic replay performs no monetary conversion or floating-point
arithmetic. It returns predictions in decision order for a caller to
score against the corresponding outcomes. Estimator formulas,
learner-specific handling of simultaneous updates, and study declaration
and ledger integration remain separate review items.

## Synthetic prequential scores

[`adaptive_scoring::evaluate`](../crates/glitch-stats/src/adaptive_scoring.rs)
runs the existing replay with a binary probability learner and scores each
saved prediction against the label from the same decision row. Declare an
exclusive cutoff. Every decision must precede it, and only outcomes released
before it enter the scoring cohort. A label can therefore score its saved
forecast even when it arrived too late to train any subsequent prediction.
The report counts unresolved rows and releases at or after the cutoff
separately. An empty scoring cohort returns an error.

Label provenance is fixed to synthetic and the fixture release time serves
as the scorer's settlement timestamp. The configured base rate must have
been available by the first scored forecast. The probability inputs and
score diagnostics use binary64. Timestamps, counts and bin indices are
integers. This slice contains no financial amounts or financial conversions.

## Archived label timing

`adaptive_scoring::evaluate_archived` keeps the declared settlement boundary
separate from observed outcome availability. Settlement must follow the
decision, and a known outcome must arrive at or after settlement. Only
availability controls training and cutoff membership. Unresolved outcomes
stay unresolved even after settlement.

The caller supplies independently verified archive provenance for each row.
A scoring cohort carries one explicit label source. Hyperliquid proxy labels
retain the proxy marker in the report. Polymarket settlement rows require
midpoint and ask probabilities known by the decision timestamp. The adapter
checks timestamps and probability ranges. Contract identity, exact payoff
rules, and timestamp evidence belong to the archive importer.

The adapter uses binary64 for probabilities and score diagnostics. Timestamps
and counts are integers. No financial amounts cross this interface. The
regression fixtures exercise archived row shapes with invented timestamps
and outcomes. Market archive ingestion and study ledger integration remain
open.

## Synthetic trial census

[`adaptive_trials::run_synthetic`](../crates/glitch-stats/src/adaptive_trials.rs)
takes an ordered declaration of named variants with typed parameters and
one scoring configuration. Validate trial IDs before initializing any
learner. Each declared variant receives the same synthetic rows and gets
one result in declaration order. Initialization errors and replay or
scoring errors stay in the report alongside completed scores. The report
includes the original declaration, including the parameters of failed
variants. Use a strict parameter type with `serde(deny_unknown_fields)`.

This in-memory report is a synthetic fixture for trial accounting. A
market study still needs the durable Lab declaration and ledger, data and
code provenance, and independently verified label timing. Score metrics
and probabilities use binary64. Timestamps and counts are integers.
Parameter types define their own representation. No monetary inputs cross
this interface.

## Archived trial census

`adaptive_trials::run_archived` adds a declared label source to the same
ordered trial census. Each initialized learner is scored against the same
archive and cutoff. Scoring failures, including a mismatch between the
declared source and archived rows, retain their trial slots. The report
keeps the declared source even when every trial fails.

This is an in-memory report. An independently verified archive importer
and the durable Lab ledger remain prerequisites for market studies.
The regression fixtures use invented data. Probabilities and score
diagnostics use binary64. Timestamps and counts are integers. No
monetary amounts cross the interface.

## Durable synthetic trial ledger

[`adaptive_study::run_synthetic`](../crates/glitch-lab/src/adaptive_study.rs)
freezes the full ordered trial list in a new Lab registry before initializing
a learner. Every cell records its parameters, scoring settings, dataset and
provenance digests. The caller supplies the evaluator digest covering the
implementation and learner factory. The runner verifies the local files
before replay. Decisions and observed label releases must lie inside the
declared half-open coverage range. The exclusive scoring cutoff may coincide
with the end of coverage.

Scored cells store the existing strict scoring report under
`synthetic_adaptive_v1`. Rejected inputs and trials retain their ledger slots
and failure reasons. Probabilities and score diagnostics use binary64.
Timestamps and counts are integers. The fixture contains no financial
amounts, and this entry point is for synthetic research.

## Durable archived trial ledger

`adaptive_study::run_archived` freezes the full variant list with an
explicit label source, cutoff, evaluator digest, and archive and provenance
digests. The same verified local bytes are evaluated for each cell. The
half-open coverage interval includes decisions, scheduled settlement and
known releases. The cutoff may equal the coverage end. A settlement after
the cutoff can still appear in the archive and its unresolved outcome remains
unscored. The scorer uses label availability for training and scoring.

Completed cells store the scoring report under `archived_adaptive_v1`.
Input, initialization and scoring failures retain their declared cells with
the recorded reason. A proxy report carries the Hyperliquid proxy source.
The fixtures use invented archive rows. The caller must independently verify
the source, payoff identity and timestamps before running a market study.
Reused market history is exploratory.

Probabilities and score diagnostics use binary64. Timestamps and counts are
integers. This interface takes no monetary amounts.
