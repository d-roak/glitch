#![allow(clippy::unwrap_used)]

use super::*;

const FIXTURE: &str = include_str!("companies_test.toml");

fn fixture() -> Registry {
    Registry::parse(FIXTURE).unwrap()
}

#[test]
fn curated_registry_has_unique_sourced_crypto_profiles() -> crate::Result<()> {
    let registry = Registry::parse(CURATED)?;
    assert_eq!(registry.companies.len(), 25);
    for invalid in [
        FIXTURE.replace("2026-12-09", "2026-02-29"),
        FIXTURE.replace("https://example.com/", "javascript:alert(1)"),
        FIXTURE.replace("source = \"https://example.com/\", ", ""),
        FIXTURE.replace("class = \"crypto\"", "class = \"rwa\""),
        FIXTURE.replace("Example Venue", "EXAMPLE-EXCHANGE"),
        FIXTURE.replace("BTC-USD", "GOLD-USD"),
        format!("{FIXTURE}\n{FIXTURE}"),
        format!(
            "{FIXTURE}\n{}",
            FIXTURE.replace("example-exchange", "second-company")
        ),
    ] {
        assert!(Registry::parse(&invalid).is_err(), "{invalid}");
    }
    Ok(())
}

#[test]
fn queries_filter_and_details_expose_news() {
    let requests = [
        ("type=exchange&q=Example+Venue", 200, 1),
        ("q=example%20crypto", 200, 1),
        ("type=miner", 200, 0),
        ("type=fake", 400, 0),
        ("q=x&q=y", 400, 0),
        ("asset=rwa", 400, 0),
    ];
    let registry = fixture();
    let registry = Some(&registry);
    for (query, expected, count) in requests {
        let (status, payload) = respond(registry, "/api/companies", query, |_| unreachable!());
        assert_eq!(status, expected, "{query}");
        assert_eq!(
            payload
                .get("companies")
                .and_then(Value::as_array)
                .map_or(0, Vec::len),
            count
        );
    }
    let (status, details) = respond(registry, "/api/companies/example-exchange", "", |id| {
        assert_eq!(id, "example-exchange");
        json!([{"title": "Example headline"}])
    });
    assert_eq!(status, 200);
    assert_eq!(
        details.pointer("/company/related_markets/0/value/venue"),
        Some(&json!("coinbase"))
    );
    assert_eq!(
        details.pointer("/recent_news/0/title"),
        Some(&json!("Example headline"))
    );
    assert_eq!(
        respond(registry, "/api/companies/unknown", "", |_| unreachable!()).0,
        404
    );
    assert_eq!(
        respond(
            registry,
            "/api/companies/example-exchange",
            "q=x",
            |_| unreachable!()
        )
        .0,
        400
    );
    let (status, disabled) = list(None, "");
    assert_eq!(status, 200);
    assert_eq!(disabled.get("enabled"), Some(&json!(false)));
}
