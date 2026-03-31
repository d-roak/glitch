# Risk Circuit Breaker — Operator Runbook

**Scope:** Polymarket prediction market trading  
**Owner:** Risk Manager  
**Escalation:** CTO → CEO

---

## What Is the Circuit Breaker?

The circuit breaker is a hard stop embedded in the trading process. Once tripped, it blocks all new order submissions and generates emergency close orders for open positions. It does **not** reset automatically — an operator must explicitly reset it after human review.

There are two independent conditions that can trip the breaker:

| Condition | Parameter | Default (dev) | Production |
|-----------|-----------|---------------|------------|
| Daily drawdown | `RISK_CB_DRAWDOWN_PCT` | 10% | 5% |
| Single-position concentration | `RISK_CB_CONCENTRATION_PCT` | 25% | 15% |

Both are computed relative to `RISK_CB_BANKROLL_USD`.

### Daily Drawdown

Tripped when: `(today's realized loss / bankroll) × 100 ≥ RISK_CB_DRAWDOWN_PCT`

Example at production settings: a $50 loss on a $1,000 bankroll = 5% → breaker trips.

### Position Concentration

Tripped when: `(position notional / bankroll) × 100 ≥ RISK_CB_CONCENTRATION_PCT`

Example at production settings: a $150 position on a $1,000 bankroll = 15% → breaker trips.

---

## Pre-Trade Limits (Separate from Circuit Breaker)

The `LimitChecker` enforces these hard limits before any order reaches the exchange:

| Limit | Dev | Prod |
|-------|-----|------|
| Max single position notional | $50 | $50 |
| Max open positions | 5 | 3 |
| Max daily realized loss | $100 | $50 |

These fire before the order is submitted and return an error to the caller — no order reaches the exchange when violated.

---

## How to Inspect Current State

### 1. Check the tracing logs for a trip event

Circuit breaker trips emit a `tracing::error!` event with the field `reason`. Search logs:

```
level=ERROR reason="daily drawdown ... CIRCUIT BREAKER TRIPPED"
level=ERROR reason="position concentration ... CIRCUIT BREAKER TRIPPED"
```

### 2. Inspect running process state

The `CircuitBreaker` struct exposes `is_tripped() -> bool`. If the trading binary exports metrics via Prometheus (`:9000/metrics`), look for a `risk_circuit_breaker_tripped` gauge.

### 3. Check the position monitor

The `PositionMonitor` tracks `daily_pnl()` and per-symbol positions. Use the Grafana dashboard (if configured) or the TUI (`visualization/tui/`) to view live state.

---

## How to Manually Reset

**Never reset without reviewing what triggered the breaker.**

1. Identify the trip reason from logs (drawdown or concentration, the exact amounts).
2. Verify the root cause — data error, strategy bug, market dislocation, etc.
3. If caused by a code or data bug: fix the bug before resetting.
4. Get written approval from the CTO (or CEO if CTO is unavailable).
5. Call `CircuitBreaker::reset()` in the running process:
   - Via a dedicated admin endpoint (if implemented) or
   - By restarting the process with the breaker starting in un-tripped state.
6. Log the reset action with timestamp, operator name, reason, and approval reference.

**Hard rule:** No override without explicit written sign-off from the CTO.

---

## Emergency Position Close

When the breaker trips, `emergency_close_orders()` generates opposing GTC limit orders at each position's average cost basis. The caller is responsible for:

1. Cancelling all open (pending) orders first.
2. Submitting the emergency close orders.
3. Verifying fills before declaring the book flat.

In a dry-run / paper trading environment, these orders are logged but not submitted.

---

## Risk Parameters — Version History

Changes to risk parameters require CTO sign-off. Record all changes here:

| Date | Parameter | Old Value | New Value | Reason | Approved by |
|------|-----------|-----------|-----------|--------|-------------|
| 2026-04-01 | Initial values set | — | See config/prod.toml | Paper trading launch | CTO |

---

## Escalation Path

1. **Circuit breaker trips** → Risk Manager notified immediately via log alert.
2. **Risk Manager** reviews logs, determines root cause, prepares reset recommendation.
3. **CTO** reviews and provides written sign-off to reset.
4. **CEO** involved if: (a) loss exceeds 20% of bankroll, (b) system compromise suspected, or (c) CTO is unavailable.

Do not reset the breaker without completing escalation steps 2–3 first.
