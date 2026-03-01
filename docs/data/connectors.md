# Connector Traits

## Exchange (CEX)

Defined in `glitch-data-core` (`data/core/src/exchange.rs`). Used by Binance and Polymarket.

```rust
pub struct ConnectorConfig {
    pub symbols: Vec<String>,  // e.g. ["btcusdt", "ethusdt"]
}

pub trait Exchange: Send + Sync {
    fn name(&self) -> &str;
    fn start(
        &self,
        config: ConnectorConfig,
        tx: broadcast::Sender<MarketEvent>,
    ) -> JoinHandle<Result<(), DataError>>;
}
```

Usage:

```rust
let binance = Binance;
let handle = binance.start(
    ConnectorConfig { symbols: vec!["btcusdt".into()] },
    tx,
);
```

## DexConnector (DEX)

Defined in `glitch-data-core` (`data/core/src/dex.rs`). Used by UniswapV3. Separate from `Exchange` because DEXs need RPC URLs, chain identification, and pool-level configuration rather than symbol strings.

```rust
pub struct TokenInfo {
    pub address: String,    // 0x-prefixed hex
    pub symbol: String,     // e.g. "WETH"
    pub decimals: u8,       // e.g. 18
}

pub struct PoolConfig {
    pub pool_address: String,
    pub token0: TokenInfo,
    pub token1: TokenInfo,
    pub invert_price: bool,  // true = show token1/token0
}

pub struct DexConfig {
    pub ws_url: String,      // RPC WebSocket URL
    pub chain: Chain,        // Ethereum, Arbitrum, etc.
    pub pools: Vec<PoolConfig>,
}

pub trait DexConnector: Send + Sync {
    fn name(&self) -> &str;
    fn start(
        &self,
        config: DexConfig,
        tx: broadcast::Sender<MarketEvent>,
    ) -> JoinHandle<Result<(), DataError>>;
}
```

The public API uses `String` for addresses (not alloy types) so consumers don't need alloy as a dependency.

Usage:

```rust
let uniswap = UniswapV3;
let handle = uniswap.start(
    DexConfig {
        ws_url: "wss://eth-mainnet.g.alchemy.com/v2/KEY".into(),
        chain: Chain::Ethereum,
        pools: vec![PoolConfig {
            pool_address: "0x88e6A0c2dDD26FEEb64F039a2c41296FcB3f5640".into(),
            token0: TokenInfo { address: "0xA0b8...".into(), symbol: "USDC".into(), decimals: 6 },
            token1: TokenInfo { address: "0xC02a...".into(), symbol: "WETH".into(), decimals: 18 },
            invert_price: true,
        }],
    },
    tx,
);
```

## Adding a New Connector

For a **CEX**: implement `Exchange` in a new crate under `data/` (e.g. `data/kraken/`).

For a **DEX**: implement `DexConnector` in a new crate under `data/` (e.g. `data/sushiswap/`).

In both cases:
1. Create a new crate directory under `data/` (e.g. `data/kraken/`)
2. Add `Cargo.toml` with `glitch-data-core` dependency
3. Implement the trait in `src/lib.rs`
4. Add the crate to the workspace `members` and `[workspace.dependencies]` in root `Cargo.toml`
5. Re-export from `data/src/lib.rs` (umbrella crate)
