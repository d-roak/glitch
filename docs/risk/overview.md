# Risk overview

`glitch-risk` is the single gate every order passes through before it reaches a venue. The bot, the future strategy engine, and `glitch-api` all use the same service so a violation has one definition.

## Types

| Type | Lives in | Used by |
|---|---|---|
| `RiskEnvelope` | `risk/src/envelope.rs` | Embedded in every strategy graph; round-trips through serde. |
| `OrderIntent` | `risk/src/intent.rs` | Engine-internal order shape (asset-named). Translated by an aggregator into a venue `OrderRequest`. |
| `SizeSpec`, `IntentKind`, `Tif` | `risk/src/intent.rs` | Subtypes of `OrderIntent`. |
| `AccountState`, `StrategyRiskState` | `risk/src/account.rs` | Shared account-level state read by `RiskService::check`. |
| `RiskService` | `risk/src/pretrade.rs` | Unified entry point. |
| `RiskViolation` | `risk/src/limits.rs` | Single error type for every check kind. |
| `RiskAction` + `spawn_risk_monitor` | `risk/src/monitors.rs` | Async breaker observation → broadcast. |
| `RiskSnapshot` | `risk/src/reports.rs` | Point-in-time view of consumption. |

## Pre-trade flow

```
strategy ─► OrderIntent ─► RiskService::check(&intent, &state)
                              │
                              ├── 1. CircuitBreaker tripped? → reject
                              ├── 2. Account-wide LimitChecker (notional / open / daily loss)
                              ├── 3. Per-strategy envelope (leverage / notional % / concurrent / rate / cooldown)
                              └── on Ok: push timestamp, set last_action_at
```

On any violation no state is mutated.

## RiskEnvelope shape

| Field | Semantics | Bounds |
|---|---|---|
| `max_notional_pct_portfolio` | single-position cap as fraction of declared portfolio | `(0, 1]` |
| `max_leverage` | account leverage cap | `[1, 100]` |
| `max_concurrent_positions` | distinct symbols with non-zero net qty | `> 0` |
| `max_orders_per_minute` | sliding 60s window | `> 0` |
| `stop_loss_pct` | auto-attached SL fraction | `(0, 1]` |
| `take_profit_pct` | auto-attached TP fraction | `(0, 10]` |
| `cooldown_seconds` | minimum gap between actions | unbounded |

All fields are optional. A missing field is unenforced for that strategy (account-wide caps still apply).

## Violation kinds

`RiskViolation` (in `risk/src/limits.rs`) covers:

- `PositionSizeExceeded`, `OpenPositionLimitExceeded`, `DailyLossLimitExceeded`, `MissingPrice` — account-wide caps.
- `LeverageExceeded`, `PerStrategyNotionalExceeded`, `PerStrategyConcurrentExceeded`, `OrderRateExceeded`, `CooldownActive` — per-strategy envelope.
- `CircuitBreakerTripped(BreakerTrip)` — wraps the breaker's own reason.
- `InvalidEnvelope(EnvelopeError)` — surfaces a bad envelope through the same enum.
- `MissingStrategyState`, `MissingLimitPrice` — caller-side mistakes.

## Bot wiring (`data/examples/bot.rs`)

When execution is enabled, the bot constructs a `RiskService` + `AccountState` that share the broker's `PositionMonitor`. A synthetic `"tui"` strategy is registered with a permissive envelope. Every `TuiAction::PlaceOrder` builds an `OrderIntent`, calls `RiskService::check`, and only proceeds on `Ok`.

The polymarket broker keeps its own `LimitChecker` + `CircuitBreaker` as defense-in-depth.

## API wiring (`api/src/routes/strategies.rs`)

`POST /v1/strategies` extracts `ir["risk"]`, deserializes to `RiskEnvelope`, and calls `RiskService::validate_envelope` before persisting. Missing or out-of-bounds envelopes return 400.

## Async monitor

`spawn_risk_monitor(monitor, breaker, interval) -> (JoinHandle, broadcast::Receiver<RiskAction>)` polls the circuit breaker at `interval`. On trip it broadcasts `RiskAction::Halt`. `Close` / `Reduce` variants are reserved for future per-position drawdown detection.

## Reports

`RiskSnapshot::capture(&AccountState).await` returns a serializable snapshot of:

- portfolio equity, daily P&L, open position count
- per-strategy envelope + orders-in-last-minute + last action timestamp

Future API surfaces (`GET /v1/risk/snapshot`) will serve this directly.

## Out of scope (today)

- Removing the broker-embedded `LimitChecker`/`CircuitBreaker`. Defense-in-depth stays until more brokers exist.
- Persisting snapshots. Capture-and-serve only.
- `RiskAction::Reduce` / `RiskAction::Close` emission. Reserved.
- Cross-strategy state aggregation (multi-account, shared portfolio).
