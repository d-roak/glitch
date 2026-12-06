#![allow(clippy::unwrap_used)]

use glitch_engine::carry_v1::market::{Asset, resolve_spot_market};

const META: &str = r#"{
    "tokens": [
        {"name":"USDC","index":0,"szDecimals":8,"weiDecimals":8,"tokenId":"0x01","isCanonical":true},
        {"name":"HYPE","index":150,"szDecimals":2,"weiDecimals":8,"tokenId":"0x02","isCanonical":true},
        {"name":"UBTC","index":200,"szDecimals":5,"weiDecimals":8,"tokenId":"0x8f254b963e8468305d409b33aa137c67","isCanonical":false},
        {"name":"UETH","index":201,"szDecimals":4,"weiDecimals":8,"tokenId":"0xe1edd30daaf5caac3fe63569e24748da","isCanonical":false},
        {"name":"USOL","index":202,"szDecimals":3,"weiDecimals":8,"tokenId":"0x49b67c39f5566535de22b29b0e51e685","isCanonical":false}
    ],
    "universe": [
        {"name":"@5","index":5,"tokens":[150,0],"isCanonical":false},
        {"name":"@6","index":6,"tokens":[200,0],"isCanonical":false},
        {"name":"@7","index":7,"tokens":[201,0],"isCanonical":false},
        {"name":"@8","index":8,"tokens":[202,0],"isCanonical":false}
    ]
}"#;

#[test]
fn resolves_hype_and_official_unit_markets() {
    for (asset, symbol, size_decimals) in [
        (Asset::Hype, "@5", 2),
        (Asset::Btc, "@6", 5),
        (Asset::Eth, "@7", 4),
        (Asset::Sol, "@8", 3),
    ] {
        let market = resolve_spot_market(META.as_bytes(), asset).unwrap();
        assert_eq!(market.symbol(), symbol);
        assert_eq!(market.size_decimals(), size_decimals);
    }
}

#[test]
fn rejects_alias_wrong_quote_duplicate_pairs_and_unknown_fields() {
    for (from, to) in [
        ("0x8f254b963e8468305d409b33aa137c67", "0x03"),
        ("[200,0]", "[200,201]"),
        ("[201,0]", "[200,0]"),
        (
            "\"isCanonical\":false",
            "\"isCanonical\":false,\"unknown\":true",
        ),
        ("\"name\":\"UETH\"", "\"name\":\"UBTC\""),
        ("\"name\":\"USDC\"", "\"name\":\"USD\""),
    ] {
        assert!(resolve_spot_market(META.replace(from, to).as_bytes(), Asset::Btc).is_err());
    }
}

#[test]
fn cached_spot_rows_must_match_the_verified_pair_and_window() {
    let market = resolve_spot_market(META.as_bytes(), Asset::Btc).unwrap();
    let row = r#"[{"t":0,"T":3599999,"s":"@6","i":"1h","o":"100","h":"101","l":"99","c":"100","v":"1","n":1}]"#;
    assert_eq!(
        market
            .decode_candles(row.as_bytes(), 0, 3_600_000)
            .unwrap()
            .len(),
        1
    );
    for (from, to) in [
        ("@6", "@7"),
        ("3599999", "3600000"),
        ("\"1h\"", "\"5m\""),
        ("\"101\"", "\"NaN\""),
        ("\"v\":\"1\"", "\"v\":\"0\""),
        ("\"n\":1", "\"n\":1,\"n\":1"),
    ] {
        assert!(
            market
                .decode_candles(row.replace(from, to).as_bytes(), 0, 3_600_000)
                .is_err()
        );
    }
}

#[test]
fn common_precision_uses_active_native_usdc_perp() {
    let market = resolve_spot_market(META.as_bytes(), Asset::Btc).unwrap();
    let meta =
        r#"{"collateralToken":0,"universe":[{"name":"BTC","szDecimals":4,"isDelisted":false}]}"#;
    assert_eq!(market.common_precision(meta.as_bytes()).unwrap(), 4);
    for (from, to) in [
        (":false", ":true"),
        ("Token\":0", "Token\":1"),
        ("BTC", "ETH"),
        ("Decimals\":4", "Decimals\":7"),
    ] {
        assert!(
            market
                .common_precision(meta.replace(from, to).as_bytes())
                .is_err()
        );
    }
}
