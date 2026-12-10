# Paper study viewer

Run the read-only viewer on a settled registry snapshot:

    glitch-lab serve /path/to/registry.sqlite --web-dir ../glitch-web/dist

The Studies index groups imported snapshots by study ID. Native declarations
are listed by registry run ID. Run pages keep the evidence badge, trial count
or archive index, and the live eligibility flag. Keep the imported
content-addressed store at `artifacts/` beside the registry to display its
archived results. Missing or corrupt report artifacts are shown as unavailable.
The server snapshots the registry at startup. The dashboard reads run detail
from `/api/lab/runs/:id` and the hypothesis journal from `/api/lab/funnel`.
Open a run at `/run/:id` or the hypothesis funnel at `/funnel`. Those paths
work with the deployed router. Older `/studies/run/:id` and `/studies/funnel`
links redirect to them. Without `--web-dir`, the server serves the JSON API
and redirects, the two standalone pages below, and the plain-text liveness
endpoint at `/healthz`.
The health endpoint returns `ok` after the snapshot has loaded and follows
the same access checks as viewer pages. Use HEAD to check response headers
without downloading the body. The offline `ideas funnel` and maker competition HTML
exports remain available.

## Coverage and calibration availability

The dashboard uses same-origin HTML links under `/api/lab/*`. Forward those
URLs to Lab with the prefix intact. The pages use the same authentication and
read-only request handling as the JSON endpoints.

Open `/api/lab/coverage` for the dataset catalog's registered time windows,
documented gaps, and archive regime boundaries. Dataset IDs are link targets
from native run cells with a matching registration. The SVG shows the
registered window and the recorded overlays, and the text lists exact gap
durations. Where a registration lacks gap or regime metadata the page
reports it as unavailable. The viewer reads the settled registry metadata
without reopening source recordings.

Open `/api/lab/calibration/<run_id>` from a run to see its score availability. The
current viewer has no registered score report reader and displays
`not computed` for supported runs, with no chart or numeric placeholders.

## Optional completed-outcome metrics

The server accepts the following keys in a completed cell's `metrics`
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
