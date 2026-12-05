#![allow(clippy::indexing_slicing, clippy::unwrap_used)]

use glitch_data::tick::schema::{Error, MAX_FRAME_BYTES, parse_message};
use serde_json::{Value, json};

const COINS: &[&str] = &["BTC", "xyz:GOLD"];

fn parse(channel: &str, data: Value) -> Result<glitch_data::tick::schema::ParsedMessage, Error> {
    parse_message(&json!({"channel":channel, "data":data}).to_string(), COINS)
}

fn level(price: &str) -> Value {
    json!({"px":price, "sz":"1.5", "n":2})
}

fn trade(side: &str, time: u64) -> Value {
    json!({"coin":"BTC", "side":side, "time":time, "tid":8, "hash":"0xabc", "px":"100", "sz":"1"})
}

#[test]
fn rejects_bad_frames_and_allowlists() {
    for frame in [
        "[]",
        "null",
        "\"text\"",
        "{",
        r#"{"channel":"pong","channel":"pong"}"#,
        r#"{"channel":"pong","data":NaN}"#,
        r#"{"channel":"pong","data":Infinity}"#,
        r#"{"channel":"pong","data":-Infinity}"#,
        r#"{"channel":"pong","data":"\ud800"}"#,
        r#"{"channel":"pong","private-payload":0}"#,
    ] {
        assert!(parse_message(frame, COINS).is_err(), "{frame}");
    }
    for coins in [&[][..], &[""][..], &["BTC", "BTC"][..]] {
        assert_eq!(
            parse_message(r#"{"channel":"pong"}"#, coins),
            Err(Error::Allowlist)
        );
    }
    assert_eq!(
        parse_message(&"é".repeat(MAX_FRAME_BYTES / 2 + 1), COINS),
        Err(Error::FrameSize)
    );
    assert_eq!(parse("userFills", json!({})), Err(Error::Channel));
    assert_eq!(parse("error", json!("private-payload")), Err(Error::Server));
    let err = parse_message(r#"{"private-payload":1,"private-payload":2}"#, COINS).unwrap_err();
    assert!(!err.to_string().contains("private-payload"));
}

#[test]
fn handles_heartbeats_and_acknowledgements() {
    for frame in [
        r#"{"channel":"pong"}"#,
        r#"{"channel":"pong","data":null}"#,
        r#"{"channel":"pong","data":{}}"#,
    ] {
        let result = parse_message(frame, COINS).unwrap();
        assert_eq!(
            (result.coin, result.source_ms, result.trade_count),
            (None, None, 0)
        );
    }
    for data in [json!([]), json!(""), json!(0), json!({"extra":0})] {
        assert!(parse("pong", data).is_err());
    }
    let ack = |method, subscription| {
        parse(
            "subscriptionResponse",
            json!({"method":method, "subscription":subscription}),
        )
    };
    for channel in ["trades", "bbo", "l2Book"] {
        assert_eq!(
            ack("subscribe", json!({"type":channel, "coin":"BTC"}))
                .unwrap()
                .coin
                .as_deref(),
            Some("BTC")
        );
    }
    for fast in [true, false] {
        assert!(
            ack(
                "subscribe",
                json!({"type":"l2Book","coin":"BTC","nSigFigs":null,"mantissa":null,"fast":fast})
            )
            .is_ok()
        );
    }
    for subscription in [
        json!({"type":"l2Book","coin":"BTC","fast":true}),
        json!({"type":"l2Book","coin":"BTC","nSigFigs":5,"mantissa":null,"fast":false}),
        json!({"type":"l2Book","coin":"BTC","nSigFigs":null,"mantissa":5,"fast":false}),
        json!({"type":"l2Book","coin":"BTC","nSigFigs":null,"mantissa":null,"fast":"true"}),
        json!({"type":"l2Book","coin":"BTC","nSigFigs":null,"mantissa":null,"fast":0}),
        json!({"type":"l2Book","coin":"BTC","nSigFigs":null,"fast":false}),
        json!({"type":"userFills","coin":"BTC"}),
        json!({"type":"bbo","coin":"ETH"}),
    ] {
        assert!(ack("subscribe", subscription).is_err());
    }
    assert!(ack("unsubscribe", json!({"type":"trades","coin":"BTC"})).is_err());
}

#[test]
fn validates_bbo_without_discarding_crossed_or_empty_quotes() {
    for quotes in [
        json!([null, null]),
        json!([level("101"), null]),
        json!([null, level("101")]),
        json!([level("101"), level("100")]),
    ] {
        let data = json!({"coin":"xyz:GOLD","time":12,"bbo":quotes});
        let result = parse("bbo", data.clone()).unwrap();
        assert_eq!(result.source_ms, Some(12));
        assert_eq!(result.payload, json!({"channel":"bbo","data":data}));
    }
    for quotes in [json!([]), json!([null]), json!([null, null, null])] {
        assert!(parse("bbo", json!({"coin":"BTC","time":12,"bbo":quotes})).is_err());
    }
    for (field, value) in [
        ("time", json!(-1)),
        ("time", json!(true)),
        ("time", json!(1.5)),
        ("coin", json!("btc")),
        ("extra", json!(0)),
    ] {
        let mut data = json!({"coin":"BTC","time":12,"bbo":[null,null]});
        data[field] = value;
        assert!(parse("bbo", data).is_err());
    }
    for (field, value) in [
        ("px", json!("0")),
        ("px", json!("NaN")),
        ("px", json!(100)),
        ("sz", json!("-1")),
        ("sz", json!("Infinity")),
        ("n", json!(0)),
        ("n", json!(true)),
        ("extra", json!(0)),
    ] {
        let mut invalid = level("100");
        invalid[field] = value;
        assert!(parse("bbo", json!({"coin":"BTC","time":12,"bbo":[invalid,null]})).is_err());
    }
}

#[test]
fn validates_book_speed_depth_and_exact_price_ordering() {
    let book = |levels| json!({"coin":"BTC","time":3,"levels":levels});
    assert!(parse("l2Book", book(json!([[], []]))).is_ok());
    let data = book(json!([[level("101"), level("100")], [level("100")]]));
    assert_eq!(
        parse("l2Book", data.clone()).unwrap().payload,
        json!({"channel":"l2Book","data":data})
    );
    for fast in [
        json!(true),
        json!(false),
        json!(null),
        json!(0),
        json!(1),
        json!("true"),
    ] {
        let mut data = book(json!([[], []]));
        data["fast"] = fast.clone();
        assert_eq!(parse("l2Book", data).is_ok(), fast.is_boolean());
    }
    let bids: Vec<_> = (1..=21)
        .rev()
        .map(|price| level(&price.to_string()))
        .collect();
    for (fast, limit) in [(true, 5), (false, 20)] {
        let mut data = book(json!([&bids[..limit], []]));
        data["fast"] = json!(fast);
        assert!(parse("l2Book", data.clone()).is_ok());
        data["levels"][0] = json!(&bids[..=limit]);
        assert_eq!(parse("l2Book", data), Err(Error::BookDepth));
    }
    for sides in [
        json!([[level("100"), level("101")], []]),
        json!([[], [level("101"), level("100")]]),
        json!([[level("1e2"), level("100.00")], []]),
    ] {
        assert_eq!(parse("l2Book", book(sides)), Err(Error::BookOrder));
    }
    assert!(
        parse(
            "l2Book",
            book(json!([[level("1.0000000000000000000001"), level("1")], []]))
        )
        .is_ok()
    );
}

#[test]
fn redacts_trade_users_and_preserves_batch_time_and_count() {
    let bid = trade("B", 8);
    let ask = trade("A", 3);
    let mut with_users = bid.clone();
    with_users["users"] = json!(["buyer", "seller"]);
    let parsed = parse("trades", json!([with_users, ask])).unwrap();
    assert_eq!(
        (parsed.coin.as_deref(), parsed.source_ms, parsed.trade_count),
        (Some("BTC"), Some(8), 2)
    );
    assert_eq!(parsed.payload, json!({"channel":"trades","data":[bid,ask]}));
    let empty = parse("trades", json!([])).unwrap();
    assert_eq!(
        (empty.coin, empty.source_ms, empty.trade_count),
        (None, None, 0)
    );
    assert_eq!(
        parse("trades", json!(vec![bid; 5001])),
        Err(Error::TradeCount)
    );
}

#[test]
fn rejects_invalid_trades_and_nested_duplicate_keys() {
    for (key, value) in [
        ("side", json!("S")),
        ("side", json!([])),
        ("hash", json!(3)),
        ("px", json!("0")),
        ("sz", json!("0")),
        ("tid", json!(true)),
        ("tid", json!(-1)),
        ("time", json!(false)),
        ("coin", json!("ETH")),
        ("users", json!(["buyer"])),
        ("users", json!(["buyer", 1])),
        ("users", json!(null)),
        ("unknown", json!("value")),
    ] {
        let mut invalid = trade("B", 7);
        invalid[key] = value;
        assert!(parse("trades", json!([invalid])).is_err());
    }
    let mut other = trade("B", 7);
    other["coin"] = json!("xyz:GOLD");
    assert_eq!(
        parse("trades", json!([trade("B", 7), other])),
        Err(Error::MixedCoins)
    );
    assert!(parse_message(r#"{"channel":"bbo","data":{"coin":"BTC","time":12,"bbo":[{"px":"100","px":"101","sz":"1","n":1},null]}}"#,COINS).is_err());
}

#[test]
fn rejects_positional_objects_and_preserves_escaped_strings() {
    for frame in [
        r#"["pong"]"#,
        r#"{"channel":"bbo","data":["BTC",12,[null,null]]}"#,
        r#"{"channel":"bbo","data":{"coin":"BTC","time":12,"bbo":[["100","1",1],null]}}"#,
        r#"{"channel":"trades","data":[{"coin":"BTC","time":7,"tid":8,"hash":"0xabc","side":{"B":null},"px":"100","sz":"1"}]}"#,
    ] {
        assert!(parse_message(frame, COINS).is_err(), "{frame}");
    }
    let frame = r#"{"channel":"bb\u006f","data":{"coin":"BT\u0043","time":12,"bbo":[{"px":"1\u00300","sz":"1","n":1},null]}}"#;
    let parsed = parse_message(frame, COINS).unwrap();
    assert_eq!(parsed.coin.as_deref(), Some("BTC"));
    assert_eq!(parsed.payload["data"]["bbo"][0]["px"], "100");
}
