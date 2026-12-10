# Polymarket synthetic diagnostics

Run date: 2026-09-17. Protocol: [issue #35](https://github.com/glitch-trading/glitch-core/issues/35). This is an accounting experiment with invented inputs, not a strategy backtest. No market prices or wallet returns were observed.

Command:

```sh
uv run glitch research-polymarket --output reports/polymarket-scenarios-001.json
```

The local JSON records 60 successful invariant checks: 5 cases × BTC/ETH/SOL × 5m/15m/1h/4h. Repetition across contract shapes tests coverage; it is not 60 independent trading observations. The generator fixes a synthetic 100 opening strike and ample displayed depth. Every contract ID and rule hash is synthetic.

| Case | Result | Remark |
| --- | --- | --- |
| Buy 5 Up and 5 Down at 0.49 each | Cost 5.074940; payout floor 5; rejected | The apparent two-cent discount disappears after fees. |
| Buy 5 Up and 5 Down at 0.45 each | Cost 4.673260; conditional net floor 0.326740 | Requires both legs. These invented quotes are not evidence that such an opportunity exists. |
| Ordered strikes 100 and 101, identical terminal event, both asks 0.45 | Same conditional net floor, 0.326740 | Fails if oracle, terminal time or compatible tie rules cannot be verified. |
| Futures 100.5, oracle 100.4, strike 100, 280 seconds remaining | Assumed probability range approximately 0.6048–0.9945 | Uses absolute volatility 0.03 per square-root second and explicit uncertainty allowances. This is not a confidence interval learned from outcomes. |
| Equal-clip entry ladder at 0.50 with supplied probability bounds 0.8–0.9 | Three 5-share clips; total cost 7.762500; fourth refused | Fresh decisions 60 seconds apart satisfy successively higher minimum edges. No doubling or loss-recovery rule. |

The displayed probability example is the 5-minute case; the full report records each horizon separately. Ladder probability bounds are deliberately supplied to test the controller independently of the scenario model. They are not model predictions or evidence of an 80% win rate.

No realized PnL, observed opportunity count, calibrated success rate or live eligibility is reported. Direct international Polymarket discovery and eligibility requests returned HTTP 451. Live book capture, authoritative strike mapping and cost reconciliation remain unavailable here.

See [the implementation guide and primary research sources](../polymarket.md) for contract changes, fee assumptions and execution limits. Preserve the JSON with its source hashes; do not overwrite an old report after changing the code.
