use super::*;

const URL: &str =
    "https://provider.example.net/candles/ETH%2FUSD?i=60&s=1735689600000&e=1735693200000";
const TOKEN: &str = "mock-placeholder-token";
const REFERENCE: &str = "GLITCH_FEED_AUTH";

fn definition(reference: Option<&str>) -> Result<Create> {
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
    assert_eq!(output["rows"][0]["close"], "2");
    assert_eq!(output["mock"], false);
    assert!(!output.to_string().contains(TOKEN));
    Ok(())
}

#[test]
fn rejects_auth_without_exact_request_approval_before_transport() -> Result<()> {
    let mode = Mode::Authorized("auth.env".into());
    let fetch = |_: &Url, _| panic!("unapproved transport call");
    let input = definition(Some(REFERENCE))?;
    for file in [
        binding(&URL.replace("provider", "other"), TOKEN),
        binding(&URL.replace("/candles/", "/other/"), TOKEN),
        binding(&URL.replace("i=60", "i=15"), TOKEN),
        binding(URL, "synthetic-token\rinjected"),
        binding(URL, TOKEN).repeat(2),
        binding(URL, TOKEN).replace(REFERENCE, "GLITCH_OTHER"),
    ] {
        let error = sample(&input, &mode, |_| Ok(file), fetch).unwrap_err();
        assert!(!error.to_string().contains(TOKEN));
    }
    assert!(sample(&input, &Mode::Public, |_| panic!("unexpected read"), fetch).is_err());
    assert!(
        sample(
            &definition(None)?,
            &mode,
            |_| panic!("unexpected read"),
            fetch
        )
        .is_err()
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
            r#"[[1735689600000,"1","2","1","2","3","mock-placeholder-token"]]"#,
        ),
        (
            "1234567890123456",
            r#"[[1735689600000,"1","2","1","2","\u0031234567890123456"]]"#,
        ),
    ] {
        let error = sample(
            &input,
            &mode,
            |_| Ok(binding(URL, token)),
            |_, _| Ok(body.as_bytes().to_vec()),
        )
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            if token == TOKEN {
                "REST response contains the auth token"
            } else {
                "REST sample contains the auth token"
            }
        );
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
