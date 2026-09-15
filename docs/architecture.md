# Architecture

The active system has one venue and one execution route.

```text
Hyperliquid public API → data validation → immutable local dataset
                                      → strategy → backtest
Hyperliquid account + orders → account snapshot → risk check → execution journal → SDK submission
                                                                  ↓
                                                          exchange reconciliation
```

`data` validates source data before it becomes research input. `strategy` creates target exposures using only past bars. `backtest` simulates the documented accounting model. `risk` verifies any requested order against the latest exchange account and quote snapshot. `execution` persists an intent before signing; it does not repeat an ambiguous request.

The exchange response and account state take precedence over local state. A process halt, stale snapshot, unknown order result or reconciliation mismatch stops new exposure. A valid reduce-only exit remains permitted.
