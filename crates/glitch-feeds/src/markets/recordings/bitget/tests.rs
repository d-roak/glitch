#![allow(clippy::indexing_slicing, clippy::unwrap_used)]

use super::*;

fn frame(received_ms: i64, frame: Value) -> String {
    format!("{}\n", json!({"received_ms": received_ms, "frame": frame}))
}

fn depth(product: &str, action: &str, seq: i64, prev: i64, bids: Value) -> Value {
    json!({
        "arg": {"instType": product, "symbol": "BTCUSDT", "topic": "books"},
        "action": action,
        "data": [{"seq": seq, "pseq": prev.to_string(), "ts": "99",
            "b": bids, "a": [["11", "2"]], "maxDepth": "1000"}]
    })
}

fn trade(product: &str) -> Value {
    json!({
        "arg": {"instType": product, "symbol": "BTCUSDT", "topic": "publicTrade"},
        "action": "update",
        "data": [{"i": "891000000000000001", "T": "97", "S": "sell",
            "p": "10.000000000000000001", "v": "0.001", "isRPI": "no"}]
    })
}

#[test]
fn imports_both_products_with_exact_values_and_a_snapshot_bridge() {
    for (product, instrument) in [("spot", "BTCUSDT"), ("usdt-futures", "BTCUSDT-PERP")] {
        let dir = tempfile::tempdir().unwrap();
        let mut sources = Sources::load(None).unwrap();
        sources.recording.depth = 1;
        let input = [
            frame(
                100,
                depth(product, "snapshot", 20, 0, json!([["10", "1"], ["9", "2"]])),
            ),
            frame(101, depth(product, "update", 23, 18, json!([["9", "3"]]))),
            frame(102, depth(product, "update", 30, 23, json!([["10", "4"]]))),
            frame(103, trade(product)),
        ]
        .concat();
        assert_eq!(
            import(dir.path(), &sources, instrument, 104, input.as_bytes()).unwrap(),
            4
        );
        let (_, page) = replay(
            dir.path(),
            &sources,
            &format!("bitget/{instrument}"),
            "",
            104,
        )
        .unwrap();
        let rows = page["events"].as_array().unwrap();
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[0]["reason"], "disconnect");
        assert_eq!(rows[2]["bids"].as_array().unwrap().len(), 1);
        assert_eq!(rows[2]["bids"][0]["price"], "10");
        assert_eq!(rows[3]["bids"][0]["size"], "4");
        assert_eq!(rows[4]["side"], "sell");
        assert_eq!(rows[4]["price"], "10.000000000000000001");
        assert_eq!(rows[4]["id"], "891000000000000001");
        assert_eq!(rows[4]["venue_ms"], 97);
        assert_eq!(rows[4]["received_ms"], 103);
        assert_eq!(rows[4]["time_basis"], "venue");
        assert_eq!(rows[5]["reason"], "disconnect");
        assert_eq!(rows[5]["time_basis"], "receipt");
    }
}

#[test]
fn rejects_bad_frames_and_preserves_a_gap_and_the_valid_prefix() {
    let spot = "spot";
    let mut floating_trade = trade(spot);
    floating_trade["data"][0]["p"] = json!(10.1);
    for (bad, reason) in [
        (
            frame(102, depth(spot, "update", 40, 20, json!([]))),
            "sequence",
        ),
        (
            frame(102, depth(spot, "update", 40, 0, json!([]))),
            "sequence",
        ),
        (
            frame(102, depth(spot, "update", 40, 23, json!([["10", "-1"]]))),
            "malformed",
        ),
        (
            frame(102, depth(spot, "update", 40, 23, json!([["12", "1"]]))),
            "malformed",
        ),
        (frame(102, trade("usdt-futures")), "malformed"),
        (frame(102, floating_trade), "malformed"),
        (frame(100, trade(spot)), "malformed"),
        ("{\n".into(), "malformed"),
        ("x".repeat(MAX_FRAME as usize + 1), "overflow"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let sources = Sources::load(None).unwrap();
        let input = [
            frame(100, depth(spot, "snapshot", 20, 0, json!([["10", "1"]]))),
            frame(101, depth(spot, "update", 23, 20, json!([]))),
            bad,
            frame(103, trade(spot)),
        ]
        .concat();
        assert!(import(dir.path(), &sources, "BTCUSDT", 104, input.as_bytes()).is_err());
        let (_, page) = replay(dir.path(), &sources, "bitget/BTCUSDT", "", 104).unwrap();
        assert_eq!(page["events"].as_array().unwrap().len(), 4);
        assert_eq!(page["events"][3]["reason"], reason);

        let update_without_snapshot = frame(104, depth(spot, "update", 24, 23, json!([])));
        assert!(
            import(
                dir.path(),
                &sources,
                "BTCUSDT",
                104,
                update_without_snapshot.as_bytes()
            )
            .is_err()
        );
        let fresh_snapshot = frame(105, depth(spot, "snapshot", 1, 0, json!([["10", "1"]])));
        assert_eq!(
            import(
                dir.path(),
                &sources,
                "BTCUSDT",
                105,
                fresh_snapshot.as_bytes()
            )
            .unwrap(),
            1
        );
    }
}

#[test]
fn older_configs_gain_disabled_bitget_replay_streams() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("live-sources.toml");
    let defaults = include_str!("../../../../../../config/live-sources.toml");
    let (older, _) = defaults.split_once("[venues.bitget]").unwrap();
    std::fs::write(&path, older).unwrap();
    let sources = Sources::load(Some(&path)).unwrap();
    assert!(sources.supports("bitget", "SOLUSDT-PERP"));
    assert!(!sources.supports("bitget", "DOGEUSDT"));
    let health = sources.health(false);
    let bitget = health
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["venue"] == "bitget")
        .unwrap();
    assert_eq!(bitget["state"], "disabled");
}

#[test]
fn zero_size_update_deletes_the_level() {
    let dir = tempfile::tempdir().unwrap();
    let mut sources = Sources::load(None).unwrap();
    sources.recording.depth = 1;
    let input = [
        frame(
            100,
            depth("spot", "snapshot", 20, 0, json!([["10", "1"], ["9", "2"]])),
        ),
        frame(101, depth("spot", "update", 23, 20, json!([["10", "0"]]))),
    ]
    .concat();
    assert_eq!(
        import(dir.path(), &sources, "BTCUSDT", 102, input.as_bytes()).unwrap(),
        2
    );
    let (_, page) = replay(dir.path(), &sources, "bitget/BTCUSDT", "", 102).unwrap();
    let events = page["events"].as_array().unwrap();
    let books: Vec<_> = events
        .iter()
        .filter(|event| event["bids"].is_array())
        .collect();
    assert_eq!(books.last().unwrap()["bids"][0]["price"], "9");
}

#[test]
fn orders_fills_within_a_frame_by_venue_time() {
    let dir = tempfile::tempdir().unwrap();
    let sources = Sources::load(None).unwrap();
    let fills = json!({
        "arg": {"instType": "usdt-futures", "symbol": "BTCUSDT", "topic": "publicTrade"},
        "action": "update",
        "data": [
            {"i": "2", "T": "98", "S": "buy", "p": "10", "v": "1"},
            {"i": "1", "T": "97", "S": "sell", "p": "10", "v": "1"}
        ]
    });
    let input = frame(100, fills);
    assert_eq!(
        import(dir.path(), &sources, "BTCUSDT-PERP", 101, input.as_bytes()).unwrap(),
        2
    );
    let (_, page) = replay(dir.path(), &sources, "bitget/BTCUSDT-PERP", "", 101).unwrap();
    let sides: Vec<_> = page["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|event| event["side"].as_str())
        .collect();
    assert_eq!(sides, ["sell", "buy"]);
}
