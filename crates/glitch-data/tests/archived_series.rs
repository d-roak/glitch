#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::unwrap_used)]

use glitch_data::archived_series::{Reason, Status, ValidatedArchive};
use serde_json::{Value, json};

const FIXTURE: &str = include_str!("fixtures/archived-series.json");

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

fn validate(
    document: &Value,
) -> Result<ValidatedArchive, glitch_data::archived_series::Quarantine> {
    ValidatedArchive::from_json(document.to_string().as_bytes())
}

#[test]
fn rejects_bad_rows_with_named_reasons_and_source_digest() {
    for (field, value, reason) in [
        ("price", json!("0"), Reason::InvalidPrice),
        ("volume", json!("-1"), Reason::InvalidVolume),
        ("volume", json!("1000.0001"), Reason::InvalidVolume),
        ("observed_at_utc_ms", json!(1000), Reason::TimestampOrder),
        (
            "observed_at_utc_ms",
            json!("1970-01-01T01:00:02+01:00"),
            Reason::MalformedArchive,
        ),
        ("observed_at_utc_ms", json!(2100), Reason::Gap),
        (
            "public_at_utc_ms",
            json!(1900),
            Reason::InvalidPublicationTime,
        ),
        ("public_at_utc_ms", Value::Null, Reason::MalformedArchive),
    ] {
        let mut document = fixture();
        document["series"][0]["rows"][1][field] = value;
        let failure = validate(&document).unwrap_err();
        assert_eq!(failure.reason, reason, "{field}");
        assert_eq!(
            failure.source_sha256,
            glitch_canon::sha256_hex(document.to_string().as_bytes())
        );
    }
}

#[test]
fn preserves_the_original_universe_and_hides_future_information() {
    let archive = ValidatedArchive::from_json(FIXTURE.as_bytes()).unwrap();
    let early = archive.as_of(2100);
    assert_eq!(early.len(), 4);
    assert!(early.iter().all(|series| series.status == Status::Active));
    assert_eq!(early[0].rows.len(), 1);
    let late = archive.as_of(5000);
    assert_eq!(
        late.iter().map(|series| series.status).collect::<Vec<_>>(),
        [
            Status::Active,
            Status::Delisted,
            Status::Rugged,
            Status::Disappeared
        ]
    );
    assert!(late[2].rows.is_empty());
    assert!(late[3].rows.is_empty());
    assert_eq!(archive.as_of(1999).len(), 3);
}

#[test]
fn rejects_duplicate_instruments_and_active_series_without_rows() {
    let mut document = fixture();
    document["series"][1]["instrument"] = json!("listed");
    assert_eq!(
        validate(&document).unwrap_err().reason,
        Reason::InvalidCensus
    );
    let mut document = fixture();
    document["series"][0]["rows"] = json!([]);
    assert_eq!(
        validate(&document).unwrap_err().reason,
        Reason::InvalidCensus
    );
}

#[test]
fn checks_jumps_against_prior_returns_and_requires_a_matching_public_event() {
    let mut document = fixture();
    let rows = (1..=22)
        .map(|i| {
            json!({
                "observed_at_utc_ms": i * 1000,
                "public_at_utc_ms": i * 1000 + 100,
                "price": if i <= 21 { "100" } else { "50" },
                "volume": "10",
            })
        })
        .collect::<Vec<_>>();
    document["series"][0]["rows"] = json!(rows);
    let failure = validate(&document).unwrap_err();
    assert_eq!(failure.reason, Reason::UnexplainedPriceJump);
    assert_eq!(failure.row, Some(21));
    let event = &mut document["series"][0]["events"];
    *event = json!([{
        "kind": "split", "effective_at_utc_ms": 22000, "public_at_utc_ms": 22101,
        "price_factor": "0.5", "source": "fixture:split-notice"
    }]);
    assert_eq!(
        validate(&document).unwrap_err().reason,
        Reason::UnexplainedPriceJump
    );
    document["series"][0]["events"][0]["public_at_utc_ms"] = json!(22100);
    document["series"][0]["events"][0]["price_factor"] = json!("0.8");
    assert_eq!(
        validate(&document).unwrap_err().reason,
        Reason::UnexplainedPriceJump
    );
    document["series"][0]["events"][0]["price_factor"] = json!("0.5");
    assert!(validate(&document).is_ok());
}

#[test]
fn rejects_an_archive_that_omits_a_census_instrument() {
    let mut document = fixture();
    document["series"].as_array_mut().unwrap().pop().unwrap();
    let failure = validate(&document).unwrap_err();
    assert_eq!(failure.reason, Reason::InvalidCensus);
    assert_eq!(failure.instrument.as_deref(), Some("missing"));
}

#[test]
fn uses_prior_return_variance_and_does_not_count_the_jump_in_its_own_baseline() {
    let mut document = fixture();
    let rows = (1..=22)
        .map(|i| {
            json!({
                "observed_at_utc_ms": i * 1000,
                "public_at_utc_ms": i * 1000,
                "price": if i == 22 { "109" } else if i % 2 == 0 { "101" } else { "100" },
                "volume": "10",
            })
        })
        .collect::<Vec<_>>();
    document["series"][0]["rows"] = json!(rows);
    assert!(validate(&document).is_ok());
    document["series"][0]["rows"][21]["price"] = json!("115");
    assert_eq!(
        validate(&document).unwrap_err().reason,
        Reason::UnexplainedPriceJump
    );
}
