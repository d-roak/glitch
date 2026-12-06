use glitch_exec_hl::{OrderOutcome, OrderResponseError, Side, TimeInForce, parse_order_response};
use glitch_num::{Dec, Price, Qty};

const CLIENT_ID: &str = "0x00000000000000000000000000000001";

#[allow(clippy::unwrap_used, reason = "fixed decimal fixtures")]
fn parse(body: &str, side: Side, tif: TimeInForce) -> Result<OrderOutcome, OrderResponseError> {
    parse_order_response(
        body.as_bytes(),
        CLIENT_ID,
        side,
        tif,
        Qty::new(Dec::parse("1.250").unwrap()).unwrap(),
        Price::new(Dec::parse("100.01").unwrap()).unwrap(),
    )
}

fn order(result: &str) -> String {
    format!(r#"{{"status":"ok","response":{{"type":"order","data":{{"statuses":[{result}]}}}}}}"#)
}

#[test]
#[allow(clippy::unwrap_used, reason = "fixed decimal fixtures")]
fn accounts_for_partial_fill_at_exact_decimal_limit() {
    let reply = order(&format!(
        r#"{{"filled":{{"oid":18446744073709551615,"totalSz":"0.1234567890123456789","avgPx":"100.01","cloid":"{CLIENT_ID}"}}}}"#
    ));
    for side in [Side::Buy, Side::Sell] {
        let result = parse(&reply, side, TimeInForce::Ioc).unwrap();
        let OrderOutcome::Filled {
            order_id,
            quantity,
            average_price,
        } = result
        else {
            unreachable!("expected a fill");
        };
        assert_eq!(order_id, u64::MAX);
        assert!(
            quantity
                .as_dec()
                .compare(&Dec::parse("0.1234567890123456789").unwrap())
                .is_eq()
        );
        assert!(
            average_price
                .as_dec()
                .compare(&Dec::parse("100.01").unwrap())
                .is_eq()
        );
    }
}

#[test]
fn resting_requires_gtc_and_matching_client_id_when_present() {
    let reply = order(r#"{"resting":{"oid":1}}"#);
    assert!(matches!(
        parse(&reply, Side::Buy, TimeInForce::Gtc),
        Ok(OrderOutcome::Resting { order_id: 1 })
    ));
    assert_eq!(
        parse(&reply, Side::Buy, TimeInForce::Ioc).err(),
        Some(OrderResponseError::Unknown)
    );
    let mismatch = order(r#"{"resting":{"oid":1,"cloid":"other"}}"#);
    assert_eq!(
        parse(&mismatch, Side::Buy, TimeInForce::Gtc).err(),
        Some(OrderResponseError::Unknown)
    );
}

#[test]
fn only_explicit_rejections_are_definitive_and_exchange_text_is_redacted() {
    let marker = "sensitive-exchange-text";
    let replies = [
        format!(r#"{{"status":"err","response":"{marker}"}}"#),
        order(&format!(r#"{{"error":"{marker}"}}"#)),
        order(&format!(r#"{{"unexpected":"{marker}"}}"#)),
    ];
    for (reply, expected) in replies.iter().zip([
        OrderResponseError::Rejected,
        OrderResponseError::Rejected,
        OrderResponseError::Unknown,
    ]) {
        let outcome = parse(reply, Side::Buy, TimeInForce::Ioc);
        assert_eq!(outcome.as_ref().err(), Some(&expected));
        assert!(!format!("{outcome:?} {expected}").contains(marker));
    }
}

#[test]
fn malformed_or_out_of_bounds_fills_remain_unknown() {
    for (result, side) in [
        (
            r#"{"filled":{"oid":1,"totalSz":"1.2500000000000000001","avgPx":"100.01"}}"#,
            Side::Buy,
        ),
        (
            r#"{"filled":{"oid":1,"totalSz":"1","avgPx":"100.0100000000000000001"}}"#,
            Side::Buy,
        ),
        (
            r#"{"filled":{"oid":1,"totalSz":"1","avgPx":"100.0099999999999999999"}}"#,
            Side::Sell,
        ),
        (
            r#"{"filled":{"oid":1,"totalSz":"0","avgPx":"100"}}"#,
            Side::Buy,
        ),
        (
            r#"{"filled":{"oid":1,"totalSz":"1","avgPx":"NaN"}}"#,
            Side::Buy,
        ),
        (
            r#"{"filled":{"oid":1,"totalSz":1,"avgPx":"100"}}"#,
            Side::Buy,
        ),
        (
            r#"{"filled":{"oid":true,"totalSz":"1","avgPx":"100"}}"#,
            Side::Buy,
        ),
        (
            r#"{"filled":{"oid":-1,"totalSz":"1","avgPx":"100"}}"#,
            Side::Buy,
        ),
        (
            r#"{"filled":{"oid":1,"oid":2,"totalSz":"1","avgPx":"100"}}"#,
            Side::Buy,
        ),
        (
            r#"{"filled":{"oid":1,"totalSz":"1","avgPx":"100","cloid":null}}"#,
            Side::Buy,
        ),
        (r#"{"error":"rejected","resting":{"oid":1}}"#, Side::Buy),
        (r#"{"error":false}"#, Side::Buy),
        (r#"{"resting":[1]}"#, Side::Buy),
        (r#"{"error":"one"},{"error":"two"}"#, Side::Buy),
        ("", Side::Buy),
    ] {
        assert_eq!(
            parse(&order(result), side, TimeInForce::Gtc).err(),
            Some(OrderResponseError::Unknown),
            "{result}"
        );
    }
}

#[test]
fn response_fields_may_arrive_out_of_order_but_must_be_unique() {
    let reply = r#"{"response":{"data":{"statuses":[{"resting":{"oid":18446744073709551615}}]},"type":"order"},"status":"ok"}"#;
    assert!(matches!(
        parse(reply, Side::Sell, TimeInForce::Gtc),
        Ok(OrderOutcome::Resting { order_id: u64::MAX })
    ));

    for malformed in [
        r#"{"status":"err","response":"rejected","status":"err"}"#,
        r#"{"status":"err","response":"rejected","extra":false}"#,
        r#"{"status":"err","response":"rejected"} {}"#,
        r#"{"status":"ok","response":{"type":"order","data":[[{"error":"rejected"}]]}}"#,
        r#"{"status":"ok","response":{"type":"cancel","data":{"statuses":[{"error":"rejected"}]}}}"#,
        r#"["err","rejected"]"#,
    ] {
        assert_eq!(
            parse(malformed, Side::Sell, TimeInForce::Gtc).err(),
            Some(OrderResponseError::Unknown),
            "{malformed}"
        );
    }
}
