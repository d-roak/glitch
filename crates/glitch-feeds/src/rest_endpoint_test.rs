use super::*;
#[cfg(unix)]
use std::fs;

const URL: &str =
    "https://provider.example.net/candles/ETH%2FUSD?i=60&s=1735689600000&e=1735693200000";
const TOKEN: &str = "placeholder-token";
const REFERENCE: &str = "GLITCH_FEED_AUTH";

fn definition(reference: Option<&str>) -> Result<RestDefinition> {
    Ok(serde_json::from_value(json!({
        "id": "user-eth-hourly",
        "connector": "rest_candles",
        "instrument": "ETH/USD",
        "interval_minutes": 60,
        "start": "2025-01-01",
        "endpoint": "https://provider.example.net",
        "auth_ref": reference,
        "rest_settings": {
            "path_template": "/candles/{symbol}?i={interval}&s={start_ms}&e={end_ms}",
            "rows": "", "time": "/0", "open": "/1", "high": "/2", "low": "/3",
            "close": "/4", "volume": "/5", "pagination": "none"
        }
    }))?)
}

fn binding(url: &str, token: &str) -> String {
    format!("{REFERENCE}_URL={url}\n{REFERENCE}={token}\n")
}

#[test]
fn authorized_sample_passes_sensitive_header_and_returns_only_normalized_rows() -> Result<()> {
    let output = sample(
        &definition(Some(REFERENCE))?,
        &Mode::Authorized("auth.env".into()),
        |_| Ok(binding(URL, TOKEN)),
        |url, header| {
            assert_eq!(url.as_str(), URL);
            let header = header.ok_or("missing Authorization header")?;
            assert!(header.is_sensitive());
            assert_eq!(header.to_str()?, format!("Bearer {TOKEN}"));
            Ok(br#"[[1735689600000,"1","2","1","2","3"]]"#.to_vec())
        },
    )?;
    assert_eq!(
        output.pointer("/rows/0/close").and_then(Value::as_str),
        Some("2")
    );
    assert!(!output.to_string().contains(TOKEN));
    Ok(())
}

#[test]
fn rejects_auth_without_exact_request_approval_before_transport() -> Result<()> {
    let mode = Mode::Authorized("auth.env".into());
    let fetch = |_: &Url, _| Err("unexpected transport call".into());
    let read = |_: &Path| Err("unexpected file read".into());
    let input = definition(Some(REFERENCE))?;
    let unapproved = "REST request URL is not approved by the auth file";
    for (file, expected) in [
        (
            binding(&URL.replace("provider", "other"), TOKEN),
            unapproved,
        ),
        (
            binding(&URL.replace("/candles/", "/other/"), TOKEN),
            unapproved,
        ),
        (binding(&URL.replace("i=60", "i=15"), TOKEN), unapproved),
        (
            binding(URL, "synthetic-token\rinjected"),
            "invalid REST auth token",
        ),
        (binding(URL, TOKEN).repeat(2), "invalid REST auth file"),
        (
            binding(URL, TOKEN).replace(REFERENCE, "GLITCH_OTHER"),
            "invalid REST auth file",
        ),
    ] {
        let result = sample(&input, &mode, |_| Ok(file), fetch);
        assert!(matches!(result, Err(error) if error.to_string() == expected));
    }
    let public = sample(&input, &Mode::Public, read, fetch);
    assert!(
        matches!(public, Err(error) if error.to_string() == "public mode refuses auth references")
    );
    let missing = sample(&definition(None)?, &mode, read, fetch);
    assert!(
        matches!(missing, Err(error) if error.to_string() == "auth mode requires an auth reference")
    );
    Ok(())
}

#[test]
fn rejects_reflected_credentials_in_wire_and_decoded_samples() -> Result<()> {
    let input = definition(Some(REFERENCE))?;
    let mode = Mode::Authorized("auth.env".into());
    for (token, body) in [
        (
            TOKEN,
            r#"[[1735689600000,"1","2","1","2","3","placeholder-token"]]"#,
        ),
        (
            "1234567890123456",
            r#"[[1735689600000,"1","2","1","2","12345678\u00390123456"]]"#,
        ),
    ] {
        let result = sample(
            &input,
            &mode,
            |_| Ok(binding(URL, token)),
            |_, _| Ok(body.as_bytes().to_vec()),
        );
        let expected = if token == TOKEN {
            "REST response contains the auth token"
        } else {
            "REST sample contains the auth token"
        };
        assert!(matches!(result, Err(error) if error.to_string() == expected));
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn auth_file_requires_regular_private_bounded_file() -> Result<()> {
    use std::{io::Write, os::unix::fs::PermissionsExt};

    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(binding(URL, TOKEN).as_bytes())?;
    fs::set_permissions(file.path(), fs::Permissions::from_mode(0o600))?;
    assert_eq!(read_binding(file.path())?, binding(URL, TOKEN));
    file.write_all(&vec![b'x'; 8192])?;
    assert!(read_binding(file.path()).is_err());
    fs::set_permissions(file.path(), fs::Permissions::from_mode(0o644))?;
    assert!(read_binding(file.path()).is_err());
    assert!(read_binding(tempfile::tempdir()?.path()).is_err());
    Ok(())
}

#[cfg(unix)]
#[test]
fn auth_file_rejects_symlink() -> Result<()> {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let directory = tempfile::tempdir()?;
    let file = directory.path().join("auth.env");
    let link = directory.path().join("link.env");
    fs::write(&file, binding(URL, TOKEN))?;
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600))?;
    symlink(&file, &link)?;
    assert!(read_binding(&link).is_err());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn auth_file_rejects_fifo_without_writer() -> Result<()> {
    use rustix::fs::{CWD, Mode, mkfifoat};

    let directory = tempfile::tempdir()?;
    let fifo = directory.path().join("pipe.env");
    mkfifoat(CWD, &fifo, Mode::RUSR | Mode::WUSR)?;
    assert!(read_binding(&fifo).is_err());
    Ok(())
}

fn paginated_definition() -> Result<RestDefinition> {
    Ok(serde_json::from_value(json!({
        "id": "user-eth-hourly", "connector": "rest_candles",
        "instrument": "ETH/USD", "interval_minutes": 60, "start": "2025-01-01",
        "endpoint": "https://provider.example.net",
        "rest_settings": {
            "path_template": "/candles/{symbol}?i={interval}&s={start_ms}&e={end_ms}&offset={offset}&limit={limit}",
            "rows": "", "time": "/0", "open": "/1", "high": "/2", "low": "/3",
            "close": "/4", "volume": "/5", "pagination": "offset",
        },
    }))?)
}

fn page(range: std::ops::Range<i64>) -> Result<Vec<u8>> {
    let rows: Vec<_> = range
        .map(|index| {
            json!([
                1735689600000_i64 + index * 3_600_000,
                "1",
                "2",
                "1",
                "2",
                "3"
            ])
        })
        .collect();
    Ok(serde_json::to_vec(&rows)?)
}

#[test]
fn collects_complete_window_across_offset_pages() -> Result<()> {
    let mut offsets = Vec::new();
    let output = collect(&paginated_definition()?, 51, |url| {
        let query = url.query().ok_or("missing query")?;
        assert!(query.contains("e=1735873200000"));
        let offset = url
            .query_pairs()
            .find(|(key, _)| key == "offset")
            .ok_or("missing offset")?
            .1
            .parse::<i64>()?;
        offsets.push(offset);
        page(offset..(offset + 50).min(51))
    })?;
    assert_eq!(offsets, [0, 50]);
    assert_eq!(
        output.get("rows").and_then(Value::as_array).map(Vec::len),
        Some(51)
    );
    assert_eq!(
        output.pointer("/rows/50/start_ms").and_then(Value::as_i64),
        Some(1735869600000)
    );
    Ok(())
}

#[test]
fn collection_stops_on_first_transport_error() -> Result<()> {
    let mut attempts = 0;
    let result = collect(&paginated_definition()?, 100, |_| {
        attempts += 1;
        if attempts == 1 {
            page(0..50)
        } else {
            Err(CollectError::RateLimited.into())
        }
    });
    assert!(
        matches!(result, Err(error) if matches!(error.downcast_ref(), Some(CollectError::RateLimited)))
    );
    assert_eq!(attempts, 2);
    Ok(())
}

#[test]
fn collection_rejects_bad_counts_and_auth_before_fetch() -> Result<()> {
    let fetch = |_: &Url| Err("unexpected fetch".into());
    for count in [0, 751, usize::MAX] {
        let result = collect(&definition(None)?, count, fetch);
        assert!(
            matches!(result, Err(error) if error.to_string() == "REST collection requires 1 to 750 candles")
        );
    }
    let result = collect(&definition(Some(REFERENCE))?, 1, fetch);
    assert!(
        matches!(result, Err(error) if error.to_string() == "public mode refuses auth references")
    );
    for range in [0..1, 0..3, 1..3] {
        assert!(collect(&definition(None)?, 2, |_| page(range.clone())).is_err());
    }
    Ok(())
}

#[test]
fn fixture_dry_run_uses_the_candle_mapping_without_resolving_auth() -> Result<()> {
    let output = fixture(&definition(Some(REFERENCE))?, || {
        Ok(&br#"[[1735689600000,"1","2","1","2","3"]]"#[..])
    })?;
    assert_eq!(
        output,
        json!({"mock": true, "rows": [{
            "start_ms": 1735689600000_i64, "end_ms": 1735693200000_i64,
            "open": "1", "high": "2", "low": "1", "close": "2", "volume": "3"
        }]})
    );
    Ok(())
}

#[test]
fn fixture_dry_run_rejects_oversized_wire_data() -> Result<()> {
    let body = br#"[[1735689600000,"1","2","1","2","3"]]"#;
    let oversized = body
        .as_slice()
        .chain(std::io::repeat(b' ').take(512 * 1024));
    assert!(fixture(&definition(None)?, || Ok(oversized)).is_err());
    Ok(())
}
