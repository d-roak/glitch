#![allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "fixed test fixtures and assertions"
)]

use std::time::{Duration, Instant};

use glitch_exec_hl::websocket::{Event, Info, Session, SessionError, Subscription};
use glitch_num::Instrument;
use serde_json::{Value, json};

const USER: &str = "0x0000000000000000000000000000000000000001";

fn session() -> Session {
    Session::new(USER, Duration::from_secs(2)).unwrap()
}

fn subscribe(session: &mut Session, kind: Subscription, coin: &str, now: Instant) -> String {
    session
        .subscribe(kind, &Instrument::new(coin, 5).unwrap(), now)
        .unwrap()
}

fn ack(frame: &str) -> String {
    format!(r#"{{"channel":"subscriptionResponse","data":{frame}}}"#)
}

fn market_session(now: Instant) -> Session {
    let mut session = session();
    for kind in [Subscription::Book, Subscription::Candle] {
        let subscription = subscribe(&mut session, kind, "BTC", now);
        session.receive(&ack(&subscription), now, 360_000).unwrap();
    }
    session
}

fn outbound(frame: String) -> Value {
    serde_json::from_str(&frame).unwrap()
}

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/ws_market.json")).unwrap()
}

fn reply(id: u64, request: &str, data: Value) -> Value {
    json!({"channel":"post","data":{"id":id,"response":{
        "type":"info","payload":{"type":request,"data":data}
    }}})
}

#[test]
fn subscriptions_and_info_posts_use_documented_envelopes() {
    let mut session = session();
    let now = Instant::now();
    let book = outbound(subscribe(&mut session, Subscription::Book, "BTC", now));
    let candle = outbound(subscribe(&mut session, Subscription::Candle, "BTC", now));
    assert_eq!(
        book,
        json!({"method":"subscribe","subscription":{"type":"l2Book","coin":"BTC"}})
    );
    assert_eq!(
        candle,
        json!({"method":"subscribe","subscription":{"type":"candle","coin":"BTC","interval":"3m"}})
    );
    let state = outbound(session.post(Info::ClearinghouseState, now).unwrap());
    let orders = outbound(session.post(Info::FrontendOpenOrders, now).unwrap());
    assert_eq!(
        state,
        json!({"method":"post","id":1,"request":{"type":"info","payload":{"type":"clearinghouseState","user":USER}}})
    );
    let ack = json!({"channel":"subscriptionResponse","data":book});
    assert!(matches!(
        session.receive(&ack.to_string(), now, 360_000),
        Ok(Event::Control)
    ));
    assert!(
        matches!(session.receive(&reply(2,"frontendOpenOrders",json!([])).to_string(),now,360_000),Ok(Event::Info {id: 2, data}) if data.get() == "[]")
    );
    assert!(matches!(
        session.receive(
            &reply(1, "clearinghouseState", json!({"time":360000})).to_string(),
            now,
            360_000
        ),
        Ok(Event::Info { id: 1, .. })
    ));
    assert_eq!(orders["id"], 2);
}

#[test]
fn disconnect_discards_pending_posts_and_keeps_old_session_terminal() {
    let mut session = session();
    let now = Instant::now();
    session.post(Info::FrontendOpenOrders, now).unwrap();
    session.transport_lost();
    assert_eq!(session.pending_count(), 0);
    assert_eq!(
        session.post(Info::FrontendOpenOrders, now),
        Err(SessionError::TransportLost)
    );
    let old = reply(1, "frontendOpenOrders", json!([]));
    assert!(matches!(
        session.receive(&old.to_string(), now, 360_000),
        Err(SessionError::TransportLost)
    ));
}

#[test]
fn stale_and_future_books_are_rejected() {
    for wall in [359_999, 365_001] {
        let now = Instant::now();
        let mut session = market_session(now);
        assert!(matches!(
            session.receive(&fixture()["book"].to_string(), now, wall),
            Err(SessionError::StaleMarket)
        ));
        assert!(matches!(
            session.receive(&fixture()["book"].to_string(), now, 360_000),
            Ok(Event::Book(_))
        ));
    }
}

#[test]
fn validates_market_frames() {
    let now = Instant::now();
    let fixture = fixture();
    let mut session = market_session(now);
    assert!(
        matches!(session.receive(&fixture["candle"].to_string(),now,360_000), Ok(Event::Candles(candles)) if candles[0].close_ms == 359_999)
    );
    assert!(
        matches!(session.receive(&fixture["book"].to_string(),now,360_000), Ok(Event::Book(book)) if book.time_ms == 360_000)
    );
}

#[test]
fn malformed_frames_latch_a_protocol_halt() {
    let data = fixture();
    let mut wrong_coin = data["book"].clone();
    wrong_coin["data"]["coin"] = json!("ETH");
    let mut crossed = data["book"].clone();
    crossed["data"]["levels"][0][0]["px"] = json!("101");
    let mut invalid_candle = data["candle"].clone();
    invalid_candle["data"][0]["T"] = json!(180_000);
    let mut negative_size = data["book"].clone();
    negative_size["data"]["levels"][0][0]["sz"] = json!("-1");
    let mut wrong_interval = data["candle"].clone();
    wrong_interval["data"][0]["i"] = json!("5m");
    let mut invalid_range = data["candle"].clone();
    invalid_range["data"][0]["h"] = json!("98");
    for frame in [
        "{".into(), wrong_coin.to_string(), crossed.to_string(), invalid_candle.to_string(),
        negative_size.to_string(), wrong_interval.to_string(), invalid_range.to_string(),
        reply(2, "frontendOpenOrders", json!([])).to_string(),
        reply(1, "clearinghouseState", json!({})).to_string(),
        reply(1, "frontendOpenOrders", Value::Null).to_string(),
        json!({"channel":"post","data":{"id":1,"response":{"type":"error","payload":"rejected"}}}).to_string(),
        json!({"channel":"subscriptionResponse","data":{"method":"subscribe","subscription":{"type":"candle","coin":"ETH","interval":"3m"}}}).to_string(),
        json!({"channel":"unexpected","data":null}).to_string(),
    ] {
        let now = Instant::now();
        let mut session = market_session(now);
        session.post(Info::FrontendOpenOrders, now).unwrap();
        assert!(matches!(session.receive(&frame,now,360_000), Err(SessionError::Protocol)));
        session.transport_lost();
        assert_eq!(session.pending_count(), 0);
        assert_eq!(session.post(Info::FrontendOpenOrders, now), Err(SessionError::Protocol));
    }
}

#[test]
fn duplicate_response_is_terminal() {
    let now = Instant::now();
    let mut session = session();
    session.post(Info::FrontendOpenOrders, now).unwrap();
    let frame = reply(1, "frontendOpenOrders", json!([])).to_string();
    assert!(session.receive(&frame, now, 360_000).is_ok());
    assert!(matches!(
        session.receive(&frame, now, 360_000),
        Err(SessionError::Protocol)
    ));
}

#[test]
fn expired_posts_suspend_the_session_even_when_other_frames_arrive() {
    let now = Instant::now();
    let mut session = session();
    session.post(Info::FrontendOpenOrders, now).unwrap();
    assert_eq!(
        session.check_deadlines(now + Duration::from_millis(1999)),
        Ok(())
    );
    assert!(matches!(
        session.receive(
            &fixture()["book"].to_string(),
            now + Duration::from_secs(2),
            360_000
        ),
        Err(SessionError::TransportLost)
    ));
    assert_eq!(session.pending_count(), 0);
}

#[test]
fn local_validation_bounds_in_flight_requests() {
    assert!(Session::new("invalid", Duration::from_secs(1)).is_err());
    assert!(Session::new(USER, Duration::ZERO).is_err());
    let now = Instant::now();
    let mut session = session();
    assert_eq!(
        session.post(Info::OrderStatus("bad"), now),
        Err(SessionError::InvalidRequest)
    );
    let cloid = "0x00000000000000000000000000000010";
    assert_eq!(
        outbound(session.post(Info::OrderStatus(cloid), now).unwrap())["request"]["payload"]["oid"],
        cloid
    );
    subscribe(&mut session, Subscription::Book, "BTC", now);
    for _ in 2..8 {
        session.post(Info::FrontendOpenOrders, now).unwrap();
    }
    assert_eq!(
        session.post(Info::FrontendOpenOrders, now),
        Err(SessionError::Limit)
    );
}

#[test]
fn stale_and_future_candle_updates_are_rejected() {
    for wall in [179_999, 172_800_000] {
        let mut session = market_session(Instant::now());
        assert!(matches!(
            session.receive(&fixture()["candle"].to_string(), Instant::now(), wall),
            Err(SessionError::StaleMarket)
        ));
    }
}

#[test]
fn rejects_empty_or_unordered_market_snapshots() {
    let now = Instant::now();
    let data = fixture();
    let mut empty_book = data["book"].clone();
    empty_book["data"]["levels"][1] = json!([]);
    let mut zero_orders = data["book"].clone();
    zero_orders["data"]["levels"][0][0]["n"] = json!(0);
    let mut bids = data["book"].clone();
    bids["data"]["levels"][0]
        .as_array_mut()
        .unwrap()
        .push(json!({"px":"100.5","sz":"1","n":1}));
    let mut asks = data["book"].clone();
    asks["data"]["levels"][1]
        .as_array_mut()
        .unwrap()
        .push(json!({"px":"100.5","sz":"1","n":1}));
    let mut negative_volume = data["candle"].clone();
    negative_volume["data"][0]["v"] = json!("-1");
    let row = &data["candle"]["data"][0];
    let oversized = " ".repeat(1024 * 1024) + &data["book"].to_string();
    for frame in [
        empty_book.to_string(),
        zero_orders.to_string(),
        bids.to_string(),
        asks.to_string(),
        negative_volume.to_string(),
        json!({"channel":"candle","data":[]}).to_string(),
        json!({"channel":"candle","data":[row,row]}).to_string(),
        oversized,
    ] {
        assert!(matches!(
            market_session(now).receive(&frame, now, 360_000),
            Err(SessionError::Protocol)
        ));
    }
    let forming = json!({"channel":"candle","data":{
        "s":"BTC","i":"3m","t":360000,"T":539999,"o":"100","h":"102","l":"99","c":"101","v":"1.5","n":2
    }});
    assert!(matches!(
        market_session(now).receive(&forming.to_string(), now, 360_000),
        Ok(Event::Candles(candles)) if candles[0].close_ms == 539_999
    ));
}

#[test]
fn rejects_strict_wire_fixtures() {
    let fixtures: std::collections::BTreeMap<String, String> =
        serde_json::from_str(include_str!("fixtures/ws_strict_rejections.json")).unwrap();
    let now = Instant::now();
    for (name, frame) in fixtures {
        let mut session = market_session(now);
        session.post(Info::FrontendOpenOrders, now).unwrap();
        assert!(
            matches!(
                session.receive(&frame, now, 360_000),
                Err(SessionError::Protocol)
            ),
            "{name}"
        );
        assert_eq!(session.ping(now), Err(SessionError::Protocol), "{name}");
    }
}

#[test]
fn rejects_market_schema_violations() {
    let now = Instant::now();
    for (name, path, value) in [
        ("book", "/data", json!({"unknown":true})),
        ("book", "/data/levels/0/0", json!({"unknown":true})),
        ("candle", "/data/0", json!({"unknown":true})),
    ] {
        let mut frame = fixture()[name].clone();
        frame
            .pointer_mut(path)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .extend(value.as_object().unwrap().clone());
        assert!(matches!(
            market_session(now).receive(&frame.to_string(), now, 360_000),
            Err(SessionError::Protocol)
        ));
    }

    for (field, value) in [
        ("n", json!(0)),
        ("v", json!("0")),
        ("o", json!("NaN")),
        ("v", json!("Inf")),
    ] {
        let mut frame = fixture()["candle"].clone();
        frame["data"][0][field] = value;
        assert!(
            matches!(
                market_session(now).receive(&frame.to_string(), now, 360_000),
                Err(SessionError::Protocol)
            ),
            "{field}"
        );
    }
    let mut unaligned = fixture()["candle"].clone();
    unaligned["data"][0]["t"] = json!(180_001);
    unaligned["data"][0]["T"] = json!(360_000);
    assert!(matches!(
        market_session(now).receive(&unaligned.to_string(), now, 360_000),
        Err(SessionError::Protocol)
    ));

    let duplicate = fixture()["book"]
        .to_string()
        .replace(r#""px":"100""#, r#""px":"100","px":"100""#);
    assert!(matches!(
        market_session(now).receive(&duplicate, now, 360_000),
        Err(SessionError::Protocol)
    ));
}

#[test]
fn accepts_book_age_and_level_limits_inclusively() {
    let now = Instant::now();
    for (fast, max) in [(false, 20), (true, 5)] {
        for count in [1, max, max + 1] {
            let mut frame = fixture()["book"].clone();
            frame["data"]["fast"] = json!(fast);
            frame["data"]["levels"][0] = json!(
                (0..count)
                    .map(|index| json!({"px": (100-index).to_string(), "sz":"1", "n":1}))
                    .collect::<Vec<_>>()
            );
            let book = market_session(now).receive(&frame.to_string(), now, 365_000);
            if count > max {
                assert!(matches!(book, Err(SessionError::Protocol)));
            } else {
                assert!(matches!(book, Ok(Event::Book(book)) if book.bids.len() == count));
            }
        }
    }
}

#[test]
fn rejects_oversized_candle_batch_even_with_valid_rows() {
    let now = Instant::now();
    let data = fixture();
    let rows = (1..=5001)
        .map(|row| {
            let mut candle = data["candle"]["data"][0].clone();
            candle["t"] = json!(row * 180_000);
            candle["T"] = json!(row * 180_000 + 179_999);
            candle
        })
        .collect::<Vec<_>>();
    let frame = json!({"channel":"candle","data":rows}).to_string();
    assert!(frame.len() < 1024 * 1024);
    assert!(matches!(
        market_session(now).receive(&frame, now, 5001 * 180_000),
        Err(SessionError::Protocol)
    ));
}

#[test]
fn acknowledges_pong_with_missing_null_or_empty_data() {
    let now = Instant::now();
    let mut session = session();
    assert_eq!(
        outbound(session.ping(now).unwrap()),
        json!({"method":"ping"})
    );
    for frame in [
        r#"{"channel":"pong"}"#,
        r#"{"channel":"pong","data":null}"#,
        r#"{"channel":"pong","data":{}}"#,
    ] {
        assert!(matches!(
            session.receive(frame, now, 360_000),
            Ok(Event::Control)
        ));
    }
}

#[test]
fn book_ack_defaults_match_only_a_registered_pending_subscription() {
    let now = Instant::now();
    let frame = r#"{"method":"subscribe","subscription":{"type":"l2Book","coin":"BTC","nSigFigs":null,"mantissa":null,"fast":false}}"#;
    let mut active = session();
    subscribe(&mut active, Subscription::Book, "BTC", now);
    assert!(matches!(
        active.receive(&ack(frame), now, 360_000),
        Ok(Event::Control)
    ));
    assert!(matches!(
        active.receive(&ack(frame), now, 360_000),
        Err(SessionError::Protocol)
    ));

    for invalid in [
        frame.replace(r#""fast":false"#, r#""fast":true"#),
        frame.replace(r#""fast":false"#, r#""fast":null"#),
        frame.replace(r#""nSigFigs":null"#, r#""nSigFigs":5"#),
        frame.replace(r#""mantissa":null"#, r#""mantissa":1"#),
        frame.replace(r#""fast":false"#, r#""unexpected":false"#),
        frame.replace(r#""fast":false"#, r#""fast":false,"fast":false"#),
        frame.replace(r#""method":"subscribe""#, r#""method":"unsubscribe""#),
        frame.replace(
            r#""method":"subscribe""#,
            r#""method":"subscribe","unexpected":true"#,
        ),
    ] {
        let mut active = session();
        subscribe(&mut active, Subscription::Book, "BTC", now);
        assert!(
            matches!(
                active.receive(&ack(&invalid), now, 360_000),
                Err(SessionError::Protocol)
            ),
            "{invalid}"
        );
    }
    assert!(matches!(
        session().receive(&ack(frame), now, 360_000),
        Err(SessionError::Protocol)
    ));
}

#[test]
fn rejects_market_data_until_ack_and_retires_timed_out_subscriptions() {
    let now = Instant::now();
    for (kind, fixture_name) in [
        (Subscription::Book, "book"),
        (Subscription::Candle, "candle"),
    ] {
        let mut active = session();
        subscribe(&mut active, kind, "BTC", now);
        assert!(matches!(
            active.receive(&fixture()[fixture_name].to_string(), now, 360_000),
            Err(SessionError::Protocol)
        ));

        let mut active = session();
        let frame = subscribe(&mut active, kind, "BTC", now);
        assert!(matches!(
            active.receive(&ack(&frame), now + Duration::from_secs(2), 360_000),
            Err(SessionError::TransportLost)
        ));
    }
}

#[test]
fn limits_total_and_duplicate_subscriptions() {
    let now = Instant::now();
    let mut active = session();
    for index in 0..32 {
        let frame = subscribe(
            &mut active,
            Subscription::Book,
            &format!("COIN{index}"),
            now,
        );
        active.receive(&ack(&frame), now, 360_000).unwrap();
    }
    let extra = Instrument::new("EXTRA", 5).unwrap();
    assert_eq!(
        active.subscribe(Subscription::Book, &extra, now),
        Err(SessionError::Limit)
    );
    assert_eq!(active.ping(now), Err(SessionError::Limit));

    let mut active = session();
    subscribe(&mut active, Subscription::Book, "EXTRA", now);
    assert_eq!(
        active.subscribe(Subscription::Book, &extra, now),
        Err(SessionError::InvalidRequest)
    );
    assert_eq!(active.pending_count(), 0);
}

#[test]
fn sliding_send_budget_counts_subscriptions_posts_and_pings() {
    let now = Instant::now();
    let loaded = || {
        let mut active = market_session(now);
        active.post(Info::FrontendOpenOrders, now).unwrap();
        active
            .receive(
                &reply(1, "frontendOpenOrders", json!([])).to_string(),
                now,
                360_000,
            )
            .unwrap();
        for _ in 0..97 {
            active.ping(now).unwrap();
        }
        active
    };
    assert_eq!(
        loaded().ping(now + Duration::from_millis(59_999)),
        Err(SessionError::Limit)
    );
    let mut active = loaded();
    active.ping(now + Duration::from_secs(60)).unwrap();
    for _ in 0..99 {
        active.ping(now + Duration::from_secs(119)).unwrap();
    }
    assert_eq!(
        active.ping(now + Duration::from_secs(119)),
        Err(SessionError::Limit)
    );
}

#[test]
fn preserves_exact_info_payload_and_accepts_reordered_keys() {
    let now = Instant::now();
    let mut active = session();
    active.post(Info::FrontendOpenOrders, now).unwrap();
    let original = r#"[{"precise":123456789012345678.123456,"size":"0.123456789012345678901234"}]"#;
    let message = format!(
        r#"{{"data":{{"response":{{"payload":{{"data":{original},"type":"frontendOpenOrders"}},"type":"info"}},"id":1}},"channel":"post"}}"#
    );
    assert!(matches!(
        active.receive(&message, now, 360_000),
        Ok(Event::Info { id: 1, data }) if data.get() == original
    ));
}
