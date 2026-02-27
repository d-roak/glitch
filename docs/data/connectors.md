# Connector Traits

## Exchange (CEX)

Defined in `data/src/exchange.rs`. Used by Binance and Polymarket.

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

Defined in `data/src/dex.rs`. Used by UniswapV3. Separate from `Exchange` because DEXs need RPC URLs, chain identification, and pool-level configuration rather than symbol strings.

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

For a **CEX**: implement `Exchange` on a new struct in `data/src/vendors/`.

For a **DEX**: implement `DexConnector`. The trait is ready for SushiSwap, Curve, PancakeSwap, etc. — each just needs its own event decoding logic.

In both cases:
1. Create a new file in `data/src/vendors/`
2. Implement the trait
3. Add the module to `vendors/mod.rs`
4. Re-export from `data/src/lib.rs`
