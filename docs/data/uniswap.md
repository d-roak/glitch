# Uniswap V3 Connector

Real-time swap event streaming from Uniswap V3 pools via Ethereum JSON-RPC WebSocket subscription.

## Connection

- **Protocol**: Ethereum RPC over WebSocket (`eth_subscribe` for logs)
- **Library**: alloy-rs (WS provider, `sol!` macro for ABI types)
- **RPC URL**: user-provided (e.g. Alchemy, Infura, local node)

Unlike CEX connectors that use vendor WebSocket APIs, this connector subscribes to on-chain log events via a standard Ethereum RPC endpoint.

## Swap Event

Subscribes to the Uniswap V3 `Swap` event on configured pool addresses:

```solidity
event Swap(
    address indexed sender,
    address indexed recipient,
    int256 amount0,      // token0 amount (negative = pool sent, positive = pool received)
    int256 amount1,      // token1 amount
    uint160 sqrtPriceX96, // new pool price in Q64.96 format
    int128 liquidity,    // current liquidity
    int24 tick           // current tick
)
```

The `sol!` macro generates Rust types at compile time — no runtime ABI parsing needed.

## Events Emitted

Each swap produces two `MarketEvent`s:

| Event | Purpose | Details |
|-------|---------|---------|
| `Trade` | The swap execution | price from sqrtPriceX96, qty from amount0, `is_buyer_maker` from amount0 sign |
| `QuoteUpdate` | Current pool price | bid = ask = pool price (AMMs have no spread), qty = 0 |

All events tagged with `Venue::Uniswap`.

## Price Conversion

Uniswap V3 stores prices as `sqrtPriceX96 = sqrt(price) * 2^96` where price is in raw token units.

The conversion pipeline:

```
sqrtPriceX96 → f64 → (÷ 2^96)² → raw_price → × 10^(decimals0 - decimals1) → adjusted
                                                                               → invert if configured
                                                                               → Decimal
```

Key functions:
- `sqrt_price_x96_to_decimal(sqrtPriceX96, decimals0, decimals1, invert)` — full conversion
- `uint256_to_f64(v)` — handles U256 → f64 with precision for values > 53 bits
- `i256_abs_to_decimal(v, decimals)` — signed amount → Decimal for quantities

### invert_price

In the USDC/WETH pool, `token0=USDC` and `token1=WETH`. The raw price gives WETH-per-USDC (a tiny number). Setting `invert_price: true` flips it to USDC-per-WETH (the conventional WETH/USDC price).

## Configuration

```rust
DexConfig {
    ws_url: "wss://eth-mainnet.g.alchemy.com/v2/YOUR_KEY".into(),
    chain: Chain::Ethereum,
    pools: vec![PoolConfig {
        pool_address: "0x88e6A0c2dDD26FEEb64F039a2c41296FcB3f5640".into(),
        token0: TokenInfo {
            address: "0xA0b86991c6218b36c1d19D4a2e9Eb0cE3606eB48".into(),
            symbol: "USDC".into(),
            decimals: 6,
        },
        token1: TokenInfo {
            address: "0xC02aaA39b223FE8D0A0e5C4F27eAD9083C756Cc2".into(),
            symbol: "WETH".into(),
            decimals: 18,
        },
        invert_price: true,
    }],
}
```

### Common Pools

| Pool | Address | token0 | token1 | Fee |
|------|---------|--------|--------|-----|
| USDC/WETH | `0x88e6A0c2dDD26FEEb64F039a2c41296FcB3f5640` | USDC (6) | WETH (18) | 0.05% |
| USDC/WETH | `0x8ad599c3A0ff1De082011EFDDc58f1908eb6e6D8` | USDC (6) | WETH (18) | 0.3% |
| WBTC/WETH | `0xCBCdF9626bC03E24f779434178A73a0B4bad62eD` | WBTC (8) | WETH (18) | 0.3% |

Token ordering (token0 < token1 by address) is fixed by the Uniswap factory — you can't choose it. Use `invert_price` to get the conventional quote direction.

## Reconnection

Same strategy as CEX connectors: exponential backoff (1s → 30s), max 10 retries. Reconnects on RPC disconnection or log stream termination.

## Environment Variables

| Variable | Required | Description |
|----------|----------|-------------|
| `ETH_WS_URL` | For feed example | WebSocket RPC endpoint URL |

## Tests

| Test | What It Verifies |
|------|-----------------|
| `test_sqrt_price_x96_to_decimal` | Known mainnet sqrtPriceX96 → expected price range |
| `test_invert_price` | normal × inverted ≈ 1.0 |
| `test_zero_sqrt_price` | Returns `None` for zero input |
| `test_uint256_to_f64` | Edge cases: zero, small, 2^128 |
| `test_swap_to_market_events` | Mock Swap → 2 events with correct venue/symbol/price |
