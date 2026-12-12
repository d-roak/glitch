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

mod custom {
    use std::{fs, path::Path};

    use serde_json::{Value, json};

    use crate::{Queue, Registry, Result, http::Api};

    use super::super::LiveNews;

    const CONFIG: &str = r#"
[[sources]]
id = "configured"
name = "Configured"
url = "https://configured.example.com/feed.xml"
terms = "https://configured.example.com/terms"
enabled = false
"#;

    fn new_api(root: &Path, mock: bool) -> Result<Api> {
        let config = root.join("news.toml");
        fs::write(&config, CONFIG)?;
        Ok(Api {
            registry: Registry::parse(crate::tests::REGISTRY)?,
            root: root.to_path_buf(),
            queue: Queue::new(rusqlite::Connection::open_in_memory()?)?,
            min_free_bytes: 0,
            markets: None,
            live_sources: None,
            // `load` never starts the poller, so these tests make no requests.
            news: if mock {
                None
            } else {
                Some(LiveNews::load(Some(&config), root)?)
            },
            mock,
        })
    }

    fn send(
        api: &Api,
        method: &str,
        target: &str,
        content_type: Option<&str>,
        body: &str,
    ) -> (u16, Value) {
        let content_type =
            content_type.map_or(String::new(), |value| format!("\r\nContent-Type: {value}"));
        api.respond(
            &format!(
                "{method} {target} HTTP/1.1\r\nHost: localhost\r\nOrigin: http://localhost{content_type}\r\nContent-Length: {}",
                body.len()
            ),
            body.as_bytes(),
            "localhost",
        )
    }

    fn add(api: &Api, body: &Value) -> (u16, Value) {
        send(
            api,
            "POST",
            "/api/news/sources",
            Some("application/json"),
            &body.to_string(),
        )
    }

    fn feed(n: usize) -> Value {
        json!({"name": format!("Feed {n}"), "url": format!("https://feed{n}.example.com/rss")})
    }

    fn sources(api: &Api) -> Value {
        let (status, body) = send(api, "GET", "/api/news/sources", None, "");
        assert_eq!(status, 200);
        body.get("sources").cloned().unwrap_or(Value::Null)
    }

    fn count(sources: &Value) -> Option<usize> {
        sources.as_array().map(Vec::len)
    }

    #[test]
    fn custom_feeds_are_added_listed_and_deleted() -> Result<()> {
        let root = tempfile::tempdir()?;
        let api = new_api(root.path(), false)?;
        let (status, created) = add(
            &api,
            &json!({"name": "  My Feed!  ", "url": "https://news.example.com/feed.xml"}),
        );
        assert_eq!(status, 201);
        assert_eq!(
            created.get("source"),
            Some(
                &json!({"id": "custom-my-feed", "name": "My Feed!", "status": "pending",
                "last_fetch": null, "error": null, "terms": null, "custom": true})
            )
        );
        // A repeated slug gets a numeric suffix.
        let (status, second) = add(
            &api,
            &json!({"name": "my feed", "url": "https://other.example.com/feed.xml"}),
        );
        assert_eq!(status, 201);
        assert_eq!(
            second.pointer("/source/id"),
            Some(&json!("custom-my-feed-2"))
        );
        let listed = sources(&api);
        assert_eq!(count(&listed), Some(3));
        assert_eq!(listed.pointer("/0/custom"), Some(&json!(false)));
        assert_eq!(listed.pointer("/1/custom"), Some(&json!(true)));
        let (status, news) = send(&api, "GET", "/api/news", None, "");
        assert_eq!(status, 200);
        assert_eq!(
            news.pointer("/sources/1/id"),
            Some(&json!("custom-my-feed"))
        );

        assert_eq!(
            send(&api, "DELETE", "/api/news/sources/custom-my-feed", None, ""),
            (200, json!({"deleted": true}))
        );
        assert_eq!(count(&sources(&api)), Some(2));
        assert_eq!(
            send(&api, "DELETE", "/api/news/sources/custom-my-feed", None, "").0,
            404
        );
        assert_eq!(
            send(&api, "DELETE", "/api/news/sources/Not_An_Id", None, "").0,
            404
        );
        Ok(())
    }

    #[test]
    fn configured_sources_are_hidden_persisted_and_restored() -> Result<()> {
        let root = tempfile::tempdir()?;
        let api = new_api(root.path(), false)?;
        let delete = |api: &Api| send(api, "DELETE", "/api/news/sources/configured", None, "");
        assert_eq!(delete(&api), (200, json!({"deleted": true})));
        assert_eq!(count(&sources(&api)), Some(0));
        assert_eq!(delete(&api).0, 404);
        let stored: Value =
            serde_json::from_slice(&fs::read(root.path().join("news-custom.json"))?)?;
        assert_eq!(stored, json!({"sources": [], "removed": ["configured"]}));

        let reloaded = new_api(root.path(), false)?;
        assert_eq!(count(&sources(&reloaded)), Some(0));
        let url = "https://configured.example.com/feed.xml";
        let (status, restored) = add(&reloaded, &json!({"name": "Ignored", "url": url}));
        assert_eq!(status, 201);
        assert_eq!(
            restored.get("source"),
            Some(
                &json!({"id": "configured", "name": "Configured", "status": "disabled",
                "last_fetch": null, "error": null, "terms": "https://configured.example.com/terms",
                "custom": false})
            )
        );
        assert_eq!(count(&sources(&reloaded)), Some(1));
        assert_eq!(add(&reloaded, &json!({"name": "Again", "url": url})).0, 409);
        assert_eq!(count(&sources(&new_api(root.path(), false)?)), Some(1));
        Ok(())
    }

    #[test]
    fn custom_feed_writes_reject_invalid_requests() -> Result<()> {
        let root = tempfile::tempdir()?;
        let api = new_api(root.path(), false)?;
        let body = feed(1).to_string();
        assert_eq!(send(&api, "POST", "/api/news/sources", None, &body).0, 415);
        assert_eq!(
            send(&api, "POST", "/api/news/sources", Some("text/plain"), &body).0,
            415
        );
        assert_eq!(
            send(
                &api,
                "POST",
                "/api/news/sources?x=1",
                Some("application/json"),
                &body
            )
            .0,
            400
        );
        assert_eq!(
            add(
                &api,
                &json!({"name": "A", "url": "https://a.example.com/rss", "terms": "x"})
            )
            .0,
            400
        );
        assert_eq!(add(&api, &json!({"name": "A"})).0, 400);
        assert_eq!(
            add(
                &api,
                &json!({"name": "A", "url": "http://a.example.com/rss"})
            )
            .0,
            400
        );
        assert_eq!(
            add(&api, &json!({"name": "A", "url": "https://localhost/rss"})).0,
            400
        );
        assert_eq!(
            add(
                &api,
                &json!({"name": "   ", "url": "https://a.example.com/rss"})
            )
            .0,
            400
        );
        assert_eq!(
            add(
                &api,
                &json!({"name": "a".repeat(121), "url": "https://a.example.com/rss"})
            )
            .0,
            400
        );
        // The longest URL fits the raised body limit; one byte more is refused.
        let long = format!("https://a.example.com/{}", "a".repeat(2048 - 22));
        assert_eq!(
            add(&api, &json!({"name": "A", "url": format!("{long}b")})).0,
            400
        );
        assert_eq!(add(&api, &json!({"name": "A", "url": long})).0, 201);
        assert_eq!(
            add(
                &api,
                &json!({"name": "Dup", "url": "https://configured.example.com/feed.xml"})
            )
            .0,
            409
        );
        assert_eq!(
            send(&api, "DELETE", "/api/news/sources/configured", None, "{}").0,
            400
        );
        assert_eq!(
            send(&api, "DELETE", "/api/news/sources/configured?x=1", None, "").0,
            400
        );
        assert_eq!(
            send(
                &api,
                "PUT",
                "/api/news/sources",
                Some("application/json"),
                &body
            )
            .0,
            405
        );
        assert_eq!(
            send(&api, "POST", "/api/news", Some("application/json"), &body).0,
            405
        );
        assert_eq!(send(&api, "DELETE", "/api/news/sources", None, "").0, 405);
        Ok(())
    }

    #[test]
    fn custom_feeds_stop_at_capacity_and_need_live_news() -> Result<()> {
        let root = tempfile::tempdir()?;
        let api = new_api(root.path(), false)?;
        for n in 0..16 {
            assert_eq!(add(&api, &feed(n)).0, 201);
        }
        assert_eq!(add(&api, &feed(16)).0, 409);
        assert_eq!(add(&api, &feed(0)).0, 409);
        let mock = new_api(root.path(), true)?;
        assert_eq!(add(&mock, &feed(1)).0, 409);
        assert_eq!(
            send(&mock, "DELETE", "/api/news/sources/custom-feed-1", None, "").0,
            409
        );
        Ok(())
    }

    #[test]
    fn bundled_configuration_loads() -> Result<()> {
        let root = tempfile::tempdir()?;
        let config = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/news-sources.toml");
        drop(LiveNews::load(Some(&config), root.path())?);
        Ok(())
    }

    #[test]
    fn custom_feeds_persist_across_restarts() -> Result<()> {
        let root = tempfile::tempdir()?;
        let first = new_api(root.path(), false)?;
        assert_eq!(add(&first, &feed(1)).0, 201);
        assert_eq!(add(&first, &feed(2)).0, 201);
        assert_eq!(
            send(
                &first,
                "DELETE",
                "/api/news/sources/custom-feed-1",
                None,
                ""
            )
            .0,
            200
        );
        let stored: Value =
            serde_json::from_slice(&fs::read(root.path().join("news-custom.json"))?)?;
        assert_eq!(
            stored,
            json!({"sources": [{"id": "custom-feed-2", "name": "Feed 2", "url": "https://feed2.example.com/rss"}], "removed": []})
        );
        assert!(!root.path().join("news-custom.json.tmp").exists());
        let reloaded = new_api(root.path(), false)?;
        let listed = sources(&reloaded);
        assert_eq!(count(&listed), Some(2));
        assert_eq!(listed.pointer("/1/id"), Some(&json!("custom-feed-2")));
        assert_eq!(listed.pointer("/1/status"), Some(&json!("pending")));
        Ok(())
    }

    #[test]
    fn invalid_custom_feed_files_fail_startup() -> Result<()> {
        let entry = |id: &str, url: &str| json!({"id": id, "name": "Feed", "url": url});
        let many: Vec<_> = (0..17)
            .map(|n| {
                entry(
                    &format!("custom-{n}"),
                    &format!("https://f{n}.example.com/rss"),
                )
            })
            .collect();
        for contents in [
            "not json".to_owned(),
            json!({"sources": [], "extra": true}).to_string(),
            json!({"sources": [{"id": "custom-a", "name": "A", "url": "https://a.example.com/rss", "x": 1}]}).to_string(),
            json!({"sources": many}).to_string(),
            json!({"sources": [entry("custom-a", "http://a.example.com/rss")]}).to_string(),
            json!({"sources": [entry("plain-id", "https://a.example.com/rss")]}).to_string(),
            json!({"sources": [entry("custom-a", "https://configured.example.com/feed.xml")]}).to_string(),
            json!({"sources": [entry("custom-a", "https://a.example.com/rss"), entry("custom-a", "https://b.example.com/rss")]}).to_string(),
            format!("{{\"sources\": []}}{}", " ".repeat(64 * 1024)),
            json!({"sources": [], "removed": ["configured", "configured"]}).to_string(),
        ] {
            let root = tempfile::tempdir()?;
            fs::write(root.path().join("news-custom.json"), &contents)?;
            assert!(new_api(root.path(), false).is_err(), "accepted {}", &contents[..contents.len().min(80)]);
        }
        let root = tempfile::tempdir()?;
        fs::write(
            root.path().join("news-custom.json"),
            json!({"sources": [entry("custom-a", "https://a.example.com/rss")]}).to_string(),
        )?;
        assert_eq!(count(&sources(&new_api(root.path(), false)?)), Some(2));
        // A removed ID that is not a configured source is named in the error.
        fs::write(
            root.path().join("news-custom.json"),
            json!({"sources": [entry("custom-a", "https://a.example.com/rss")], "removed": ["custom-a"]})
                .to_string(),
        )?;
        let failure = new_api(root.path(), false)
            .err()
            .ok_or("accepted unknown removed ID")?;
        assert!(failure.to_string().contains("\"custom-a\""));
        Ok(())
    }
}
