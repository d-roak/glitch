use std::collections::BTreeMap;
use std::io::{self, Read};
use std::time::{Duration, Instant};

use crate::log_clock::{Cursor, Stamp};
use crate::redact::{MASK, Redactor};

const MAX_RANGE: u64 = 7 * 86_400;
const MAX_LINES: usize = 500;
const MAX_LINE_BYTES: usize = 8_192;
const MAX_BYTES: usize = 256 * 1024;
const CONTEXT_SECONDS: u64 = 30;

pub struct Query {
    pub name: String,
    pub cursor: Cursor,
    pub until: Stamp,
    pub limit: usize,
    pub follow: bool,
    pub expired_cursor: bool,
    search: Option<String>,
    context_floor: Stamp,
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
        let since = fields.remove("since");
        let start = match since.as_deref() {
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
            expired_cursor,
            search: search.map(|value| value.to_lowercase()),
            context_floor: now.preceding(MAX_RANGE + CONTEXT_SECONDS),
        })
    }

    pub fn upstream_start(&self) -> Stamp {
        let overlap = self.cursor.stamp.preceding(CONTEXT_SECONDS);
        self.cursor
            .context
            .unwrap_or(overlap)
            .min(overlap)
            .max(self.context_floor)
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
    let mut seen = [false; 2];
    let mut anchors = [None; 2];
    let mut page = Page {
        lines: Vec::new(),
        cursor: query.cursor,
        truncated: query.expired_cursor,
        more: false,
    };
    let mut skip = query.cursor.consumed;
    // Replay both streams before the requested boundary in wire order.
    // These records consume the same byte/time budget and never reach search.
    while remaining >= 8 && Instant::now() < deadline {
        let mut header = [0; 8];
        if input.read(&mut header[..1])? == 0 {
            if query.until > page.cursor.stamp {
                page.cursor = Cursor::at(query.until);
            }
            page.cursor.context = anchors.into_iter().flatten().min();
            return Ok(page);
        }
        input.read_exact(&mut header[1..])?;
        let [stream @ (1 | 2), 0, 0, 0, a, b, c, d] = header else {
            return Err(io::Error::other("invalid Docker log frame"));
        };
        let length = u32::from_be_bytes([a, b, c, d]) as usize;
        if length > remaining - 8 || count == query.limit {
            break;
        }
        remaining -= length + 8;
        let mut frame = vec![0; length];
        input.read_exact(&mut frame)?;
        let (fragment_slot, redactor, seen, anchor) = match stream {
            1 => (
                &mut fragment[0],
                &mut redactors[0],
                &mut seen[0],
                &mut anchors[0],
            ),
            _ => (
                &mut fragment[1],
                &mut redactors[1],
                &mut seen[1],
                &mut anchors[1],
            ),
        };
        let continued = std::mem::replace(
            fragment_slot,
            !frame.ends_with(b"\n") || frame.iter().filter(|byte| **byte == b'\n').count() != 1,
        );
        let mut fields = frame.splitn(2, |byte| *byte == b' ');
        let (Some(timestamp), Some(message)) = (fields.next(), fields.next()) else {
            *fragment_slot = true;
            page.truncated = true;
            continue;
        };
        let timestamp = std::str::from_utf8(timestamp).ok();
        let Some((timestamp, stamp)) = timestamp.and_then(|ts| Some((ts, Stamp::docker(ts)?)))
        else {
            *fragment_slot = true;
            page.truncated = true;
            continue;
        };
        if stamp < query.upstream_start() || stamp > query.until {
            *fragment_slot = true;
            page.truncated = true;
            continue;
        }
        let classified = match std::str::from_utf8(message) {
            Ok(message) => redactor.line(message.trim_end_matches('\n')),
            Err(_) => {
                *fragment_slot = true;
                page.truncated = true;
                MASK.into()
            }
        };
        let boundary_unknown = !std::mem::replace(seen, true);
        if *fragment_slot || redactor.awaits_continuation() {
            anchor.get_or_insert(stamp);
        } else {
            *anchor = None;
        }
        if stamp < query.cursor.stamp {
            if count > 0 {
                page.truncated = true;
            }
            continue;
        }
        if stamp == query.cursor.stamp && skip > 0 {
            skip -= 1;
            continue;
        }
        if stamp < page.cursor.stamp {
            // The timestamp checkpoint cannot represent this record without
            // replaying other data. Keep the redaction state and show the gap.
            page.truncated = true;
            continue;
        }
        page.cursor.advance(stamp);
        count += 1;
        let text = if continued || *fragment_slot || boundary_unknown || length > MAX_LINE_BYTES {
            MASK
        } else {
            &classified
        };
        if query
            .search
            .as_ref()
            .is_none_or(|search| text.to_lowercase().contains(search))
        {
            let stream = if stream == 1 { "stdout" } else { "stderr" };
            page.lines.push(format!("{timestamp} [{stream}] {text}"));
        }
    }
    page.cursor.context = anchors.into_iter().flatten().min().or(if count == 0 {
        query.cursor.context
    } else {
        None
    });
    page.truncated = true;
    page.more = true;
    Ok(page)
}
#[cfg(test)]
mod tests {
    use super::*;

    const SECONDS: u64 = 1_796_740_000;
    const TIMESTAMP: &str = "2026-12-08T12:00:00.123456789Z";

    fn wire(stream: u8, text: &[u8]) -> Vec<u8> {
        let length = u32::try_from(text.len()).unwrap_or_default();
        [
            vec![stream, 0, 0, 0],
            length.to_be_bytes().to_vec(),
            text.to_vec(),
        ]
        .concat()
    }

    fn record(text: &str) -> Vec<u8> {
        wire(1, text.as_bytes())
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
            assert!(history.upstream_start() < history.cursor.stamp);
            let follow = window(&format!(
                "q=&since={since}&limit=500&cursor=1796739999.000000001~2&follow=1"
            ))?;
            assert!(follow.upstream_start() < follow.cursor.stamp);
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
        let follow = window("since=7d&follow=1&cursor=1796731200.223456789")?;
        assert_eq!(first.cursor.stamp, Stamp::seconds(SECONDS));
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
    fn second_audit_formats_are_masked_before_search() -> io::Result<()> {
        let forms = [
            "DB_PWD=hunter2",
            "MYSQL_PWD=hunter2",
            "dbPass=hunter2",
            "DBPASS=hunter2",
            "userPwd: hunter2",
            r#"{"dbPass":"hunter2"}"#,
            r#"{"rootPwd":"hunter2"}"#,
            "REDISCLI_AUTH=hunter2",
            "redis-server --requirepass hunter2",
            "requirepass hunter2",
            "masterauth hunter2",
            "OPENAI_KEY=hunter2",
            "MASTER_KEY=hunter2",
            "SESSION_KEY=hunter2",
            "HMAC_KEY=hunter2",
            "authKey=hunter2",
            "X-Auth: hunter2",
            "x-auth-key: hunter2",
            "session=hunter2",
            "sid=hunter2",
            "psk=hunter2",
            "recovery phrase: hunter2",
            "wallet seed: hunter2",
            "SEED=hunter2",
            "recovery_words=hunter2",
            "IDENTIFIED BY 'hunter2'",
            "mysql -phunter2",
            "sshpass -p hunter2",
            "docker login -p hunter2",
            "curl -su bob:hunter2",
            "curl -sSu bob:hunter2",
            "curl --proxy-user bob:hunter2",
            "otp=hunter2",
            "pin: hunter2",
            "verification code: hunter2",
            "refresh=hunter2",
            "salt=hunter2",
            "smbclient -U bob%hunter2",
            "example.test/#access=hunter2",
            "INFO Rg==",
        ];
        for line in forms {
            let bytes = frame(line);
            let page = read(bytes.as_slice(), &window("since=7d")?)?;
            assert!(
                page.lines.first().is_some_and(|line| line.ends_with(MASK)),
                "{line}"
            );
            assert!(
                read(bytes.as_slice(), &window("since=7d&q=hunter2")?)?
                    .lines
                    .is_empty()
            );
        }
        let bytes = [
            frame("Write down your recovery phrase:"),
            frame("1. fictional 2. example"),
            frame("purple chimera march"),
            frame("INFO green castle brass"),
        ]
        .concat();
        assert_eq!(
            read(bytes.as_slice(), &window("since=7d")?)?
                .lines
                .iter()
                .filter(|line| line.ends_with(MASK))
                .count(),
            4
        );
        assert!(
            read(bytes.as_slice(), &window("since=7d&q=chimera")?)?
                .lines
                .is_empty()
        );
        Ok(())
    }

    #[test]
    fn boundaries_replay_blank_interleaved_and_split_records_without_emitting_prefix()
    -> io::Result<()> {
        let label = record("2026-12-08T12:00:00.100000000Z password:\n");
        let blank = record("2026-12-08T12:00:00.200000000Z \n");
        let stderr = wire(
            2,
            b"2026-12-08T12:00:00.300000000Z unrelated event on stderr\n",
        );
        let value = record("2026-12-08T12:00:00.400000000Z private synthetic value\n");
        let first = read(
            [label.clone(), blank.clone(), stderr.clone()]
                .concat()
                .as_slice(),
            &window("since=7d&limit=1")?,
        )?;
        assert!(first.more && first.cursor.context.is_some());
        let next = window(&format!("since=7d&cursor={}&follow=1", first.cursor))?;
        let bytes = [label, blank, stderr.clone(), value.clone()].concat();
        let follow = read(bytes.as_slice(), &next)?;
        assert!(follow.lines.last().is_some_and(|line| line.ends_with(MASK)));
        for boundary in [
            "since=1796731200.400000000",
            "since=7d&cursor=1796731200.400000000",
        ] {
            let query = window(boundary)?;
            assert!(
                query.upstream_start()
                    < Stamp::parse("1796731200.100000000")
                        .ok_or_else(|| io::Error::other("stamp"))?
            );
            let page = read(bytes.as_slice(), &query)?;
            assert_eq!(page.lines.len(), 1);
            assert!(page.lines.first().is_some_and(|line| line.ends_with(MASK)));
            assert!(
                read(
                    bytes.as_slice(),
                    &window(&format!("{boundary}&q=synthetic"))?
                )?
                .lines
                .is_empty()
            );
        }
        let split = record("2026-12-08T12:00:00.100000000Z password=synthetic ");
        let fragment = [split, stderr, value].concat();
        let page = read(
            fragment.as_slice(),
            &window("since=7d&cursor=1796731200.400000000")?,
        )?;
        assert_eq!(page.lines.len(), 1);
        assert!(page.lines.first().is_some_and(|line| line.ends_with(MASK)));
        Ok(())
    }

    #[test]
    fn known_context_anchor_survives_a_quiet_follow_window() -> io::Result<()> {
        let label = record("2026-12-08T12:00:00.100000000Z password:\n");
        let initial = window("since=7d&until=1796731260")?;
        let first = read(label.as_slice(), &initial)?;
        assert_eq!(first.cursor.stamp, initial.until);
        let next = window(&format!("since=7d&cursor={}&follow=1", first.cursor))?;
        assert_eq!(Some(next.upstream_start()), first.cursor.context);
        let bytes = [
            label,
            record("2026-12-08T14:00:00.000000000Z synthetic continuation\n"),
        ]
        .concat();
        let page = read(bytes.as_slice(), &next)?;
        assert_eq!(page.lines.len(), 1);
        assert!(page.lines.first().is_some_and(|line| line.ends_with(MASK)));
        Ok(())
    }

    #[test]
    fn invalid_utf8_and_reordered_frames_leave_the_rest_of_the_page_available() -> io::Result<()> {
        let bytes = [
            record("2026-12-08T12:00:00.200000000Z first visible record\n"),
            record("2026-12-08T12:00:00.100000000Z late visible record\n"),
            wire(1, b"2026-12-08T12:00:00.300000000Z invalid \xff\n"),
            record("2026-12-08T12:00:00.400000000Z possible continuation\n"),
            record("2026-12-08T12:00:00.500000000Z last visible record\n"),
        ]
        .concat();
        let page = read(bytes.as_slice(), &window("since=7d")?)?;
        assert!(page.truncated);
        assert_eq!(page.lines.len(), 4);
        assert!(page.lines.first().is_some_and(|line| line.ends_with(MASK)));
        assert!(
            page.lines
                .last()
                .is_some_and(|line| line.ends_with("last visible record"))
        );
        assert_eq!(
            page.lines
                .iter()
                .filter(|line| line.ends_with(MASK))
                .count(),
            3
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
