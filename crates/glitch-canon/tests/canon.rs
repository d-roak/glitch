#![allow(
    clippy::disallowed_types,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used
)]

use glitch_canon::{
    Clock, DecimalString, EncodeError, FixedClock, Indent, Jcs, PyJson, Strict, Value, sha256_file,
    sha256_hex,
};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Order {
    amount: DecimalString,
}

#[test]
fn rejects_ambiguous_documents_and_non_string_money() {
    for input in [
        r#"{"amount":"1","amount":"2"}"#,
        r#"{"nested":[{"a":1,"\u0061":2}]}"#,
        r#"{"amount":"1","extra":0}"#,
        r#"{"amount":NaN}"#,
        r#"{"amount":Infinity}"#,
        r#"{"amount":-Infinity}"#,
        r#"{"amount":1.25}"#,
        r#"{"amount":1}"#,
        r#"{"amount":"NaN"}"#,
    ] {
        assert!(
            Strict::decode::<Order>(input.as_bytes()).is_err(),
            "{input}"
        );
    }
    for input in [
        "-9223372036854775809",
        "9223372036854775808",
        "1e9999",
        "0 1",
    ] {
        assert!(Strict::value(input.as_bytes()).is_err(), "{input}");
    }

    let order: Order = Strict::decode(br#"{"amount":"-0.000"}"#).unwrap();
    assert_eq!(order.amount.as_str(), "-0.000");
    assert_eq!(
        PyJson::legacy().encode(&Value::from(order.amount)).unwrap(),
        "\"-0.000\"\n"
    );
    assert!(matches!(
        Strict::value(b"-9223372036854775808").unwrap(),
        Value::Integer(i64::MIN)
    ));
}

#[test]
fn python_formatting_and_key_order() {
    let value =
        Strict::value(r#"{"z":[1e-5,1e16,5e-324,-0.0,0.0001,1e15],"a":"😀é\u007f"}"#.as_bytes())
            .unwrap();
    assert_eq!(
        PyJson::new(Indent::Compact, false).encode(&value).unwrap(),
        r#"{"z": [1e-05, 1e+16, 5e-324, -0.0, 0.0001, 1000000000000000.0], "a": "\ud83d\ude00\u00e9\u007f"}"#,
    );
    assert!(PyJson::legacy().encode(&Value::Float(f64::NAN)).is_err());
}

#[test]
fn jcs_uses_utf16_order_and_ecmascript_number_thresholds() {
    let value =
        Strict::value(r#"{"\ue000":1e21,"😀":[1e-6,1e-7,-0.0,1e20],"text":"é\n"}"#.as_bytes())
            .unwrap();
    assert_eq!(
        Jcs::encode(&value).unwrap(),
        r#"{"text":"é\n","😀":[0.000001,1e-7,0,100000000000000000000],"":1e+21}"#
    );
    assert!(Jcs::encode(&Value::Float(f64::INFINITY)).is_err());
    assert!(Jcs::encode(&Value::Integer(i64::MAX)).is_err());
}

#[test]
fn rejects_aliases_across_the_large_object_key_check() {
    let keys = r#""a":0,"b":1,"c":2,"d":3,"e":4,"f":5,"g":6,"h":7"#;
    let valid = format!(r#"{{{keys},"i":8,"j":9}}"#);
    assert!(matches!(
        Strict::value(valid.as_bytes()).unwrap(),
        Value::Object(entries) if entries.len() == 10
    ));
    for tail in [
        r#""\u0061":8"#,
        r#""i":8,"\u0061":9"#,
        r#""i":8,"\u0069":9"#,
    ] {
        let input = format!("{{{keys},{tail}}}");
        let error = Strict::value(input.as_bytes()).unwrap_err();
        assert!(error.to_string().contains("duplicate JSON key"));
    }
}

#[test]
fn rejects_duplicate_keys_before_encoding_children() {
    for keys in [["z", "a", "z"], ["\u{e000}", "😀", "\u{e000}"]] {
        let value = Value::Object(vec![
            (keys[0].to_owned(), Value::Float(f64::NAN)),
            (keys[1].to_owned(), Value::Null),
            (keys[2].to_owned(), Value::Null),
        ]);
        assert_eq!(Jcs::encode(&value), Err(EncodeError::DuplicateKey));
        for sort_keys in [true, false] {
            assert_eq!(
                PyJson::new(Indent::Compact, sort_keys).encode(&value),
                Err(EncodeError::DuplicateKey),
            );
        }
    }
}

#[test]
fn python_indented_bytes_and_legacy_digest_match_python() {
    let value = Strict::value(
        br#"{"z":{"b":[1,"\u00e9",null],"a":true},"code_sha256":{"data.py":"x"},"n":"1.50"}"#,
    )
    .unwrap();
    let encoded = PyJson::new(Indent::TwoSpaces, false)
        .encode(&value)
        .unwrap()
        + "\n";
    assert_eq!(
        encoded,
        "{\n  \"z\": {\n    \"b\": [\n      1,\n      \"\\u00e9\",\n      null\n    ],\n    \"a\": true\n  },\n  \"code_sha256\": {\n    \"data.py\": \"x\"\n  },\n  \"n\": \"1.50\"\n}\n"
    );
    let file = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("python-indented.json");
    std::fs::write(&file, &encoded).unwrap();
    assert_eq!(
        sha256_file(&file).unwrap(),
        "9b3dc6c200da873c28316741990267a44402f0900319725fd3cdab577e3d2096"
    );
    assert_eq!(
        PyJson::legacy_digest(&value).unwrap().as_str(),
        "2b4d2cc38484cb2bdd02cf06e8c0149edb88ec07025ae41415c29f6a368eafc7"
    );
}

#[test]
fn clock_and_sha256_vectors() {
    let clock: &dyn Clock = &FixedClock {
        wall_ms: 100,
        monotonic_ms: 7,
    };
    assert_eq!((clock.wall_ms(), clock.monotonic_ms()), (100, 7));
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn jcs_number_edge_cases() {
    let vectors = [
        (0x0000_0000_0000_0001, "5e-324"),
        (0x7fef_ffff_ffff_ffff, "1.7976931348623157e+308"),
        (0x4430_0000_0000_0000, "295147905179352830000"),
        (0x44b5_2d02_c7e1_4af5, "9.999999999999997e+22"),
        (0x44b5_2d02_c7e1_4af6, "1e+23"),
        (0x44b5_2d02_c7e1_4af7, "1.0000000000000001e+23"),
        (0x444b_1ae4_d6e2_ef4f, "999999999999999900000"),
        (0x4314_3ff3_c1cb_0959, "1424953923781206.2"),
    ];
    for (bits, expected) in vectors {
        assert_eq!(
            Jcs::encode(&Value::Float(f64::from_bits(bits))).unwrap(),
            expected
        );
    }
}

#[test]
fn manifest_wire_types_reject_unknown_fields() {
    use glitch_canon::manifest::{CodeManifest, LegacyManifest};
    let archived: LegacyManifest =
        Strict::decode(br#"{"code_sha256":{"data.py":"recorded"}}"#).unwrap();
    assert_eq!(archived.code_sha256["data.py"], "recorded");
    let new: CodeManifest =
        Strict::decode(br#"{"schema_version":1,"dirty":true,"toolchain":"rustc","files":{}}"#)
            .unwrap();
    assert!(new.dirty);
    assert!(
        Strict::decode::<CodeManifest>(
            br#"{"schema_version":1,"dirty":false,"toolchain":"rustc","files":{},"unknown":0}"#
        )
        .is_err()
    );
}
