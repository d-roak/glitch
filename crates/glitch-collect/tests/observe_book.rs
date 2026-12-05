use glitch_canon::PyJson;
use glitch_collect::observe::validate_book;

const RESPONSE: &str = include_str!("fixtures/book-response.json");
const RECEIVED: u64 = 7_200_123_456;

#[test]
fn book_component_matches_python_bytes() -> Result<(), Box<dyn std::error::Error>> {
    let book = validate_book(RESPONSE.as_bytes(), "BTC", RECEIVED)?;
    assert_eq!(
        PyJson::legacy().encode(&book)?,
        include_str!("fixtures/book-component.json")
    );
    Ok(())
}

#[test]
fn rejects_malformed_books() {
    for (from, to) in [
        (r#""BTC""#, r#""xyz:BTC""#),
        ("7200123456", "7200093455"),
        ("7200123456", "7200125457"),
        ("7200123456", "-1"),
        (r#""99""#, r#""102""#),
        (r#""98""#, r#""99""#),
        (r#""103""#, r#""101""#),
        (r#""2.00""#, r#""-1""#),
        (r#""2.00""#, r#""NaN""#),
        (r#""2.00""#, "2.0"),
        (r#""n":1"#, r#""n":true"#),
        (r#""n":1"#, r#""n":0"#),
        (r#""n":1"#, r#""n":1,"n":1"#),
        (r#""n":1"#, r#""n":1,"surprise":true"#),
        (r#""n":1"#, r#""surprise":1"#),
        (r#""coin":"BTC""#, r#""coin":"BTC","surprise":true"#),
        (
            r#"[{"px":"99","sz":"2.00","n":1},{"px":"98","sz":"1","n":2}]"#,
            "[]",
        ),
    ] {
        assert_ne!(from, to);
        assert!(RESPONSE.contains(from), "{from}");
        let malformed = RESPONSE.replace(from, to);
        assert!(
            validate_book(malformed.as_bytes(), "BTC", RECEIVED).is_err(),
            "{malformed}"
        );
    }
}

#[test]
fn accepts_receipt_skew_at_both_limits() {
    for received in [RECEIVED - 2_000, RECEIVED + 30_000] {
        assert!(validate_book(RESPONSE.as_bytes(), "BTC", received).is_ok());
    }
}

#[test]
fn rejects_more_than_twenty_levels() {
    let bids = (1..=21)
        .rev()
        .map(|px| format!(r#"{{"px":"{px}","sz":"1","n":1}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let body = format!(
        r#"{{"coin":"BTC","time":{RECEIVED},"levels":[[{bids}],[{{"px":"22","sz":"1","n":1}}]]}}"#
    );
    assert!(validate_book(body.as_bytes(), "BTC", RECEIVED).is_err());
}
