use alloy::primitives::{Address, I256, U160, U256};
use alloy::providers::{Provider, ProviderBuilder, WsConnect};
use alloy::rpc::types::Filter;
use alloy::sol;
use alloy::sol_types::SolEvent;
use chrono::Utc;
use futures_util::StreamExt;
use glitch_core::{MarketEvent, Quote, Symbol, TradeUpdate, Venue};
use glitch_data_core::dex::{DexConfig, DexConnector, PoolConfig};
use glitch_data_core::error::DataError;
use glitch_data_core::util;
use rust_decimal::Decimal;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tracing::{info, warn};

sol! {
    event Swap(
        address indexed sender,
        address indexed recipient,
        int256 amount0,
        int256 amount1,
        uint160 sqrtPriceX96,
        int128 liquidity,
        int24 tick
    );
}

pub struct UniswapV3;

impl DexConnector for UniswapV3 {
    fn name(&self) -> &str {
        "uniswap_v3"
    }

    fn start(
        &self,
        config: DexConfig,
        tx: broadcast::Sender<MarketEvent>,
    ) -> JoinHandle<Result<(), DataError>> {
        tokio::spawn(run_uniswap(config, tx))
    }
}

async fn run_uniswap(
    config: DexConfig,
    tx: broadcast::Sender<MarketEvent>,
) -> Result<(), DataError> {
    let pool_addresses: Vec<Address> = config
        .pools
        .iter()
        .map(|p| {
            p.pool_address
                .parse::<Address>()
                .map_err(|e| DataError::Rpc(format!("invalid pool address '{}': {e}", p.pool_address)))
        })
        .collect::<Result<_, _>>()?;

    let mut backoff = util::INITIAL_BACKOFF;
    let mut retries = 0u32;

    loop {
        info!(url = %config.ws_url, chain = %config.chain, "connecting to RPC");

        let ws = WsConnect::new(&config.ws_url);
        let provider = match ProviderBuilder::new().connect_ws(ws).await {
            Ok(p) => {
                info!(chain = %config.chain, "connected to RPC");
                backoff = util::INITIAL_BACKOFF;
                retries = 0;
                p
            }
            Err(e) => {
                retries += 1;
                if retries > util::MAX_RETRIES {
                    return Err(DataError::MaxReconnects(util::MAX_RETRIES));
                }
                warn!(
                    err = %e,
                    retry = retries,
                    backoff_ms = backoff.as_millis(),
                    "RPC connection failed, retrying"
                );
                tokio::time::sleep(backoff).await;
                backoff = util::next_backoff(backoff);
                continue;
            }
        };

        let filter = Filter::new()
            .address(pool_addresses.clone())
            .event_signature(Swap::SIGNATURE_HASH);

        let mut stream = match provider.subscribe_logs(&filter).await {
            Ok(sub) => sub.into_stream(),
            Err(e) => {
                retries += 1;
                if retries > util::MAX_RETRIES {
                    return Err(DataError::MaxReconnects(util::MAX_RETRIES));
                }
                warn!(
                    err = %e,
                    retry = retries,
                    "failed to subscribe to logs, retrying"
                );
                tokio::time::sleep(backoff).await;
                backoff = util::next_backoff(backoff);
                continue;
            }
        };

        info!(pools = pool_addresses.len(), "subscribed to Swap events");

        loop {
            match stream.next().await {
                Some(log) => {
                    let pool_addr = log.address();
                    let pool = match config.pools.iter().find(|p| {
                        p.pool_address
                            .parse::<Address>()
                            .map(|a| a == pool_addr)
                            .unwrap_or(false)
                    }) {
                        Some(p) => p,
                        None => continue,
                    };

                    let swap = match Swap::decode_log_data(log.data()) {
                        Ok(s) => s,
                        Err(e) => {
                            warn!(err = %e, "failed to decode Swap event");
                            continue;
                        }
                    };

                    let events = swap_to_market_events(&swap, pool);
                    for event in events {
                        let _ = tx.send(event);
                    }
                }
                None => {
                    info!("log stream ended");
                    break;
                }
            }
        }

        retries += 1;
        if retries > util::MAX_RETRIES {
            return Err(DataError::MaxReconnects(util::MAX_RETRIES));
        }
        warn!(retry = retries, backoff_ms = backoff.as_millis(), "reconnecting");
        tokio::time::sleep(backoff).await;
        backoff = util::next_backoff(backoff);
    }
}

fn swap_to_market_events(swap: &Swap, pool: &PoolConfig) -> Vec<MarketEvent> {
    let symbol = if pool.invert_price {
        Symbol::new(&pool.token1.symbol, &pool.token0.symbol)
    } else {
        Symbol::new(&pool.token0.symbol, &pool.token1.symbol)
    };

    let price = match sqrt_price_x96_to_decimal(
        swap.sqrtPriceX96,
        pool.token0.decimals,
        pool.token1.decimals,
        pool.invert_price,
    ) {
        Some(p) => p,
        None => return vec![],
    };

    let qty = i256_abs_to_decimal(&swap.amount0, pool.token0.decimals);
    let is_buyer_maker = swap.amount0.is_negative();
    let now = Utc::now();

    vec![
        MarketEvent::Trade(TradeUpdate {
            venue: Venue::Uniswap,
            symbol: symbol.clone(),
            price,
            qty,
            is_buyer_maker,
            timestamp: now,
        }),
        MarketEvent::QuoteUpdate(Quote {
            venue: Venue::Uniswap,
            symbol,
            bid_price: price,
            bid_qty: Decimal::ZERO,
            ask_price: price,
            ask_qty: Decimal::ZERO,
            timestamp: now,
        }),
    ]
}

fn uint256_to_f64(v: U256) -> f64 {
    let bits = v.bit_len();
    if bits == 0 {
        return 0.0;
    }
    if bits <= 53 {
        let lo: u64 = v.to::<u64>();
        return lo as f64;
    }
    let shift = bits - 53;
    let mantissa = v >> shift;
    let lo: u64 = mantissa.to::<u64>();
    lo as f64 * (2.0_f64).powi(shift as i32)
}

fn sqrt_price_x96_to_decimal(
    sqrt_price_x96: U160,
    decimals0: u8,
    decimals1: u8,
    invert: bool,
) -> Option<Decimal> {
    let v = U256::from(sqrt_price_x96);
    if v.is_zero() {
        return None;
    }

    let sqrt_price_f64 = uint256_to_f64(v);
    let q96 = (2.0_f64).powi(96);
    let ratio = sqrt_price_f64 / q96;
    let raw_price = ratio * ratio;

    let decimal_adj = 10.0_f64.powi(decimals0 as i32 - decimals1 as i32);
    let adjusted = raw_price * decimal_adj;

    let final_price = if invert {
        if adjusted == 0.0 {
            return None;
        }
        1.0 / adjusted
    } else {
        adjusted
    };

    Decimal::try_from(final_price).ok()
}

fn i256_abs_to_decimal(v: &I256, decimals: u8) -> Decimal {
    let abs = if v.is_negative() {
        v.wrapping_neg()
    } else {
        *v
    };
    let divisor = 10u128.pow(decimals as u32);
    let abs_u256 = abs.into_raw();
    let lo: u128 = abs_u256.to::<u128>();
    let whole = lo / divisor;
    let frac = lo % divisor;
    Decimal::try_from(whole).unwrap_or(Decimal::ZERO)
        + Decimal::try_from(frac).unwrap_or(Decimal::ZERO)
            / Decimal::try_from(divisor).unwrap_or(Decimal::ONE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glitch_data_core::dex::TokenInfo;

    fn usdc_token() -> TokenInfo {
        TokenInfo {
            address: "0xA0b86991c6218b36c1d19D4a2e9Eb0cE3606eB48".into(),
            symbol: "USDC".into(),
            decimals: 6,
        }
    }

    fn weth_token() -> TokenInfo {
        TokenInfo {
            address: "0xC02aaA39b223FE8D0A0e5C4F27eAD9083C756Cc2".into(),
            symbol: "WETH".into(),
            decimals: 18,
        }
    }

    #[test]
    fn test_sqrt_price_x96_to_decimal() {
        // Real mainnet value: sqrtPriceX96 ≈ 1.408e30 for ~WETH/USDC ≈ $3160
        // In USDC/WETH pool: token0=USDC(6), token1=WETH(18)
        // sqrtPriceX96 = 1408831637391090000000000000000 gives raw price ~0.000316 (WETH per USDC)
        // Inverted = ~3163 USDC per WETH
        let sqrt_price = U160::from(1_584_563_250_285_286_751_870_879_006_720_000u128);
        let price = sqrt_price_x96_to_decimal(sqrt_price, 6, 18, false).unwrap();
        let price_f64: f64 = price.try_into().unwrap();
        // Non-inverted: this is token1/token0 raw, so small number
        assert!(price_f64 > 0.0002 && price_f64 < 0.0005, "price was {price_f64}");
    }

    #[test]
    fn test_invert_price() {
        let sqrt_price = U160::from(1_584_563_250_285_286_751_870_879_006_720_000u128);

        let normal = sqrt_price_x96_to_decimal(sqrt_price, 6, 18, false).unwrap();
        let inverted = sqrt_price_x96_to_decimal(sqrt_price, 6, 18, true).unwrap();

        let product: f64 = (normal * inverted).try_into().unwrap();
        assert!(
            (product - 1.0).abs() < 0.01,
            "normal * inverted should ≈ 1.0, got {product}"
        );
    }

    #[test]
    fn test_zero_sqrt_price() {
        let result = sqrt_price_x96_to_decimal(U160::ZERO, 6, 18, false);
        assert!(result.is_none());
    }

    #[test]
    fn test_uint256_to_f64() {
        assert_eq!(uint256_to_f64(U256::ZERO), 0.0);
        assert_eq!(uint256_to_f64(U256::from(1u64)), 1.0);
        assert_eq!(uint256_to_f64(U256::from(1_000_000u64)), 1_000_000.0);

        // Large value: 2^128
        let big = U256::from(1u64) << 128;
        let expected = (2.0_f64).powi(128);
        let ratio = uint256_to_f64(big) / expected;
        assert!(
            (ratio - 1.0).abs() < 1e-10,
            "2^128 conversion off: ratio = {ratio}"
        );
    }

    #[test]
    fn test_swap_to_market_events() {
        let pool = PoolConfig {
            pool_address: "0x88e6A0c2dDD26FEEb64F039a2c41296FcB3f5640".into(),
            token0: usdc_token(),
            token1: weth_token(),
            invert_price: true,
        };

        let swap = Swap {
            sender: Address::ZERO,
            recipient: Address::ZERO,
            amount0: I256::try_from(3160_000_000i64).unwrap(),     // 3160 USDC in
            amount1: I256::try_from(-1_000_000_000_000_000_000i64).unwrap(), // 1 WETH out
            sqrtPriceX96: U160::from(1_584_563_250_285_286_751_870_879_006_720_000u128),
            liquidity: 1_000_000,
            tick: alloy::primitives::Signed::try_from(200000i32).unwrap(),
        };

        let events = swap_to_market_events(&swap, &pool);
        assert_eq!(events.len(), 2);

        match &events[0] {
            MarketEvent::Trade(t) => {
                assert_eq!(t.venue, Venue::Uniswap);
                assert_eq!(t.symbol.base, "WETH");
                assert_eq!(t.symbol.quote, "USDC");
                let price_f64: f64 = t.price.try_into().unwrap();
                assert!(price_f64 > 2000.0, "WETH/USDC price should be > 2000, got {price_f64}");
            }
            other => panic!("expected Trade, got {other:?}"),
        }

        match &events[1] {
            MarketEvent::QuoteUpdate(q) => {
                assert_eq!(q.venue, Venue::Uniswap);
                assert_eq!(q.bid_price, q.ask_price);
            }
            other => panic!("expected QuoteUpdate, got {other:?}"),
        }
    }
}
