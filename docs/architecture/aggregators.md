# Aggregators

The aggregator is the layer between low-level venue connectors and the strategy engine. It lets a strategy say "buy BTC 10×" without naming a venue, and lets it subscribe to "BTC price" without knowing which CEX or DEX is providing it.

Crate: `glitch-aggregator` (new). Sits on top of the existing `glitch-data-*` and `glitch-execution-*` crates. Shared types live in `glitch-core`.

## What it does

1. **Symbol normalization.** Maps user-facing identifiers (`BTC`, `ETH-PERP`, a Polymarket slug) to one or more venue-specific identifiers. The mapping is a versioned table, not heuristic guesswork.
2. **Best-source selection for data.** For an asset like `BTC`, picks the data feed by policy: best liquidity, lowest latency, configured preference. Streams a single normalized `MarketEvent`.
3. **Order routing.** Given an `OrderIntent` (asset, side, size, leverage, optional venue hint), picks the venue and broker, computes venue-specific size and limit, and submits via the appropriate `Broker`.
4. **Universe management.** Maintains the user-visible asset universe per venue family (spot, perp, prediction markets) and exposes it to the webapp.

## What it does **not** do

- It is not a smart-order-router across multiple venues for a single fill. (Out of scope until v2.)
- It does not own positions or risk. That's `glitch-risk`.
- It does not fan out the same trade to multiple venues.

## Data path

```
   ┌──────────────┐  ┌──────────────┐  ┌──────────────┐
   │ glitch-data- │  │ glitch-data- │  │ glitch-data- │
   │   binance    │  │  polymarket  │  │   uniswap    │
   └──────┬───────┘  └──────┬───────┘  └──────┬───────┘
          │                 │                 │
          ▼                 ▼                 ▼
       broadcast::Sender<MarketEvent>  ──────────────────┐
                                                          │
                                  ┌─────────────────────┐ │
                                  │ glitch-aggregator   │◄┘
                                  │  • symbol map       │
                                  │  • venue picker     │
                                  │  • renames events   │
                                  └──────────┬──────────┘
                                             │
                            broadcast::Sender<AggregatedEvent>
                                             │
                                             ▼
                                  Strategy engine subscribers
```

`AggregatedEvent` is a thin wrapper over `MarketEvent` that adds the user-facing asset name (`BTC`) and a `venue_used` field for observability.

The engine subscribes per-asset, not per-venue. The aggregator translates `"BTC"` into the configured venue's symbol, ensures the underlying connector is running, and re-emits its events under the user-facing name.

## Order path

```
Strategy-graph action  ──► OrderIntent ──► Aggregator route ──► Broker.place_order()
                            │                  │
                            │                  ├── chooses venue (asset + policy)
                            │                  ├── computes size in venue units (decimals, tick size, lot)
                            │                  ├── attaches limit price (mid ± slippage budget)
                            │                  └── tags request with intent_id for trace
                            │
                            └─ pre-trade-check by glitch-risk
```

`OrderIntent` is engine-internal and lives in `glitch-risk` (re-exported from `glitch-aggregator`):

```rust
pub struct OrderIntent {
    pub strategy_id: StrategyId,
    pub asset: String,          // user-facing name; aggregator pairs it with Universe via the symbol map
    pub side: Side,
    pub size: SizeSpec,         // NotionalUsd, BaseQty, PctPortfolio
    pub leverage: Option<u32>,
    pub kind: IntentKind,       // OpenPosition, ClosePosition, LimitOrder, ...
    pub venue_hint: Option<Venue>,
    pub limit: Option<Decimal>,
    pub time_in_force: Tif,
}
```

`AssetRef { name, universe }` is the typed wrapper exported by `glitch-aggregator`; today the `OrderIntent.asset` field is still a `String` keyed into the symbol map. The aggregator turns the intent into a venue-specific `OrderRequest` (see `execution/src/lib.rs`).

### Implementation note — Phase 2

- Symbol map loaded from `config/symbols.toml`.
- One routing policy ("prefer configured venue, fall back through list"); `OrderIntent.venue_hint` always wins.
- Size conversion: `BaseQty` passes through; `NotionalUsd` divides by a caller-supplied `RefPriceFn`; `PctPortfolio` is rejected at the aggregator and must be resolved upstream.
- `Tif::Ioc` is mapped to `ExecOrderType::Fak` since the execution layer does not yet model IOC.
- `tick_size` / `lot_size` / `min_qty` are loaded but **not yet applied** in routing — venue rounding lands with Phase 3.

## Asset universes

Three universes are first-class:

| Universe | Example assets | Venue family |
|---|---|---|
| `Spot` | `BTC`, `ETH`, `SOL`, `USDC` | CEX spot, DEX swaps |
| `Perp` | `BTC-PERP`, `ETH-PERP` | CEX derivatives, on-chain perps |
| `PredictionMarket` | resolves by slug + outcome | Polymarket, future markets |

Each universe has its own routing policy and risk semantics (leverage only applies to `Perp`; `PredictionMarket` orders have outcome and resolution metadata).

## Configuration

User-level configuration (per webapp account) selects venue policies and credentials:

```toml
[aggregator.spot]
preferred_venues = ["binance", "uniswap"]
fallback = "binance"

[aggregator.perp]
preferred_venues = ["binance"]
max_slippage_bps = 50

[aggregator.prediction]
preferred_venues = ["polymarket"]
```

Internal users can override per-strategy in the strategy graph via `venue_hint`.

## Adding a venue

1. Implement the connector crate under `data/` and (if executable) `execution/`.
2. Add the venue to `glitch-aggregator`'s symbol map (`config/symbols.toml`).
3. Add routing policy entries for the universes it serves.
4. Document venue quirks under `docs/data/<venue>.md` and `docs/execution/<venue>.md`.

No engine or webapp changes are required to onboard a venue that fits an existing universe.

## Observability

- Per-asset bid/ask/mid metrics tagged with `venue_used`.
- Per-intent route logs (intent_id, chosen venue, computed size, slippage budget).
- Webapp surfaces "the order on BTC routed to Binance at 64,235 with 8 bps slippage" rather than venue-internal mechanics.
