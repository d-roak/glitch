# Paper study viewer

Run the read-only viewer on a settled registry snapshot:

    glitch-lab serve /path/to/registry.sqlite

The Studies index groups imported snapshots by study ID. Native declarations
are listed by registry run ID. Run pages keep the evidence badge, trial count
or archive index, and the live eligibility flag. Keep the imported
content-addressed store at `artifacts/` beside the registry to display its
archived results. Missing or corrupt report artifacts are shown as unavailable.
The viewer reads and renders once at startup, and HTTP requests use those
pre-rendered pages.

## Optional completed-outcome metrics

The same renderer reads the following keys in a completed cell's `metrics`
or at the top level of an imported result JSON with these fields:

| Key | Shape |
| --- | --- |
| `equity_usdc` | Ordered array of `{time_ms, value}` points. The viewer computes percent change from the running equity peak when that peak is positive. |
| `decisions` | Array of `{time_ms, token, stage, reason?}` records, in recorded order. Stages are `analysed`, `filtered`, `passed` and `executed`. The table filters by stage and the rejection histogram counts filtered records by reason. Counts are records, not unique setups or fills. |
| `price_impact_bps` and `fill_slippage_bps` | Separate arrays of signed decimal strings in basis points. Fixed bins distinguish improvement, zero and adverse movement. Producers should use positive values for adverse movement. |
| `token_prices` | Map from token identity to ordered `{time_ms, value, marker?}` points. Marker values are `entry` and `exit` and represent simulated execution at the recorded point. |
| `null_baseline` | `{metric, strategy, baseline}`. Both values must already follow the same recorded metric and units. |

Values are finite decimal strings. Times are Unix milliseconds. Time series
require strictly increasing timestamps. Missing or unsupported fields omit the
corresponding panels. No chart interpolates fills, reconstructs historical
equity from summary statistics, or confers prospective status. A native study
needs an explicit link to evidence of a sealed holdout read before the viewer
can award a prospective badge.
