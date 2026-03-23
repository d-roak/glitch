# Execution Crate Overview

`glitch-execution` defines the `Broker` trait for order management and provides venue-specific implementations. Currently supports Polymarket.

## Architecture

```
Strategy / App
      ↓
  Broker trait (place_order, cancel_order, cancel_all, get_open_orders)
      ↓
  ┌────────────────────────────┐
  │ glitch-execution-polymarket │
  │  ├── auth (L2 HMAC-SHA256) │
  │  ├── client (Broker impl)  │
  │  ├── heartbeat (5s loop)   │
  │  └── ws (user WebSocket)   │
  └────────────────────────────┘
      ↓
  Polymarket CLOB API
```

## Broker Trait

Defined in `execution/src/lib.rs`:

```rust
#[async_trait]
pub trait Broker: Send + Sync {
    fn venue(&self) -> Venue;
    async fn place_order(&self, order: OrderRequest) -> Result<OrderResponse, ExecutionError>;
    async fn cancel_order(&self, order_id: &str) -> Result<(), ExecutionError>;
    async fn cancel_all(&self) -> Result<(), ExecutionError>;
    async fn get_open_orders(&self) -> Result<Vec<OpenOrder>, ExecutionError>;
}
```

### Order Types

| Type | Enum | Behavior |
|------|------|----------|
| GTC | `ExecOrderType::Gtc` | Rests on book until filled or cancelled |
| GTD | `ExecOrderType::Gtd` | Active until expiration timestamp |
| FOK | `ExecOrderType::Fok` | Fill entirely immediately or cancel |
| FAK | `ExecOrderType::Fak` | Fill what's available, cancel rest |

## Polymarket Broker

Crate: `glitch-execution-polymarket`

### Setup

```rust
use glitch_execution_polymarket::{PolymarketBroker, types::*};

let config = PolymarketConfig::polygon(
    std::env::var("PRIVATE_KEY").unwrap(),
    ApiCredentials {
        api_key: std::env::var("POLY_API_KEY").unwrap(),
        secret: std::env::var("POLY_SECRET").unwrap(),
        passphrase: std::env::var("POLY_PASSPHRASE").unwrap(),
    },
    std::env::var("POLY_FUNDER").unwrap(),
);

let mut broker = PolymarketBroker::new(config);
broker.start_heartbeat(); // critical — keeps orders alive
```

### Heartbeat

Polymarket cancels all open orders if no heartbeat is received within ~15s. The heartbeat task sends a POST to `/v1/trade/heartbeat` every 5s and tracks the `heartbeat_id` returned by the server.

### User WebSocket

Connects to `wss://ws-subscriptions-clob.polymarket.com/ws/user` with API credentials. Streams order and trade lifecycle events:

- **Order events**: PLACEMENT, UPDATE, CANCELLATION
- **Trade events**: MATCHED → MINED → CONFIRMED / FAILED

### Authentication

- **L1**: EIP-712 signing for credential derivation (wallet ownership proof)
- **L2**: HMAC-SHA256 request signing using API credentials (all trade endpoints)

## Crate Structure

```
execution/
├── src/
│   ├── lib.rs          Broker trait, OrderRequest, OrderResponse, OpenOrder
│   └── error.rs        ExecutionError
└── polymarket/
    └── src/
        ├── lib.rs       Module root
        ├── auth.rs      L2 HMAC-SHA256 signing
        ├── client.rs    PolymarketBroker (Broker impl)
        ├── heartbeat.rs Background heartbeat task
        ├── types.rs     Config, signed orders, API responses
        └── ws.rs        Authenticated user WebSocket
```
