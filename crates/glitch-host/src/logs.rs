use std::collections::BTreeMap;
use std::io::{self, Read};
use std::time::{Duration, Instant};

pub const FOLLOW_SECONDS: u64 = 10;
const MAX_RANGE: u64 = 7 * 86_400;
const MAX_LINES: usize = 500;
const MAX_LINE_BYTES: usize = 8_192;
const MAX_BYTES: usize = 256 * 1024;

pub struct Query {
    pub name: String,
    pub since: u64,
    pub until: Option<u64>,
    pub limit: usize,
    pub follow: bool,
    search: Option<String>,
}

impl Query {
    pub fn parse(raw: &str, now: u64) -> Option<Self> {
        let url = reqwest::Url::parse(&format!("http://localhost/?{raw}")).ok()?;
        let mut fields = BTreeMap::new();
        for (key, value) in url.query_pairs() {
            if fields.insert(key, value).is_some() {
                return None;
            }
        }
        let name = fields.remove("source")?;
        let name = name
            .strip_prefix("container:")
            .filter(|name| crate::docker::valid_name(name))?;
        let start = match fields.remove("since").as_deref() {
            Some("15m") => now.saturating_sub(900),
            Some("1h") | None => now.saturating_sub(3600),
            Some("24h") => now.saturating_sub(86_400),
            Some("7d") => now.saturating_sub(MAX_RANGE),
            Some(value) => value.parse::<u64>().ok()?,
        };
        let since = match fields.remove("cursor") {
            Some(value) => value.parse::<u64>().ok()?,
            None => start,
        };
        let until = match fields.remove("until") {
            Some(value) => Some(value.parse::<u64>().ok()?),
            None => None,
        };
        let limit = match fields.remove("limit") {
            Some(value) => value.parse::<usize>().ok()?,
            None => 100,
        };
        let follow = match fields.remove("follow").as_deref() {
            Some("1" | "true") => true,
            Some("0" | "false") | None => false,
            _ => return None,
        };
        let search = fields.remove("q").map(|value| value.to_lowercase());
        if !fields.is_empty()
            || !(now.saturating_sub(MAX_RANGE)..=now).contains(&start)
            || !(start..=now).contains(&since)
            || until.is_some_and(|until| follow || !(since..=now).contains(&until))
            || !(1..=MAX_LINES).contains(&limit)
            || search
                .as_ref()
                .is_some_and(|value| value.len() > 128 || value.chars().any(char::is_control))
        {
            return None;
        }
        Some(Self {
            name: name.to_owned(),
            since,
            until,
            limit,
            follow,
            search,
        })
    }
}

// Drop the whole message when it resembles credentials. Partial masking can
// preserve a value if separators, JSON formatting or escaping vary.
fn redact(message: &str, private_key: &mut bool) -> String {
    let lowercase = message.to_ascii_lowercase();
    let mut compact = lowercase.clone();
    compact.retain(|character| character.is_ascii_alphanumeric());
    let sensitive = [
        "authorization",
        "password",
        "passwd",
        "accesstoken",
        "token",
        "bearer",
        "apikey",
        "privatekey",
        "secret",
        "credential",
        "signature",
        "cookie",
        "xamz",
        "xgoog",
        "clientkey",
        "signingkey",
        "sshkey",
        "passphrase",
    ];
    let opaque = message
        .split(|character: char| {
            !character.is_ascii_alphanumeric()
                && !matches!(character, '+' | '/' | '-' | '_' | '=' | '.')
        })
        .any(|word| word.len() >= 24);
    let redact = *private_key
        || sensitive.iter().any(|needle| compact.contains(needle))
        || lowercase.contains("://")
        || lowercase.contains("?") && lowercase.contains("=")
        || lowercase.contains("-----")
        || lowercase
            .split(|character: char| !character.is_ascii_alphanumeric())
            .any(|word| matches!(word, "key" | "pwd" | "auth"))
        || opaque
        || message
            .chars()
            .any(|character| character.is_control() && character != '\t');
    if compact.contains("begin") && compact.contains("privatekey") {
        *private_key = true;
    }
    if compact.contains("end") && compact.contains("privatekey") {
        *private_key = false;
    }
    if redact {
        "[redacted]".to_owned()
    } else {
        message.to_owned()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum End {
    Complete,
    Limit,
}

// Docker multiplexes stdout and stderr into length-prefixed frames. Consume
// complete frames only and reject raw tty logs or incomplete data.
pub fn read(
    input: impl Read,
    query: &Query,
    mut emit: impl FnMut(String) -> io::Result<()>,
) -> io::Result<End> {
    let deadline = Instant::now() + Duration::from_secs(if query.follow { 13 } else { 4 });
    let mut input = io::BufReader::new(input);
    let mut count = 0;
    let mut remaining = MAX_BYTES;
    let mut private_key = false;
    while count < query.limit && remaining >= 8 && Instant::now() < deadline {
        let mut header = [0; 8];
        if input.read(&mut header[..1])? == 0 {
            return Ok(End::Complete);
        }
        input.read_exact(&mut header[1..])?;
        let [stream @ (1 | 2), 0, 0, 0, a, b, c, d] = header else {
            return Err(io::Error::other("invalid Docker log frame"));
        };
        let length = u32::from_be_bytes([a, b, c, d]) as usize;
        if length > remaining - 8 || length > MAX_LINE_BYTES {
            return Ok(End::Limit);
        }
        remaining -= length + 8;
        let mut frame = vec![0; length];
        input.read_exact(&mut frame)?;
        let frame =
            std::str::from_utf8(&frame).map_err(|_| io::Error::other("invalid Docker log text"))?;
        // A Docker record has one timestamp and one newline-terminated line.
        // Suppress fragments instead of exposing credentials split over records.
        let (timestamp, message) = frame
            .strip_suffix('\n')
            .and_then(|line| line.split_once(' '))
            .filter(|(timestamp, message)| valid_timestamp(timestamp) && !message.contains('\n'))
            .ok_or_else(|| io::Error::other("invalid Docker log record"))?;
        count += 1;
        let text = redact(message, &mut private_key);
        if query
            .search
            .as_ref()
            .is_none_or(|search| text.to_lowercase().contains(search))
        {
            let stream = if stream == 1 { "stdout" } else { "stderr" };
            emit(format!("{timestamp} [{stream}] {text}"))?;
        }
    }
    Ok(End::Limit)
}

fn valid_timestamp(value: &str) -> bool {
    (20..=30).contains(&value.len())
        && value.ends_with('Z')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'-' | b':' | b'.' | b'T' | b'Z'))
        && value.as_bytes().get(10) == Some(&b'T')
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 100_000;

    fn frame(message: &str) -> Vec<u8> {
        let text = format!("2026-12-08T12:00:00.123456789Z {message}\n");
        let length = u32::try_from(text.len()).unwrap_or_default();
        [
            vec![1, 0, 0, 0],
            length.to_be_bytes().to_vec(),
            text.into_bytes(),
        ]
        .concat()
    }

    #[test]
    fn rejects_source_and_query_injection() {
        for source in [
            "unit:x",
            "container:../logs",
            "container:a%2fb",
            "container:a%3Ffollow%3D1",
            "container:a%0a",
            "container:--help",
        ] {
            assert!(Query::parse(&format!("source={source}"), NOW).is_none());
        }
        for suffix in [
            "limit=501",
            "limit=0",
            "since=100001",
            "until=100001",
            "follow=1&until=99999",
            "cursor=99998&since=99999",
            "source=container:b",
            "details=true",
        ] {
            assert!(Query::parse(&format!("source=container:a&{suffix}"), NOW).is_none());
        }
        assert!(Query::parse("source=container%3Abridge_1&since=99800&until=99900", NOW).is_some());
    }

    #[test]
    fn accepts_dashboard_time_ranges_and_follow_cursor() {
        for since in ["15m", "1h", "24h", "7d"] {
            let history = Query::parse(
                &format!("source=container:bridge&q=&since={since}&limit=500"),
                NOW,
            );
            assert!(history.is_some_and(|history| history.limit == 500 && !history.follow));
            let follow = Query::parse(
                &format!(
                    "source=container:bridge&q=&since={since}&limit=500&cursor=99999&follow=1"
                ),
                NOW,
            );
            assert!(follow.is_some_and(|follow| follow.since == 99_999 && follow.follow));
        }
    }

    #[test]
    fn redacts_credential_lines_and_searches_after_redaction() -> io::Result<()> {
        let lines = [
            "ready for connections",
            "Authorization: Basic aGVsbG8=",
            "password: quiet",
            r#"{"api_key":"short"}"#,
            "refresh-token=short",
            "GET https://example.test/a?sig=foo",
            "-----BEGIN PRIVATE KEY-----",
            "payload",
            "-----END PRIVATE KEY-----",
        ];
        let bytes = lines.into_iter().flat_map(frame).collect::<Vec<_>>();
        let query = Query::parse("source=container:bridge", NOW)
            .ok_or_else(|| io::Error::other("query"))?;
        let mut view = Vec::new();
        assert_eq!(
            read(bytes.as_slice(), &query, |record| {
                view.push(record);
                Ok(())
            })?,
            End::Complete
        );
        assert!(
            view.first()
                .is_some_and(|line| line.ends_with(" [stdout] ready for connections"))
        );
        assert!(
            view.iter()
                .skip(1)
                .all(|line| line.ends_with(" [stdout] [redacted]"))
        );
        let query = Query::parse("source=container:bridge&q=quiet", NOW)
            .ok_or_else(|| io::Error::other("query"))?;
        assert_eq!(
            read(bytes.as_slice(), &query, |_| Err(io::Error::other(
                "matched a secret"
            )))?,
            End::Complete
        );
        Ok(())
    }

    #[test]
    fn caps_bytes_and_lines_and_rejects_truncated_frames() -> io::Result<()> {
        let query = Query::parse("source=container:bridge&limit=1", NOW)
            .ok_or_else(|| io::Error::other("query"))?;
        let first = frame("fine");
        let mut count = 0;
        assert_eq!(
            read(
                [first.clone(), first.clone()].concat().as_slice(),
                &query,
                |_| {
                    count += 1;
                    Ok(())
                }
            )?,
            End::Limit
        );
        assert_eq!(count, 1);
        assert!(read(first.get(..12).unwrap_or_default(), &query, |_| Ok(())).is_err());
        assert_eq!(
            read(
                frame(&"x".repeat(MAX_LINE_BYTES)).as_slice(),
                &query,
                |_| Err(io::Error::other("oversized line"))
            )?,
            End::Limit
        );
        let query = Query::parse("source=container:bridge", NOW)
            .ok_or_else(|| io::Error::other("query"))?;
        let bytes = frame(&"x".repeat(4_000)).repeat(100);
        let mut count = 0;
        assert_eq!(
            read(bytes.as_slice(), &query, |_| {
                count += 1;
                Ok(())
            })?,
            End::Limit
        );
        assert!((1..100).contains(&count));
        Ok(())
    }
}
