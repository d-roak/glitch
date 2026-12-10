# Public tick recordings

Record one hour of public Hyperliquid data:

```sh
uv run glitch capture-ticks --output reports/ticks-001 --seconds 3600
```

Use a new directory for every run. The command stays in the foreground and stops after the requested duration, between 1 and 3600 seconds. It never reads wallet configuration, signs, submits orders or polls the HTTP API. `Ctrl-C` closes the current gzip chunk and writes an incomplete summary when storage remains available.

The earlier wall-clock or monotonic deadline controls shutdown. A suspended process cannot wake itself; it checks the deadline when it runs again. Progress includes both elapsed clocks and their signed difference. On macOS, prevent idle sleep for just this command with `caffeinate -i uv run glitch capture-ticks --output reports/ticks-002 --seconds 3600`. Closing the laptop or a network outage can still interrupt data.

## Feeds and request budget

One mainnet WebSocket connection subscribes to best bid/offer, public trades and the fast 5-level book for BTC, ETH, SOL, HYPE, `xyz:GOLD`, `xyz:CL`, `xyz:XYZ100` and `xyz:NVDA`. That is 24 subscriptions, spaced 100 ms apart. A JSON heartbeat is sent every 20 seconds. A quiet connection without any response stops after 45 seconds.

There are at most 3 connection attempts, with 5- and 10-second backoffs. An HTTP handshake rejection, server error or malformed market message stops the run. HTTP 429 is never retried. Reconnects are recorded as gaps; historical ticks are not backfilled.

The [official subscriptions](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/websocket/subscriptions) define BBO updates on changed blocks and fast book snapshots at qualifying blocks at least 0.5 seconds apart. The default 20-level mode arrived about every 5 seconds in smoke testing, so the hour recording requests `fast:true`. These feeds are not every order event. The [official limits](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/rate-limits-and-user-limits) distinguish outbound message limits from inbound market traffic.

## Files and limits

- `declaration.json`: assets, subscriptions, duration, limits and collector source hashes, written before connecting.
- `source/`: archived collector/parser/transport/data source for the declared run.
- `events-0000.jsonl.gz`, subsequent numbered chunks: received messages and connection events, rotated every 60 seconds when records arrive.
- `progress.json`: replaceable status, updated about every 5 seconds while receiving.
- `summary.json`: final status, declaration hash and compressed chunk hashes.

Every event has local wall-clock and monotonic receive times. Market messages retain exchange timestamps. Trade `users` addresses are removed before persistence. Initial trade batches, duplicate IDs, empty quotes and crossed books are retained for explicit offline filtering. Live trade sides are `B`/`A`; the first smoke run exposed and stopped on an incorrect `B`/`S` assumption.

Storage stops at 1 GiB of raw records or 2 million records. The compressed-data limit is 512 MiB, with 2 MiB reserved for buffering and compression overhead. Checks preserve at least 1 GiB of free disk space. Raw data is ignored by git; copy the whole recording directory to preserve provenance.

The pinned `websocket-client` frame reader rejects advertised payloads over 1 MiB before reading them. Fragmented messages are rejected. Its private buffer interface has regression tests and must be reviewed when upgrading the dependency. Socket timeouts apply per read, not to an absolute whole-frame deadline; a slow partial frame can extend runtime. An abrupt process kill or storage failure can leave an unfinished chunk without a final summary. Such a run is incomplete, not resumable.

## What completion means

`complete=true` means the duration elapsed, every subscription was acknowledged, and every declared asset produced at least one BBO and book message. `continuous_connection=true` means there was one connection and no detected disconnect. Neither field proves gap-free market coverage. Inspect source spans, receipt gaps and quote quality before using a feed.

A large backward wall-clock correction can make final timestamps precede the declaration. Offline validation rejects that run even if bounded shutdown succeeded. Preserve it as evidence; do not repair timestamps by guessing.

One hour can reveal spread costs, stale quotes and short-horizon signal behavior. It cannot establish consistent returns, independent market regimes or executable maker fills. A quote touch is not a fill. Trade IDs are unique only with `(time, coin, tid)`, and initial batches can precede the recording.

## Fixed research probe

[Issue 32](https://github.com/glitch-trading/glitch-core/issues/32) freezes a queue-imbalance probe before its results are inspected. It adapts the mechanism studied by [Gould and Bonart](https://arxiv.org/abs/1512.03492), who tested stock next-tick direction. This experiment does not reproduce their fitted logistic models.

The fixed signal uses the top levels of `l2Book`: `(bid size - ask size) / (bid size + ask size)`, with thresholds +0.6 and -0.6. Entry waits 1 second; the holding period is 30 seconds. Each asset has at most one pending or active observation. Two-second freshness limits and gap exclusions apply. Entry and exit use opposite executable quote sides, followed by 9- and 18-basis-point round-trip cost stresses. These are assumed costs, not verified account-specific fees.

Funding, market impact, lot precision, minimum order sizes and actual fills remain unmeasured. Results are diagnostic markouts, not account profit. Every asset and exclusion stays in the report; one positive hour cannot pass a strategy for live use.

After a recording finishes, run both offline commands:

```sh
uv run glitch summarize-ticks --capture reports/ticks-001 --output reports/ticks-001-quality.json
uv run glitch research-ticks --capture reports/ticks-001 --output reports/ticks-001-probe.json
```

Neither command contacts Hyperliquid. Both refuse to overwrite output files. They verify declaration, archived source and chunk hashes before analysis. The quality report counts bootstrap trades and duplicates, quote ages, per-feed spans, crossed/empty quotes and detected connection gaps. Its spread averages weight messages, not elapsed time.

The probe uses only the top level of fast book snapshots. A receipt or source gap over 2 seconds cancels an observation. The first qualifying quote at or after the entry/exit deadline is used only if it arrives within 2 seconds of that deadline. Each asset keeps six 10-minute bins, including bins with no completed observations. Censored observations are not assigned a made-up exit, so completed-only statistics can be biased.

The [first recording and results](experiments/ticks-001.md) retain acquisition gaps and all 8 market outcomes. No candidate passed.

## Offline Rust archive integrity

Run the Rust operator command against a finalized schema 1 capture from the
Python collector.

```sh
cargo run --locked --offline -p glitch-cli -- summarize-ticks --capture reports/ticks-001
```

The verifier
checks the frozen Python source archive, declaration and chunk hashes, gzip
records, redaction, resource bounds, and summary totals. Its JSON on stdout
preserves the original completion flags, including for finalized failed
recordings. The command only reads the archive and makes no network requests
during verification. A finalized but incomplete capture can pass integrity
verification. Check `complete` and `continuous_connection` in the report.
The Python quality report and delayed-imbalance probe remain the tools for
coverage metrics and diagnostic replay. The standalone
`verify-tick-archive` binary remains available in `glitch-collect`.

## Offline queue-imbalance readouts (#80)

`glitch_collect::ticks::imbalance` accepts archived BBO and fast L2 frame JSON
through the public tick schema. Both inputs use the best bid and ask queues
only. A caller supplies the observation and receipt times, freshness limit,
and a continuous segment ID. Use a new segment across every coverage gap and
pass no segment for an uncovered instant. For a finalized archive, use
`glitch_collect::ticks::sampling::sample_archive` to construct those segments
and receive one row per declared trigger. The result carries the plan and the
verified declaration and summary hashes.

Declare a single asset and channel, strictly increasing receipt-clock trigger
times at least one second apart, a delay of at least one second, a horizon from
30 seconds to 5 minutes, maximum quote age, maximum coverage gap and maximum
clock divergence. The sampler uses the last matching quote received at or
before trigger plus delay and again one horizon later. Features become
available at the delayed sampling instant. Source age must pass
at both endpoints. Control events, connection changes, invalid books, source
regressions, excessive source or receipt gaps, and jumps between the wall and
monotonic clocks break coverage. A backwards wall clock rejects the archive
for sampling. An endpoint between quotes requires coverage on both sides in
the same segment. The later quote confirms coverage only. Its price never
enters the endpoint. A break discards earlier quotes at the same receipt
millisecond. Missing pairs remain visible in the trigger rows.

The sampler reuses the archive verifier and public frame schema. It produces
no model fit or scores. All sample values and markouts remain decimal.

Gould and Bonart divide the difference in best-queue sizes by their sum.
Stoikov writes weighted mid as `P_bid * (1 - w) + P_ask * w`, where
`w = Q_bid / (Q_bid + Q_ask)`. Expanding gives
`(P_bid * Q_ask + P_ask * Q_bid) / (Q_bid + Q_ask)`.
The relationship between Stoikov's queue fraction and the signed imbalance
is `I = 2w - 1`.
[Gould and Bonart, §2](https://arxiv.org/pdf/1512.03492),
[Stoikov's author notebook](https://github.com/sstoikov/microprice/blob/master/Microprice%20-%20Big%20Data%20Conference.ipynb).

For a declared horizon from 30 seconds to 5 minutes, the estimator averages
`end_mid - start_mid` for prior pairs in each declared imbalance/spread bin.
Adding the conditional mean to the current midpoint gives the finite-horizon
readout. This adaptation replaces the paper's sequence of price-change
stopping times and Markov recursion with a single elapsed-time markout.
A label ending at the cutoff is purged. An empty bin has no estimate. Price,
size, differences and fitted values use decimal arithmetic with explicit
28-significant-digit, half-even rounding for products and division. There
are no float features in this slice.
[Stoikov's paper](https://doi.org/10.1080/14697688.2018.1489139).

The [frozen ticks-001 probe](experiments/ticks-001.md) remains the documented
negative control. The fixture tests exercise feature accounting and rejection.
The fitted readout describes a Hyperliquid midpoint, which would be a proxy
if used for Chainlink or Binance settlement research.

The `walk_forward` readout groups quality-qualified pairs by the UTC
ten-minute block of the delayed feature timestamp. Each block's binned
adjustment uses only prior labels ending strictly before that block. The
logistic training rows use adjustments frozen at their own block cutoffs,
and their labels face the same strict purge at the current cutoff. Flat
labels contribute to the binned mean and are excluded from direction
scoring. Rows with an empty adjustment bin are counted and skipped. A block
with no usable test rows or only one direction in training has no score.

Following Gould and Bonart's logistic link (eq. 17), the probability of an
up move conditional on a non-flat markout is `1 / (1 + exp(-z))`. This study
uses an intercept and three slopes in `z`, with signed queue imbalance,
spread and the binned midpoint adjustment as features. It uses elapsed
time horizons and an explicit fixed optimizer (256 full-batch steps of 0.5
on mean log loss with an L2 slope penalty of 0.01). Each feature is scaled
by the larger of one and its maximum absolute value in training. Each
scored block reports mean squared probability error (Brier score) for the
model, a constant 0.5, and a fixed threshold direction control on identical
rows. The control forecasts 1 at signed imbalance ≥ 0.6, 0 at imbalance
≤ −0.6, and 0.5 inside those limits. Its report includes up calls, down calls
and abstentions so readers can see how much of the score comes from calls.
[Gould and Bonart, §5.3](https://arxiv.org/pdf/1512.03492).

Price and label accounting stays decimal. The three statistical inputs
are rounded half-even to 12 decimal places, then converted to finite
`f64` only if their shortest decimal representations round-trip exactly
to those rounded values. The control compares decimal imbalance directly
to its fixed thresholds. Scales, optimizer state, probabilities and Brier
scores use `f64`. The direction control borrows the frozen probe's thresholds
and applies them at the delayed feature timestamp, on the fitted model's
eligible non-flat midpoint rows at each declared horizon. The historical
probe triggered before the delay and reported cost-adjusted quote markouts.
Those published aggregates remain historical context. Existing recordings
are exploratory. The walk-forward fixtures exercise accounting and causality.

Use `glitch_collect::ticks::imbalance::evaluate_archive` to run a single
declared sampling and bin configuration directly from a verified archive.
The serializable report preserves both archive hashes, both plans, triggers
without usable pairs, and per-block coverage and scores.

Use `evaluate_archive_with_permutation` to add a blocked null diagnostic to
one archive evaluation. Declare a single UTC ten-minute test fold before
evaluation. Its first bar is the fold start on the delayed feature clock.
The declared cadence must divide ten minutes and be at least one second.
The sampling triggers for the panel are its feature times minus the declared
delay. Use the same horizon in both plans. The shared permutation guard
requires at least two exchangeable blocks, each at least one horizon long,
and 1,000 to 10,000 seeded draws for this evaluator.

The evaluator freezes one fold's logistic fit and the 0.5 baseline. It
shuffles contiguous blocks of labels against the same probabilities. The
statistic is the baseline Brier score minus logistic Brier score, computed
in `f64` and rounded half-even to integer parts per billion before ranking
ties. The report retains the plan, observed gain, null draws and upper-tail
p-value. Folds are tested individually because later fits can use labels from
earlier folds. The diagnostic assumes exchangeability within declared
strata. Dependence across adjacent blocks and a small number of distinct
label orders can limit inference even with many draws.

A missing scheduled prediction, including a flat label or an unscored fold,
makes the permutation unavailable. The report keeps the expected and matched
row counts and the walk-forward scores that could be computed. It never
compresses the grid across gaps. The diagnostic uses Hyperliquid midpoint
labels. It does not evaluate profitability or contract settlement.

### Record declared variants in Lab

Run the Rust operator CLI against a finalized local archive.

```bash
cargo run --locked --offline -p glitch-cli -- queue-imbalance \
  --plan plan.json --capture /path/to/capture \
  --registry registry.sqlite3 --artifacts artifacts
```

Prepare the version-2 JSON plan before evaluating any variant. Declare
`measured_latency_ms` as a nonnegative integer for the whole grid and retain
the measurement record with the study. For each variant, set
`sampling.delay_ms` to at least 1,000 ms plus the measured latency, following
the [delayed order-flow convention](delayed-order-flow.md#freeze-the-trial-grid).
A variant below the floor is retained as a failed trial before the archive is
opened. The measured value is bound to the study manifest. The runner uses
the operator's declaration as supplied; verifying the measurement is part of
study preparation. Version-1 plans remain readable as exploratory inputs with
no declared measurement. Set `archive_declaration_sha256` and
`archive_summary_sha256` to the SHA-256 digests of the capture's
`declaration.json` and `summary.json`. Set `variants` to the ordered list
of all grid points. Each entry supplies a complete `sampling`, `logistic`,
and `permutation` plan. For example, this variant declares a sparse panel
that will retain its coverage and mark the permutation unavailable.

```json
{
  "sampling": {
    "coin": "BTC", "channel": "bbo", "trigger_ms": [599000, 600000],
    "delay_ms": 1250, "horizon_ms": 30000,
    "max_age_ms": 1000, "max_gap_ms": 2000, "max_clock_skew_ms": 100
  },
  "logistic": {"imbalance_edges": ["0"], "spread_edges": ["1"]},
  "permutation": {
    "trial_id": "btc-bbo-30s", "score_unit": "brier_gain_ppb",
    "seed": 1, "draws": 1000, "alpha_ppm": 50000,
    "first_bar_ms": 600000, "bar_ms": 1000, "rows_per_block": 120,
    "label_horizon_ms": 30000, "mode": "within_utc_day",
    "matching": {"kind": "unrestricted"}
  }
}
```

The example assumes a declared measurement of 250 ms and uses offsets near
the Unix epoch. Use actual UTC receipt and
feature times for a real archive. The command freezes the full plan and hash
of the evaluator executable in the artifact store before evaluation. The
canonical Lab declaration references that manifest in its study ID. Each cell
contains a variant hash. The snapshot printed to stdout links every outcome
to a stored report or failure reason by SHA-256. A `scored` trial has an
available permutation result. An `unavailable` trial retains its fold scores
and counts even when the permutation panel is incomplete. A `failed` trial
retains a capture or evaluator error.

Keep the registry and artifact directory together. Reuse the same plan and
executable to resume pending cells after interruption. Terminal results are
immutable. If an operator input error requires a retry, preserve the original
study and declare the corrected run separately. Plans evaluated on inspected
recordings are exploratory. Use new recordings and a predeclared measured
delay for prospective evidence.
