#![allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "fixed test fixtures and assertions"
)]

use std::time::{Duration, Instant};

use glitch_exec_hl::websocket::{Event, Info, Session, SessionError};
use glitch_num::Instrument;
use serde_json::{Value, json};

const USER: &str = "0x0000000000000000000000000000000000000001";

fn session() -> Session {
    Session::new(
        Instrument::new("BTC", 5).unwrap(),
        USER,
        Duration::from_secs(2),
    )
    .unwrap()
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
    let [book, candle] = session.subscriptions();
    assert_eq!(
        book,
        json!({"method":"subscribe","subscription":{"type":"l2Book","coin":"BTC"}})
    );
    assert_eq!(
        candle,
        json!({"method":"subscribe","subscription":{"type":"candle","coin":"BTC","interval":"1m"}})
    );
    let now = Instant::now();
    let state = session.post(Info::ClearinghouseState, now).unwrap();
    let orders = session.post(Info::OpenOrders, now).unwrap();
    assert_eq!(
        state,
        json!({"method":"post","id":1,"request":{"type":"info","payload":{"type":"clearinghouseState","user":USER}}})
    );
    let ack = json!({"channel":"subscriptionResponse","data":book});
    assert!(matches!(
        session.receive(&ack.to_string(), now, 120_000),
        Ok(Event::Control)
    ));
    assert!(
        matches!(session.receive(&reply(2,"openOrders",json!([])).to_string(),now,120_000),Ok(Event::Info {id: 2, data}) if data == json!([]))
    );
    assert!(matches!(
        session.receive(
            &reply(1, "clearinghouseState", json!({"time":120000})).to_string(),
            now,
            120_000
        ),
        Ok(Event::Info { id: 1, .. })
    ));
    assert_eq!(orders["id"], 2);
}

#[test]
fn disconnect_discards_pending_posts_and_keeps_old_session_terminal() {
    let mut session = session();
    let now = Instant::now();
    session.post(Info::OpenOrders, now).unwrap();
    session.transport_lost();
    assert_eq!(session.pending_count(), 0);
    assert_eq!(
        session.post(Info::OpenOrders, now),
        Err(SessionError::TransportLost)
    );
    let old = reply(1, "openOrders", json!([]));
    assert!(matches!(
        session.receive(&old.to_string(), now, 120_000),
        Err(SessionError::TransportLost)
    ));
}

#[test]
fn stale_and_future_books_are_rejected() {
    for wall in [119_999, 122_001] {
        let now = Instant::now();
        let mut session = session();
        assert!(matches!(
            session.receive(&fixture()["book"].to_string(), now, wall),
            Err(SessionError::StaleMarket)
        ));
        assert!(matches!(
            session.receive(&fixture()["book"].to_string(), now, 120_000),
            Ok(Event::Book(_))
        ));
    }
}

#[test]
fn validates_market_frames() {
    let now = Instant::now();
    let fixture = fixture();
    let mut session = session();
    assert!(
        matches!(session.receive(&fixture["candle"].to_string(),now,120_000), Ok(Event::Candles(candles)) if candles[0].close_ms == 119_999)
    );
    assert!(
        matches!(session.receive(&fixture["book"].to_string(),now,120_000), Ok(Event::Book(book)) if book.time_ms == 120_000)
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
    invalid_candle["data"][0]["T"] = json!(60_000);
    let mut negative_size = data["book"].clone();
    negative_size["data"]["levels"][0][0]["sz"] = json!("-1");
    let mut wrong_interval = data["candle"].clone();
    wrong_interval["data"][0]["i"] = json!("5m");
    let mut invalid_range = data["candle"].clone();
    invalid_range["data"][0]["h"] = json!("98");
    for frame in [
        "{".into(), wrong_coin.to_string(), crossed.to_string(), invalid_candle.to_string(),
        negative_size.to_string(), wrong_interval.to_string(), invalid_range.to_string(),
        reply(2, "openOrders", json!([])).to_string(),
        reply(1, "clearinghouseState", json!({})).to_string(),
        reply(1, "openOrders", Value::Null).to_string(),
        json!({"channel":"post","data":{"id":1,"response":{"type":"error","payload":"rejected"}}}).to_string(),
        json!({"channel":"subscriptionResponse","data":{"method":"subscribe","subscription":{"type":"candle","coin":"ETH","interval":"1m"}}}).to_string(),
        json!({"channel":"unexpected","data":null}).to_string(),
    ] {
        let now = Instant::now();
        let mut session = session();
        session.post(Info::OpenOrders, now).unwrap();
        assert!(matches!(session.receive(&frame,now,120_000), Err(SessionError::Protocol)));
        session.transport_lost();
        assert_eq!(session.pending_count(), 0);
        assert_eq!(session.post(Info::OpenOrders, now), Err(SessionError::Protocol));
    }
}

#[test]
fn duplicate_response_is_terminal() {
    let now = Instant::now();
    let mut session = session();
    session.post(Info::OpenOrders, now).unwrap();
    let frame = reply(1, "openOrders", json!([])).to_string();
    assert!(session.receive(&frame, now, 120_000).is_ok());
    assert!(matches!(
        session.receive(&frame, now, 120_000),
        Err(SessionError::Protocol)
    ));
}

#[test]
fn expired_posts_suspend_the_session_even_when_other_frames_arrive() {
    let now = Instant::now();
    let mut session = session();
    session.post(Info::OpenOrders, now).unwrap();
    assert_eq!(
        session.check_deadlines(now + Duration::from_millis(1999)),
        Ok(())
    );
    assert!(matches!(
        session.receive(
            &fixture()["book"].to_string(),
            now + Duration::from_secs(2),
            120_000
        ),
        Err(SessionError::TransportLost)
    ));
    assert_eq!(session.pending_count(), 0);
}

#[test]
fn local_validation_bounds_in_flight_requests() {
    let instrument = Instrument::new("BTC", 5).unwrap();
    assert!(Session::new(instrument.clone(), "invalid", Duration::from_secs(1)).is_err());
    assert!(Session::new(instrument, USER, Duration::ZERO).is_err());
    let now = Instant::now();
    let mut session = session();
    assert_eq!(
        session.post(Info::OrderStatus("bad"), now),
        Err(SessionError::InvalidRequest)
    );
    let cloid = "0x00000000000000000000000000000010";
    assert_eq!(
        session.post(Info::OrderStatus(cloid), now).unwrap()["request"]["payload"]["oid"],
        cloid
    );
    for _ in 1..100 {
        session.post(Info::OpenOrders, now).unwrap();
    }
    assert_eq!(
        session.post(Info::OpenOrders, now),
        Err(SessionError::InvalidRequest)
    );
}

#[test]
fn stale_and_future_candle_updates_are_rejected() {
    for wall in [59_999, 182_000] {
        let mut session = session();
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
            session().receive(&frame, now, 120_000),
            Err(SessionError::Protocol)
        ));
    }
    let forming = json!({"channel":"candle","data":{
        "s":"BTC","i":"1m","t":120000,"T":179999,"o":"100","h":"102","l":"99","c":"101","v":"1.5","n":2
    }});
    assert!(matches!(
        session().receive(&forming.to_string(), now, 120_000),
        Ok(Event::Candles(candles)) if candles[0].close_ms == 179_999
    ));
}
