use std::collections::BTreeMap;
use std::io::{self, Read};
use std::time::{Duration, Instant};

use crate::log_clock::{Cursor, Stamp};
use crate::redact::{MASK, Redactor};

const MAX_RANGE: u64 = 7 * 86_400;
const MAX_LINES: usize = 500;
const MAX_LINE_BYTES: usize = 8_192;
const MAX_BYTES: usize = 256 * 1024;

pub struct Query {
    pub name: String,
    pub cursor: Cursor,
    pub until: Stamp,
    pub limit: usize,
    pub follow: bool,
    pub has_cursor: bool,
    pub expired_cursor: bool,
    search: Option<String>,
}

impl Query {
    pub fn parse(raw: &str, now: Stamp) -> Option<Self> {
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
            Some("15m") => Stamp::seconds(now.as_seconds().saturating_sub(900)),
            Some("1h") | None => Stamp::seconds(now.as_seconds().saturating_sub(3600)),
            Some("24h") => Stamp::seconds(now.as_seconds().saturating_sub(86_400)),
            Some("7d") => Stamp::seconds(now.as_seconds().saturating_sub(MAX_RANGE)),
            Some(value) => Stamp::parse(value)?,
        };
        let requested = match fields.remove("cursor") {
            Some(value) => Some(Cursor::parse(&value)?),
            None => None,
        };
        let expired_cursor = requested.is_some_and(|cursor| cursor.stamp < start);
        let cursor = requested
            .filter(|cursor| cursor.stamp >= start)
            .unwrap_or(Cursor::at(start));
        let end = fields.remove("until");
        let until = match end.as_deref() {
            Some(value) => Stamp::parse(value)?,
            None => now,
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
        let search = fields.remove("q");
        if !fields.is_empty()
            || !(Stamp::seconds(now.as_seconds().saturating_sub(MAX_RANGE))..=now).contains(&start)
            || !(cursor.stamp..=now).contains(&until)
            || (follow && end.is_some())
            || !(1..=MAX_LINES).contains(&limit)
            || search.as_ref().is_some_and(|value| {
                value.chars().count() > 256 || value.chars().any(char::is_control)
            })
        {
            return None;
        }
        Some(Self {
            name: name.to_owned(),
            cursor,
            until,
            limit,
            follow,
            has_cursor: requested.is_some(),
            expired_cursor,
            search: search.map(|value| value.to_lowercase()),
        })
    }

    pub fn tail(&self) -> String {
        if self.has_cursor {
            "all".to_owned()
        } else {
            (self.limit + 1).to_string()
        }
    }
}

#[derive(Debug)]
pub struct Page {
    pub lines: Vec<String>,
    pub cursor: Cursor,
    pub truncated: bool,
    pub more: bool,
}

// Count bytes before reading frame bodies. Retain the consumed checkpoint on
// every cap so a later page can recover the unread part of the window.
pub fn read(input: impl Read, query: &Query) -> io::Result<Page> {
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut input = input;
    let mut count = 0;
    let mut remaining = MAX_BYTES;
    let mut redactors = [Redactor::default(), Redactor::default()];
    let mut fragment = [false; 2];
    let mut page = Page {
        lines: Vec::new(),
        cursor: query.cursor,
        truncated: query.expired_cursor,
        more: false,
    };
    let mut skip = query.cursor.consumed;
    // The extra tail record signals omitted history and supplies redaction
    // context at the visible boundary.
    let mut history_context = None;
    while remaining >= 8 && Instant::now() < deadline {
        let mut header = [0; 8];
        if input.read(&mut header[..1])? == 0 {
            if let Some(line) = history_context {
                page.lines.insert(0, line);
            }
            if query.until > page.cursor.stamp
                && !fragment.contains(&true)
                && !redactors.iter().any(Redactor::awaits_continuation)
            {
                page.cursor = Cursor::at(query.until);
            }
            return Ok(page);
        }
        input.read_exact(&mut header[1..])?;
        let [stream @ (1 | 2), 0, 0, 0, a, b, c, d] = header else {
            return Err(io::Error::other("invalid Docker log frame"));
        };
        let length = u32::from_be_bytes([a, b, c, d]) as usize;
        if length > remaining - 8 || count == query.limit + usize::from(!query.has_cursor) {
            break;
        }
        remaining -= length + 8;
        let mut frame = vec![0; length];
        input.read_exact(&mut frame)?;
        let frame =
            std::str::from_utf8(&frame).map_err(|_| io::Error::other("invalid Docker log text"))?;
        let (fragment_slot, redactor) = match stream {
            1 => (&mut fragment[0], &mut redactors[0]),
            _ => (&mut fragment[1], &mut redactors[1]),
        };
        let continued = std::mem::replace(
            fragment_slot,
            !frame.ends_with('\n') || frame.matches('\n').count() != 1,
        );
        let (timestamp, message) = frame
            .split_once(' ')
            .ok_or_else(|| io::Error::other("invalid Docker log record"))?;
        let stamp = Stamp::docker(timestamp)
            .ok_or_else(|| io::Error::other("invalid Docker log timestamp"))?;
        if stamp > query.until || stamp < page.cursor.stamp {
            return Err(io::Error::other(
                "Docker log timestamp outside ordered window",
            ));
        }
        let classified = redactor.line(message.trim_end_matches('\n'));
        if stamp == query.cursor.stamp && skip > 0 {
            skip -= 1;
            continue;
        }
        page.cursor.advance(stamp);
        count += 1;
        let text = if continued || *fragment_slot || length > MAX_LINE_BYTES {
            MASK
        } else {
            &classified
        };
        let matched = query
            .search
            .as_ref()
            .is_none_or(|search| text.to_lowercase().contains(search));
        let stream = if stream == 1 { "stdout" } else { "stderr" };
        let line = matched.then(|| format!("{timestamp} [{stream}] {text}"));
        if !query.has_cursor && count == 1 {
            history_context = line;
        } else if let Some(line) = line {
            page.lines.push(line);
        }
        if !query.has_cursor && count > query.limit {
            history_context = None;
            page.truncated = true;
        }
    }
    if let Some(line) = history_context {
        page.lines.insert(0, line);
    }
    page.truncated = true;
    page.more = true;
    Ok(page)
}
#[cfg(test)]
mod tests {
    use super::*;

    const SECONDS: u64 = 1_796_740_000;
    const TIMESTAMP: &str = "2026-12-08T12:00:00.123456789Z";

    fn record(text: &str) -> Vec<u8> {
        let length = u32::try_from(text.len()).unwrap_or_default();
        [
            vec![1, 0, 0, 0],
            length.to_be_bytes().to_vec(),
            text.as_bytes().to_vec(),
        ]
        .concat()
    }

    fn frame(message: &str) -> Vec<u8> {
        record(&format!("{TIMESTAMP} {message}\n"))
    }

    fn parse(suffix: &str) -> Option<Query> {
        Query::parse(
            &format!("source=container:bridge&{suffix}"),
            Stamp::seconds(SECONDS),
        )
    }

    fn window(suffix: &str) -> io::Result<Query> {
        parse(suffix).ok_or_else(|| io::Error::other("invalid test query"))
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
            assert!(Query::parse(&format!("source={source}"), Stamp::seconds(SECONDS)).is_none());
        }
        for suffix in [
            "limit=501",
            "limit=0",
            "since=1796740001",
            "until=1796740001",
            "follow=1&until=1796739999",
            "source=container:b",
            "details=true",
            "cursor=bad",
        ] {
            assert!(parse(suffix).is_none());
        }
        assert!(parse(&format!("q={}", "é".repeat(256))).is_some());
        assert!(parse(&format!("q={}", "é".repeat(257))).is_none());
    }

    #[test]
    fn accepts_dashboard_time_ranges_and_clamps_expired_cursors() -> io::Result<()> {
        for since in ["15m", "1h", "24h", "7d"] {
            let history = window(&format!("q=&since={since}&limit=500"))?;
            assert_eq!(history.tail(), "501");
            let follow = window(&format!(
                "q=&since={since}&limit=500&cursor=1796739999.000000001~2&follow=1"
            ))?;
            assert_eq!(follow.tail(), "all");
            assert_eq!(follow.cursor.to_string(), "1796739999.000000001~2");
        }
        let expired = window("since=15m&cursor=1796730000&follow=1")?;
        assert!(expired.expired_cursor);
        assert_eq!(expired.cursor.stamp, Stamp::seconds(SECONDS - 900));
        Ok(())
    }

    #[test]
    fn audit_credential_forms_and_continuations_are_never_searchable() -> io::Result<()> {
        let secrets = [
            "DB_PASS=hunter2",
            "SMTP_PASS=hunter2",
            "--pass hunter2",
            "pw=hunter2",
            "passcode: 481516",
            "mnemonic: abandon ability",
            "seed phrase: abandon ability",
            "AccessKey=abc123def",
            "encryptionKey: abc123def",
            "privkey 0xdeadbeef",
            "sessionid=9f8e7d6c5b4a",
            "Basic dXNlcjpodW50ZXIy",
            "eyJ4.e30.sig",
            "AKIAABCDEFGHIJKLMNOP",
            "curl -u admin:hunter2 host",
            "redis-cli -a hunter2",
            "admin:hunter2@db:5432/x",
            "password:",
            "  hunter2",
            r#"{"client_secret":"#,
            r#"  "hunter2"}"#,
            "authorization: Bearer abc123",
            "token=abc123",
            "https://example.test/x?sig=foo",
            "\x1b[31mDB_PA\x1b[0mSS=hunter2",
        ];
        let bytes = secrets.into_iter().flat_map(frame).collect::<Vec<_>>();
        let query = window("since=7d")?;
        let page = read(bytes.as_slice(), &query)?;
        assert_eq!(page.lines.len(), secrets.len());
        assert!(
            page.lines
                .iter()
                .all(|line| line.ends_with(" [stdout] [redacted]"))
        );
        let search = window("since=7d&q=hunter2")?;
        assert!(read(bytes.as_slice(), &search)?.lines.is_empty());
        Ok(())
    }

    #[test]
    fn peeking_tail_and_partial_frames_do_not_expose_secrets() -> io::Result<()> {
        let query = window("since=7d&limit=2")?;
        let bytes = [
            frame("QUJDRA=="),
            frame("YWJj"),
            frame("-----END PRIVATE KEY-----"),
        ]
        .concat();
        let page = read(bytes.as_slice(), &query)?;
        assert!(page.truncated);
        assert_eq!(page.lines.len(), 2);
        assert!(page.lines.iter().all(|line| line.ends_with(MASK)));
        let query = window("since=7d&q=ywjj")?;
        assert!(read(bytes.as_slice(), &query)?.lines.is_empty());

        let bytes = [
            record(&format!("{TIMESTAMP} DB_PASS=hun")),
            frame("ter2"),
            frame("\x1b[32mready for connections\x1b[0m"),
        ]
        .concat();
        let page = read(bytes.as_slice(), &window("since=7d")?)?;
        assert_eq!(
            page.lines
                .iter()
                .filter(|line| line.ends_with(MASK))
                .count(),
            2
        );
        assert!(
            page.lines
                .last()
                .is_some_and(|line| line.ends_with("ready for connections"))
        );
        let query = window("since=7d&q=ter2")?;
        assert!(read(bytes.as_slice(), &query)?.lines.is_empty());
        Ok(())
    }

    #[test]
    fn capped_pages_resume_same_timestamp_and_quiet_window_advances() -> io::Result<()> {
        let stamp = Stamp::docker(TIMESTAMP).ok_or_else(|| io::Error::other("timestamp"))?;
        assert_eq!(stamp.to_string(), "1796731200.123456789");
        let bytes = [frame("first visible line"), frame("second visible line")].concat();
        let query = window(&format!("since=7d&cursor={stamp}&limit=1&follow=1"))?;
        let first = read(bytes.as_slice(), &query)?;
        assert!(first.more);
        assert_eq!(first.cursor.consumed, 1);
        let query = window(&format!(
            "since=7d&cursor={}&limit=1&follow=1",
            first.cursor
        ))?;
        let second = read(bytes.as_slice(), &query)?;
        assert!(!second.more);
        assert_eq!(second.lines.len(), 1);
        assert!(
            second
                .lines
                .first()
                .is_some_and(|line| line.ends_with("second visible line"))
        );
        assert_eq!(second.cursor.stamp, Stamp::seconds(SECONDS));
        let quiet = read(&[][..], &query)?;
        assert!(!quiet.more);
        assert_eq!(quiet.cursor.stamp, Stamp::seconds(SECONDS));
        Ok(())
    }

    #[test]
    fn follow_replays_a_pending_label_for_redaction_without_reemitting_it() -> io::Result<()> {
        let label = frame("password:");
        let first = read(label.as_slice(), &window("since=7d")?)?;
        let bytes = [
            label,
            record("2026-12-08T12:00:00.223456789Z ordinary looking value\n"),
        ]
        .concat();
        let follow = window(&format!("since=7d&follow=1&cursor={}", first.cursor))?;
        let second = read(bytes.as_slice(), &follow)?;
        assert_eq!(second.lines.len(), 1);
        assert!(
            second
                .lines
                .first()
                .is_some_and(|line| line.ends_with(MASK))
        );
        Ok(())
    }

    #[test]
    fn byte_cap_checkpoints_consumed_frames_and_rejects_truncated_frames() -> io::Result<()> {
        let query = window("since=7d")?;
        let first = frame("fine message");
        assert!(read(first.get(..12).unwrap_or_default(), &query).is_err());
        let bytes = frame(&"x".repeat(4_000)).repeat(100);
        let page = read(bytes.as_slice(), &query)?;
        assert!(page.more && page.truncated);
        assert!((1..100).contains(&page.cursor.consumed));
        assert!(page.cursor.stamp < query.until);
        Ok(())
    }
}
