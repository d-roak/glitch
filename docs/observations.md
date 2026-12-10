# Prospective market observations

Collect one public snapshot across the fixed crypto, commodity, stock and index universe:

```sh
uv run glitch observe --output reports/prospective-004
```

On macOS, `observe.command` runs the same collection after syncing dependencies. It requires `uv` on the launching shell's PATH. It does not read wallet configuration, submit orders or start a background process. Repeating the command records another observation under the same declaration.

For hourly foreground collection, choose an explicit number of samples:

```sh
uv run glitch observe-series --output reports/prospective-004 --samples 2161
```

This records the first sample immediately and at most 2160 further hourly samples (90 days). It stays attached to the terminal; no daemon is installed. Each sample is printed and stored, including partial failures. The final exit code is 2 if any sample was incomplete. Ctrl-C stops collection and preserves finished snapshots. Do not run two collectors for one study.

The schedule uses monotonic time, checks for wall-clock jumps, and stops when a deadline is missed by more than 120 seconds. It never manufactures catch-up observations. Restart at the next expected hourly slot; duplicates, gaps and late samples invalidate the evaluator's continuity evidence. A stopped laptop is not a continuously observed market. Freeze the code while collecting: changed code requires a new study directory.

## What is recorded

The collector declares the market universe, frozen breakout hypothesis and comparison controls before requesting data. A snapshot records book depth, oracle and mark prices, funding context, and recent closed hourly candles with funding history. Component request times are separate: sequential requests are not an atomic market snapshot.

Data validation rejects malformed or crossed books, stale timestamps and inconsistent historical coverage. Failed markets remain in the output. The command exits with status 2 for an incomplete collection; inspect the snapshot's errors before repeating it. A successful collection establishes data availability, not strategy success.

The recorded `diagnostic_warmup_reset_direction` is recomputed from the latest warmup window. It is not a continuous strategy position: a stateful breakout can remain open longer than that window. The [offline forward evaluator](forward.md) replays the observations separately with continuous state and subsequent observed books. It does not use this diagnostic as a persisted position.

## What remains unknown

The public endpoints used by this collector do not supply a verified RWA pricing-session flag. Session state is recorded as unknown; it is not guessed from a weekday or a local clock. Underlying holidays, discovery bounds and transitions need a verified source before session-dependent claims.

The official [oracle description](https://docs.trade.xyz/perpetuals/mechanics/oracle-price.md) switches to internal pricing when external inputs are unavailable. [U.S. stock coverage](https://docs.trade.xyz/perpetuals/markets/stocks/us.md) includes overnight trading; ordinary NYSE hours would misclassify it. Published [holiday schedules](https://docs.trade.xyz/perpetuals/specifications-and-schedules/holiday-closures.md) describe expected closures, not live relayer input health. Those documents do not establish a timestamped pricing-mode API. No authoritative live feed was verified in this implementation.

New declarations freeze the forward evaluator's cost cases, sizing, cadence and code hash before collection. The 90-day horizon and 30 completed candidate positions per market are minimum evidence requirements, not proof of profitability. Offline model output can be inspected before then, but must retain its insufficiency reasons and never grants live eligibility. The unresolved session source and longitudinal evidence remain tracked in [issue 21](https://github.com/glitch-trading/glitch-core/issues/21).

Keep the local declaration and snapshots. Changed code or protocol must use a new declared study rather than silently overwrite the earlier experiment. Runtime output stays under ignored `reports/`; no private account or credential belongs in it.

The first local smoke study, `prospective-001`, recorded partial RWA contexts because its metadata schema omitted deployer fee fields. Its failed snapshot is preserved. The corrected collector starts `prospective-002`; it does not rewrite the earlier declaration.

The corrected local smoke run collected all 11 declared markets with zero failed markets. This includes a valid recent 180-hour S&P 500 window; it does not repair the missing 200-day history in the earlier experiment. The result has `performance_evaluated: false` and `live_eligible: false`.

`prospective-001` and `prospective-002` predate the forward protocol. Preserve them as collection diagnostics; the evaluator rejects them as predeclared performance studies. `prospective-003` introduced the forward protocol. Each study's observation horizon begins at its own declaration, not at the first older study.

The `prospective-003` study's first public smoke on 2026-09-16 captured all 11 markets with no failed components. Offline replay of that single observation succeeded and inferred no fills. Both minimum-evidence checks, `evidence_sufficient`, `consistent_return_demonstrated`, and `live_eligible` were false. All eight RWA markets retained `rwa_pricing_session_unknown`. The local result is `reports/prospective-003-evaluation.json`; it is a software/data check, not a return measurement. No continuous collector was left running.

The 2026-09-17 terminal-funding correction (issue 23) changes frozen accounting code hashes. Current code cannot append to or evaluate `prospective-003`; that rejection is intentional. Preserve the study and its original evaluation. The launcher now targets `prospective-004`, a new directory with a new evidence clock. Do not edit the old declaration to make hashes match. No replacement continuous study was started by the replication work.

Sources: [public information API](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/info-endpoint), [XYZ discovery bounds](https://docs.trade.xyz/perpetuals/mechanics/discovery-bounds.md).
