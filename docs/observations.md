# Prospective market observations

Collect one public snapshot across the fixed crypto, commodity, stock and index universe:

```sh
uv run glitch observe --output reports/prospective-002
```

On macOS, `observe.command` runs the same collection after syncing dependencies. It requires `uv` on the launching shell's PATH. It does not read wallet configuration, submit orders or start a background process. Repeating the command records another observation under the same declaration.

## What is recorded

The collector declares the market universe, frozen breakout hypothesis and comparison controls before requesting data. A snapshot records book depth, oracle and mark prices, funding context, and recent closed hourly candles with funding history. Component request times are separate: sequential requests are not an atomic market snapshot.

Data validation rejects malformed or crossed books, stale timestamps and inconsistent historical coverage. Failed markets remain in the output. The command exits with status 2 for an incomplete collection; inspect the snapshot's errors before repeating it. A successful collection establishes data availability, not strategy success.

The recorded `diagnostic_warmup_reset_direction` is recomputed from the latest warmup window. It is not a continuous strategy position: a stateful breakout can remain open longer than that window. A future evaluator must replay chronological observations with persistent state and recorded arrival quotes before reporting paper returns.

## What remains unknown

The public information API does not supply a reliable RWA pricing-session flag. Session state is recorded as unknown; it is not guessed from a weekday or a local clock. Underlying holidays, discovery bounds and transitions need a verified source before session-dependent claims.

The declaration requires a prospective observation period and sufficient completed trades before evaluation. The collector has no fill simulator or P&L calculation, so it cannot satisfy those requirements by itself. It never grants live eligibility. The broader evidence work remains tracked in [issue 21](https://github.com/glitch-trading/glitch/issues/21).

Keep the local declaration and snapshots. Changed code or protocol must use a new declared study rather than silently overwrite the earlier experiment. Runtime output stays under ignored `reports/`; no private account or credential belongs in it.

The first local smoke study, `prospective-001`, recorded partial RWA contexts because its metadata schema omitted deployer fee fields. Its failed snapshot is preserved. The corrected collector starts `prospective-002`; it does not rewrite the earlier declaration.

The corrected local smoke run collected all 11 declared markets with zero failed markets. This includes a valid recent 180-hour S&P 500 window; it does not repair the missing 200-day history in the earlier experiment. The result has `performance_evaluated: false` and `live_eligible: false`.

Sources: [public information API](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/info-endpoint), [XYZ discovery bounds](https://docs.trade.xyz/perp-mechanics/discovery-bounds).
