# Strategy graph

The strategy graph is the canonical, serializable description of a trading strategy. Every strategy authored in the webapp — no-code or Python — compiles to the same graph. The engine only knows how to run graphs.

## Goals

- **One representation** for all user-authored strategies, regardless of authoring surface.
- **Statically inspectable** — we can render the graph, lint it, estimate risk, and reject obviously broken strategies before any data flows.
- **Deterministic replay** — given the same data and seed, the interpreter produces the same orders. Backtests and live runs share an interpreter.
- **Versioned** — strategy-graph documents include a schema version so we can evolve safely.

## Shape

A strategy is a directed acyclic graph of typed nodes plus a risk envelope and a schedule.

```jsonc
{
  "schema_version": "1.0.0",
  "name": "btc-drawdown-buy",
  "schedule": { "type": "on_event" },
  "risk": {
    "max_notional_pct_portfolio": 0.05,
    "max_leverage": 10,
    "max_concurrent_positions": 1,
    "stop_loss_pct": 0.08,
    "take_profit_pct": 0.15
  },
  "nodes": [
    { "id": "p_btc", "kind": "source",   "venue": "auto", "asset": "BTC", "field": "price" },
    { "id": "high1h", "kind": "indicator", "fn": "rolling_max", "input": "p_btc", "window": "1h" },
    { "id": "drop",  "kind": "indicator", "fn": "pct_change_from", "input": "p_btc", "ref": "high1h" },
    { "id": "trig",  "kind": "condition", "op": "lt", "input": "drop", "value": -0.10 },
    { "id": "buy",   "kind": "action", "trigger": "trig",
      "action": "open_position",
      "side": "buy",
      "asset": "BTC",
      "size": { "pct_portfolio": 0.05 },
      "leverage": 10 }
  ]
}
```

### Node kinds

| Kind | Purpose | Examples |
|---|---|---|
| `source` | Reference to an aggregated data feed | `price`, `bid`, `ask`, `mid`, `volume`, `funding_rate`, `polymarket_market(slug, side)` |
| `indicator` | Pure function over sources / other indicators | `sma`, `ema`, `rolling_max`, `pct_change`, `pct_change_from`, `zscore`, `crossover` |
| `condition` | Boolean predicate over numeric inputs | `lt`, `gt`, `between`, `crosses_above`, `crosses_below`, `and`, `or`, `not` |
| `action` | Order intent gated by a condition | `open_position`, `close_position`, `place_order`, `cancel_all`, `set_stop`, `set_take_profit` |
| `timer` | Scheduling primitive | `every(interval)`, `at(time)`, `after(condition, delay)` |
| `var` | Strategy-local state | counters, flags, last-trade-time |

Nodes are typed: a `condition` requires numeric inputs, an `action` requires a `condition` or `timer` trigger.

### Risk envelope

First-class on every strategy. The engine refuses to start a strategy without it. Fields the engine enforces:

- `max_notional_pct_portfolio` — single-position cap as % of declared portfolio.
- `max_leverage`
- `max_concurrent_positions`
- `max_orders_per_minute`
- `stop_loss_pct`, `take_profit_pct` — auto-attached to opened positions if set.
- `cooldown_seconds` — minimum gap between actions firing.

Risk constraints flow into [glitch-risk](../runbooks/just.md) pre-trade checks. A user can not place an order that violates them; the engine cancels the action and emits a log event.

### Schedule

- `on_event` — node graph re-evaluates whenever any referenced `source` updates. Default.
- `on_interval` — re-evaluate every N seconds/minutes.
- `on_timer` — fire from `timer` nodes.

### Sources

`source` nodes name an asset and a field — never a specific venue, unless the user opts in. The aggregator resolves `asset: "BTC"` to the best venue per the user's policy (best price, lowest fee, configured preference). See [aggregators.md](aggregators.md).

For prediction markets, sources address a market by slug + outcome:

```jsonc
{ "id": "no_btc_10m", "kind": "source",
  "venue": "polymarket",
  "market": { "slug": "btc-above-80k-2026-05-12-10am", "outcome": "no" },
  "field": "ask" }
```

## Authoring surfaces

### No-code (visual blocks)

The webapp editor is a typed graph editor. Blocks correspond 1:1 with node kinds. The editor:

- Validates types at edit time (you can't wire a `source` price into a `condition`'s boolean input).
- Renders the strategy-graph JSON as you build.
- Round-trips: load any strategy graph, edit it, export it.

The frontend serializes directly to the strategy-graph JSON above and `POST /strategies` to the API.

### Python (declarative SDK)

A Python SDK whose functions emit strategy-graph nodes — same idea as building a Keras graph.

```python
from glitch_sdk import Strategy, sources, indicators as ind, actions as act

s = Strategy(name="btc-drawdown-buy")
s.risk(max_notional_pct=0.05, max_leverage=10, stop_loss_pct=0.08)

price  = sources.price("BTC")
high1h = ind.rolling_max(price, window="1h")
drop   = ind.pct_change_from(price, ref=high1h)

s.when(drop < -0.10).do(
    act.open_position(asset="BTC", side="buy",
                      size_pct_portfolio=0.05, leverage=10)
)

s.publish()  # serializes to the strategy graph and POSTs to /strategies
```

Operator overloads on SDK return-types produce `condition` nodes. The SDK never executes user code at runtime — only at strategy-definition time, to build the graph.

### Python (procedural sandbox)

For users who want loops, helpers, or imported libraries, we provide a sandbox runtime. User code runs in an isolated process and calls into the engine through a narrow bridge whose surface is exactly the strategy-graph action set:

```python
# user-uploaded code
import glitch as g

while True:
    price = g.price("BTC")              # blocks until next update
    if price.drawdown_from_high("1h") < -0.10:
        g.open_position("BTC", side="buy",
                        size_pct_portfolio=0.05, leverage=10)
```

The bridge:
- Runs in a child process or Wasm sandbox; no filesystem or network.
- Enforces CPU and memory caps.
- Translates every call into the same primitives the interpreter uses.
- Records executed primitives as an "effective graph trace" so we can show users what actually ran.

Strategies built this way are still subject to the same risk envelope, declared via a top-of-file decorator or a `glitch.toml` sidecar.

## Engine internals

```
strategy graph JSON ─► validator ─► planner ─► interpreter ─┬─► aggregator (data + orders)
                                                             └─► risk (pre-trade)
```

- **Validator** — schema check, type check, cycle check, risk-envelope check.
- **Planner** — topologically sorts nodes, identifies which sources need to be subscribed, materializes indicator state.
- **Interpreter** — event-driven. On each input update from the aggregator, pushes the new value through dependent indicators, evaluates conditions, fires actions whose triggers transition false→true (or per schedule).
- **Risk pre-trade** — every action becomes an `OrderIntent`; risk checks it against the envelope and live state before becoming an `OrderRequest` to a `Broker`.

The interpreter is identical for backtests and live runs. Only the data source differs (historical vs aggregator stream).

## Versioning

- `schema_version` in every document.
- Engine accepts a range of versions, migrates older documents on read.
- Breaking changes require a new major version and an explicit migration step exposed to the webapp.

## Open questions (track in roadmap)

- How do we expose user-defined indicator functions safely? Probably restrict to a curated library at first.
- Cross-strategy state (shared portfolio view) — single account model first, multi-account later.
- Per-strategy backtest hooks (warmup periods, simulated slippage models).

See [../roadmap.md](../roadmap.md) for the phased rollout.
