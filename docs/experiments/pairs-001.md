# Relative-value trial 001

No pair qualified for paper trading. The two crypto models failed the predeclared reversion-speed gate. The two RWA pairs failed the candle-liquidity gate. There are no simulated trade returns or win rates to report, and no exchange orders were placed.

## Protocol and provenance

The historical window is September 2, 2026, 05:00 UTC through September 16, 2026, 05:00 UTC. All seven markets supplied 4032 five-minute candles and 336 hourly funding records. The sequential collector made 23 public requests, below its 50-attempt ceiling, with no HTTP 429 responses. Its shared local limit was 240 weighted units per rolling minute.

The [frozen declaration and collection manifest](pairs-001-provenance.json) retain the protocol, implementation hashes, dataset hashes and metadata hashes. Original datasets and full reports are in the ignored local directory `reports/pairs-001/`. The [operating guide](../relative-value.md) describes the accounting and request limits.

The training segment contains 2412 bars (201 hours). Validation contains 804 bars (67 hours), and holdout contains 816 bars (68 hours). The log-price hedge fit uses training only. No pair, coefficient threshold, cost budget or time window was selected after seeing these results. This history overlaps earlier hourly research and is exploratory, not new prospective evidence.

## All attempted pairs

| Pair | Result | Observation | Remark |
| --- | --- | --- | --- |
| BTC / ETH | Model rejected | Training residual half-life: 718.66482 bars, about 59.9 hours | Too slow for the declared 1–12-bar half-life gate. No validation or holdout trades were simulated. |
| ETH / SOL | Model rejected | Training residual half-life: 123.58155 bars, about 10.3 hours | Also outside the declared 5–60-minute reversion range. No validation or holdout trades were simulated. |
| xyz:SP500 / xyz:XYZ100 | Untestable with this fill model | XYZ100 has 1 zero-volume or zero-trade candle; SP500 has 0 | One observed inactive interval is enough to reject an assumption of uninterrupted executable bars. |
| xyz:GOLD / xyz:SILVER | Untestable with this fill model | Gold has 8 zero-volume or zero-trade candles; silver has 44 | Requires explicit session and no-fill behavior before an execution-based performance claim. |

AR(1) half-life is a training diagnostic, not an expected holding time, a stationarity test or a forecast. Related crypto markets did not supply the fast residual reversion assumed by this particular model. This result does not prove that every relative-value strategy fails.

The RWA failures concern executable-data assumptions, not demonstrated trading losses. Dropping inactive bars or filling their prices forward would change the meaning of a five-minute holding period and hide execution gaps. A later session-aware experiment needs a declared no-fill policy, funding and position aging across gaps, and independent pricing-session evidence.

Do not stretch the 12-bar gate to admit the observed crypto fits or remove the RWA checks to manufacture a passing result. A different horizon or model would be a new hypothesis, requiring its own declaration and new evidence. Fees did not cause this trial's rejection: model and liquidity gates fired before trading began.

## Verification

`just verify` passed with 650 tests, Ruff formatting/lint, strict mypy and package build. `just audit` reported no known dependency vulnerabilities; the local project is not a PyPI package and was skipped by the registry audit.

The complete saved experiment reproduced with:

```sh
uv run glitch research-pairs --output reports/pairs-001 --replay
```

Replay compared all reports against fresh offline calculations. The shared request-state file had the same SHA-256 before and after replay; offline regression tests also forbid the network call boundary. No data was refreshed or report overwritten.

Review found and fixed two new-engine cases before collection: relationship breaks now cancel pending entries and disable the whole segment, and terminal exits occur at the last covered open to avoid an uncovered funding boundary. The separate older single-asset simulator needs the terminal-funding correction tracked in [issue 23](https://github.com/glitch-trading/glitch-core/issues/23); this trial does not use that simulator. Implementation and evidence are tracked in [issue 22](https://github.com/glitch-trading/glitch-core/issues/22).
