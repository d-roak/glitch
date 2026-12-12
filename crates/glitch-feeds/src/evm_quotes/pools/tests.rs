#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::{fixture::*, *};

fn head(chain: &mut Chain) -> Head {
    let number = chain.tip;
    header(&mut |request| chain.rpc(request), number).unwrap()
}

fn prices(rungs: &[Rung], bids: bool) -> Vec<Result<String, RungFailure>> {
    rungs
        .iter()
        .map(|rung| {
            let fill = if bids { &rung.bid } else { &rung.ask };
            fill.as_ref()
                .map(|fill| fill.price.clone())
                .map_err(|failure| *failure)
        })
        .collect()
}

#[test]
fn v3_price_from_sqrt_price_matches_an_independent_decimal_reference() {
    let price = v3_pool()
        .sqrt_price(&BigUint::from(SQRT_PRICE), Round::HalfUp)
        .unwrap();
    assert_eq!(price, "1450.383328036307");
}

#[test]
fn constant_product_ladder_matches_router_quotes_at_the_same_reserves() {
    let mut chain = Chain::linked(26_607_184, 26_607_184);
    let head = head(&mut chain);
    let state = sample(&mut |request| chain.rpc(request), &v2_pool(), &head).unwrap();
    let pick = |prices: Vec<Result<String, RungFailure>>| {
        [prices[0].clone(), prices[2].clone(), prices[4].clone()]
    };
    assert_eq!(
        pick(prices(&state.rungs, true)),
        ["1446.218", "1445.952975", "1419.92919866"].map(|price| Ok(price.to_owned()))
    );
    assert_eq!(
        pick(prices(&state.rungs, false)),
        ["1454.94", "1455.207497", "1482.46934348"].map(|price| Ok(price.to_owned()))
    );
    assert_eq!(state.price, "1450.572426792911");
    let bids = state.levels(&v2_pool(), true).unwrap();
    assert_eq!(bids.len(), SIZES.len());
    assert_eq!(bids[0], ("1446.218".to_owned(), "0.01".to_owned()));
}

#[test]
fn concentrated_ladder_relays_the_quoter_and_stops_levels_at_a_revert() {
    let mut chain = Chain::linked(26_607_184, 26_607_184);
    chain.reverts.push(10u128.pow(19));
    let head = head(&mut chain);
    let pool = v3_pool();
    let state = sample(&mut |request| chain.rpc(request), &pool, &head).unwrap();
    assert_eq!(state.price, "1450.383328036307");
    let asks = prices(&state.rungs, false);
    assert_eq!(asks[2], Ok("1450.001001".to_owned()));
    assert_eq!(asks[3], Err(RungFailure::Reverted));
    assert!(asks[4].is_ok());
    assert_eq!(state.levels(&pool, false).unwrap().len(), 3);
    assert_eq!(state.levels(&pool, true).unwrap().len(), 5);
}

fn swap_chain(protocol_pool: &str, logs: Vec<(u64, Vec<BigUint>)>) -> (Chain, Head) {
    let mut chain = Chain::linked(10, 10);
    let block = hash(10);
    drop(chain.logs.insert((protocol_pool.to_owned(), block), logs));
    let head = head(&mut chain);
    (chain, head)
}

#[test]
fn swap_logs_decode_both_protocols_and_count_unpriceable_swaps() {
    let (mut chain, head) = swap_chain(
        V2,
        vec![
            (
                7,
                [0u128, 10u128.pow(18), 1_445_952_975, 0]
                    .map(BigUint::from)
                    .to_vec(),
            ),
            (
                3,
                [14_549_400u128, 0, 0, 10u128.pow(16)]
                    .map(BigUint::from)
                    .to_vec(),
            ),
            (9, [5u128, 0, 5, 0].map(BigUint::from).to_vec()),
        ],
    );
    let (prints, unpriced) = swaps(&mut |request| chain.rpc(request), &v2_pool(), &head).unwrap();
    assert_eq!(unpriced, 1);
    let rows: Vec<_> = prints
        .iter()
        .map(|swap| {
            (
                swap.log_index,
                swap.sell,
                swap.size.as_str(),
                swap.price.as_str(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [(3, false, "0.01", "1454.94"), (7, true, "1", "1445.952975")]
    );

    let data = |amount0: i128, amount1: i128| {
        vec![
            signed(amount0),
            signed(amount1),
            SQRT_PRICE.into(),
            1u8.into(),
            signed(-198_000),
        ]
    };
    let (mut chain, head) = swap_chain(V3, vec![(1, data(-1_449_618_897, 10i128.pow(18)))]);
    let (prints, unpriced) = swaps(&mut |request| chain.rpc(request), &v3_pool(), &head).unwrap();
    assert_eq!((unpriced, prints.len()), (0, 1));
    assert!(prints[0].sell);
    assert_eq!(
        (prints[0].size.as_str(), prints[0].price.as_str()),
        ("1", "1449.618897")
    );
}

#[test]
fn swap_logs_reject_a_removed_or_repeated_log() {
    let log = (1, [0u128, 1, 1, 0].map(BigUint::from).to_vec());
    let (mut chain, head) = swap_chain(V2, vec![log.clone(), log]);
    assert_eq!(
        swaps(&mut |request| chain.rpc(request), &v2_pool(), &head).err(),
        Some(Failure::InvalidResponse)
    );
    let mut removed = |request: Value| {
        let mut reply = Chain::linked(10, 10).rpc(request)?;
        if let Some(logs) = reply["result"].as_array_mut() {
            logs.push(json!({"removed": true}));
        }
        Ok(reply)
    };
    let head = header(&mut removed, 10).unwrap();
    assert_eq!(
        swaps(&mut removed, &v2_pool(), &head).err(),
        Some(Failure::InvalidResponse)
    );
}

#[test]
fn verification_rejects_a_contract_from_another_factory() {
    let mut chain = Chain::linked(10, 10);
    let head = head(&mut chain);
    assert_eq!(
        verify(&mut |request| chain.rpc(request), &v3_pool(), &head),
        Ok(true)
    );
    assert_eq!(
        verify(&mut |request| chain.rpc(request), &v2_pool(), &head),
        Ok(true)
    );
    chain.factory = "0x0000000000000000000000000000000000000bad";
    assert_eq!(
        verify(&mut |request| chain.rpc(request), &v3_pool(), &head),
        Ok(false)
    );
}

#[test]
fn pool_configuration_rejections() {
    let pool = |id: &str, protocol, address: &str, pair: &str, fee| {
        Pool::new(id, protocol, address, pair, fee).err()
    };
    for rejected in [
        pool("Uniswap", Protocol::UniswapV2, V2, "WETH/USDC", None),
        pool(
            "uniswap-v2",
            Protocol::UniswapV2,
            "0x1234",
            "WETH/USDC",
            None,
        ),
        pool("uniswap-v2", Protocol::UniswapV2, V2, "WBTC/USDC", None),
        pool(
            "uniswap-v2",
            Protocol::UniswapV2,
            V2,
            "WETH/USDC",
            Some(3000),
        ),
        pool("uniswap-v3", Protocol::UniswapV3, V3, "WETH/USDC", None),
        pool(
            "uniswap-v3",
            Protocol::UniswapV3,
            V3,
            "WETH/USDC",
            Some(600),
        ),
    ] {
        assert!(rejected.is_some());
    }
    assert!(!check_endpoint("http://ethereum-rpc.publicnode.com"));
    assert!(!check_endpoint("https://127.0.0.1/rpc"));
    assert!(check_endpoint("https://ethereum-rpc.publicnode.com"));
}
