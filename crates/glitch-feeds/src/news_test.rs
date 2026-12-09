use super::*;

#[test]
fn mock_feeds_use_wire_formats_and_crypto_filters() -> crate::Result<()> {
    let (status, data) = route(true, None, "/api/news", "", 1_800_000_000_000);
    assert_eq!(status, 200);
    let items = data
        .get("items")
        .and_then(serde_json::Value::as_array)
        .ok_or("missing item array")?;
    assert_eq!(items.len(), 3);
    assert_eq!(data.pointer("/items/0/assets"), Some(&json!(["ETH"])));
    assert_eq!(
        data.pointer("/items/0/author"),
        Some(&json!("Example Protocol Team"))
    );
    assert_eq!(
        data.pointer("/items/0/excerpt"),
        Some(&json!(
            "A mock recap of ETH client testing and documentation updates."
        ))
    );
    let (_, filtered) = route(
        true,
        None,
        "/api/news",
        "asset=BTC&company=coinbase&q=scheduled",
        0,
    );
    assert_eq!(filtered.pointer("/items/0/assets"), Some(&json!(["BTC"])));
    assert_eq!(route(true, None, "/api/news", "asset=GOLD", 0).0, 400);
    assert_eq!(
        route(false, None, "/api/news", "", 0).1.get("items"),
        Some(&json!([]))
    );
    Ok(())
}

#[test]
fn parser_refuses_dtd_and_unsafe_links_and_caps_text() -> crate::Result<()> {
    assert!(parse(b"<!DOCTYPE rss><rss/>", "test", None).is_err());
    let xml = |link: &str| {
        format!(
            r#"<rss><channel><item><title>BTC &amp; SOL</title><link>{link}</link><pubDate>Wed, 31 Dec 1969 22:30:00 GMT</pubDate><description><![CDATA[<b>{}</b>]]></description><content>Private full article</content></item></channel></rss>"#,
            "é".repeat(300)
        )
    };
    let safe = parse(
        xml("https://example.com/?utm_source=somewhere#top").as_bytes(),
        "test",
        None,
    )?;
    let item = safe.first().ok_or("missing parsed article")?;
    assert_eq!(item.canonical_link, "https://example.com/");
    assert_eq!(item.title, "BTC & SOL");
    assert_eq!(item.excerpt.chars().count(), 280);
    assert!(parse(xml("javascript:alert(1)").as_bytes(), "test", None)?.is_empty());
    Ok(())
}

#[test]
fn filters_validate_query_and_use_an_exclusive_timestamp() -> crate::Result<()> {
    let now = 1_800_000_000_000;
    let (_, body) = route(true, None, "/api/news", "", now);
    let first = body
        .pointer("/items/0/published")
        .and_then(serde_json::Value::as_i64)
        .ok_or("missing date")?;
    let (_, page) = route(true, None, "/api/news", &format!("before={first}"), now);
    assert_eq!(page.pointer("/items/0/source"), Some(&json!("mock-wire")));
    assert_eq!(route(true, None, "/api/news", "q=one&q=two", now).0, 400);
    let (_, health) = route(true, None, "/api/news/sources", "", now);
    assert_eq!(health.pointer("/sources/0/status"), Some(&json!("ok")));
    assert_eq!(health.pointer("/sources/0/last_fetch"), Some(&json!(now)));
    Ok(())
}
