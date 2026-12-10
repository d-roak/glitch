use std::collections::BTreeMap;
use std::io::{self, Read};
use std::time::{Duration, Instant};

use crate::log_clock::{Cursor, Stamp};
use crate::redact::{MASK, Redactor};

const MAX_RANGE: u64 = 7 * 86_400;
const MAX_LINES: usize = 500;
const MAX_LINE_BYTES: usize = 8_192;
const MAX_BYTES: usize = 256 * 1024;
const CONTEXT_SECONDS: u64 = 300;
const CONTEXT_BYTES: usize = 512 * 1024;
const CONTEXT_TIME: Duration = Duration::from_secs(1);

pub struct Query {
    pub name: String,
    pub cursor: Cursor,
    pub until: Stamp,
    pub limit: usize,
    pub follow: bool,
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
        })
    }

    pub fn context_window(&self) -> Option<(Stamp, Stamp)> {
        Some((
            self.cursor.stamp.preceding(CONTEXT_SECONDS),
            self.cursor.stamp.previous()?,
        ))
    }
}

#[derive(Debug)]
pub struct Page {
    pub lines: Vec<String>,
    pub cursor: Cursor,
    pub truncated: bool,
    pub more: bool,
}

#[derive(Default)]
pub struct Context {
    redactor: Redactor,
    fragment: [bool; 2],
    pub limited: bool,
}

impl Context {
    pub fn unavailable() -> Self {
        Self {
            limited: true,
            ..Self::default()
        }
    }

    fn project(&mut self, frame: &Record) -> (&'static str, bool) {
        let continued = self.fragment.contains(&true);
        let fragment = if frame.stream == 1 {
            &mut self.fragment[0]
        } else {
            &mut self.fragment[1]
        };
        *fragment = !frame.body.ends_with(b"\n")
            || frame.body.iter().filter(|byte| **byte == b'\n').count() != 1;
        let message = frame
            .message()
            .and_then(|message| std::str::from_utf8(message).ok());
        let Some(message) = message else {
            *fragment = true;
            return (MASK, true);
        };
        let summary = self.redactor.line(message.trim_end_matches('\n'));
        if continued || *fragment || frame.body.len() > MAX_LINE_BYTES {
            (MASK, false)
        } else {
            (summary, false)
        }
    }
}

struct Record {
    stream: u8,
    body: Vec<u8>,
}

impl Record {
    fn timestamp(&self) -> Option<(&str, Stamp)> {
        let timestamp = self.body.split(|byte| *byte == b' ').next()?;
        let timestamp = std::str::from_utf8(timestamp).ok()?;
        Some((timestamp, Stamp::docker(timestamp)?))
    }

    fn message(&self) -> Option<&[u8]> {
        self.body.splitn(2, |byte| *byte == b' ').nth(1)
    }
}

enum Frame {
    Eof,
    Limit,
    Record(Record),
}

fn frame(input: &mut impl Read, remaining: &mut usize, allow_body: bool) -> io::Result<Frame> {
    let mut header = [0; 8];
    if *remaining < header.len() {
        return Ok(Frame::Limit);
    }
    if input.read(&mut header[..1])? == 0 {
        return Ok(Frame::Eof);
    }
    if !allow_body {
        return Ok(Frame::Limit);
    }
    input.read_exact(&mut header[1..])?;
    let [stream @ (1 | 2), 0, 0, 0, a, b, c, d] = header else {
        return Err(io::Error::other("invalid Docker log frame"));
    };
    let length = u32::from_be_bytes([a, b, c, d]) as usize;
    if length > *remaining - header.len() {
        return Ok(Frame::Limit);
    }
    *remaining -= header.len() + length;
    let mut body = vec![0; length];
    input.read_exact(&mut body)?;
    Ok(Frame::Record(Record { stream, body }))
}

// Context is a separate upstream range and budget. Its records are never
// emitted or searched. Even incomplete context cannot expose source text,
// because the page only projects fixed summaries.
pub fn read_context(mut input: impl Read, start: Stamp, end: Stamp) -> Context {
    let deadline = Instant::now() + CONTEXT_TIME;
    let mut remaining = CONTEXT_BYTES;
    let mut context = Context::default();
    while Instant::now() < deadline {
        match frame(&mut input, &mut remaining, true) {
            Ok(Frame::Eof) => return context,
            Ok(Frame::Limit) | Err(_) => break,
            Ok(Frame::Record(record)) => {
                if record
                    .timestamp()
                    .is_some_and(|(_, stamp)| (start..=end).contains(&stamp))
                {
                    let (_, invalid) = context.project(&record);
                    context.limited |= invalid;
                } else {
                    context.limited = true;
                }
            }
        }
    }
    context.limited = true;
    context
}

pub fn read(mut input: impl Read, query: &Query, mut context: Context) -> io::Result<Page> {
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut remaining = MAX_BYTES;
    let mut count = 0;
    let mut skip = query.cursor.consumed;
    let mut page = Page {
        lines: Vec::new(),
        cursor: query.cursor,
        truncated: query.expired_cursor,
        more: false,
    };
    while Instant::now() < deadline {
        let record = match frame(&mut input, &mut remaining, count < query.limit)? {
            Frame::Eof => {
                if query.until > page.cursor.stamp {
                    page.cursor = Cursor::at(query.until);
                }
                return Ok(page);
            }
            Frame::Limit => break,
            Frame::Record(record) => record,
        };
        let Some((timestamp, stamp)) = record.timestamp() else {
            page.truncated = true;
            continue;
        };
        if !(query.cursor.stamp..=query.until).contains(&stamp) {
            page.truncated = true;
            continue;
        }
        let (summary, invalid) = context.project(&record);
        page.truncated |= invalid;
        if stamp == query.cursor.stamp && skip > 0 {
            skip -= 1;
            continue;
        }
        if stamp < page.cursor.stamp {
            page.truncated = true;
            continue;
        }
        page.cursor.advance(stamp);
        count += 1;
        if query
            .search
            .as_ref()
            .is_none_or(|search| summary.contains(search))
        {
            let stream = if record.stream == 1 {
                "stdout"
            } else {
                "stderr"
            };
            page.lines.push(format!("{timestamp} [{stream}] {summary}"));
        }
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

    // Simulate the Docker edge: the context and page responses contain
    // disjoint ranges. Keep malformed bytes in the page for parser tests.
    fn read(mut bytes: &[u8], query: &Query) -> io::Result<Page> {
        let mut prefix = Vec::new();
        let mut page = Vec::new();
        while !bytes.is_empty() {
            let Some([_, _, _, _, a, b, c, d, ..]) = bytes.get(..8) else {
                page.extend_from_slice(bytes);
                break;
            };
            let length = u32::from_be_bytes([*a, *b, *c, *d]) as usize;
            let Some((frame, rest)) = bytes.split_at_checked(length + 8) else {
                page.extend_from_slice(bytes);
                break;
            };
            bytes = rest;
            let stamp = frame
                .get(8..)
                .and_then(|body| body.split(|byte| *byte == b' ').next())
                .and_then(|stamp| std::str::from_utf8(stamp).ok())
                .and_then(Stamp::docker);
            if stamp.is_some_and(|stamp| stamp < query.cursor.stamp) {
                if query.context_window().is_some_and(|(start, end)| {
                    stamp.is_some_and(|stamp| (start..=end).contains(&stamp))
                }) {
                    prefix.extend_from_slice(frame);
                }
            } else {
                page.extend_from_slice(frame);
            }
        }
        let context = query
            .context_window()
            .map_or_else(Context::default, |(start, end)| {
                read_context(prefix.as_slice(), start, end)
            });
        super::read(page.as_slice(), query, context)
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
            assert!(
                history
                    .context_window()
                    .is_some_and(|(_, end)| end < history.cursor.stamp)
            );
            let follow = window(&format!(
                "q=&since={since}&limit=500&cursor=1796739999.000000001~2&follow=1"
            ))?;
            assert!(
                follow
                    .context_window()
                    .is_some_and(|(_, end)| end < follow.cursor.stamp)
            );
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
                .is_some_and(|line| line.ends_with("[ready]"))
        );
        let query = window("since=7d&q=ter2")?;
        assert!(read(bytes.as_slice(), &query)?.lines.is_empty());
        Ok(())
    }

    #[test]
    fn capped_pages_resume_same_timestamp_and_quiet_window_advances() -> io::Result<()> {
        let stamp = Stamp::docker(TIMESTAMP).ok_or_else(|| io::Error::other("timestamp"))?;
        assert_eq!(stamp.to_string(), "1796731200.123456789");
        let bytes = [frame("service started"), frame("connection established")].concat();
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
                .is_some_and(|line| line.ends_with("[connection established]"))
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
    fn credential_forms_are_masked_before_search() -> io::Result<()> {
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
        let third_audit = [
            "DB_PASS_PROD=auditsyntheticvalue",
            "PASS2=auditsyntheticvalue",
            "pwd1=auditsyntheticvalue",
            "KEY_1=auditsyntheticvalue",
            "BASIC_AUTH=auditsyntheticvalue",
            "NPM_AUTH=auditsyntheticvalue",
            "creds=auditsyntheticvalue",
            "pswd=auditsyntheticvalue",
            "PHPSESSID=auditsyntheticvalue",
            "jwt=auditsyntheticvalue",
            "tok=auditsyntheticvalue",
            "mariadb -pauditsyntheticvalue",
            "mysqldump -pauditsyntheticvalue",
            "mysqladmin -pauditsyntheticvalue",
            "mongosh -p auditsyntheticvalue",
            "podman login -p auditsyntheticvalue",
            "helm registry login -p auditsyntheticvalue",
            "ldapsearch -w auditsyntheticvalue",
            "zip -P auditsyntheticvalue",
            "http -a user:auditsyntheticvalue",
            "ACL SETUSER bob on >auditsyntheticvalue",
            "IDENTIFIED  BY 'auditsyntheticvalue'",
            "backup phrase: auditsyntheticvalue",
        ];
        for line in forms.into_iter().chain(third_audit) {
            let bytes = [
                frame("ready for connections"),
                frame("ready for connections"),
                frame(line),
            ]
            .concat();
            let page = read(bytes.as_slice(), &window("since=7d")?)?;
            assert_eq!(page.lines.len(), 3);
            assert!(
                page.lines
                    .get(1)
                    .is_some_and(|line| line.ends_with("[ready]"))
            );
            assert!(
                page.lines.last().is_some_and(|line| line.ends_with(MASK)),
                "{line}"
            );
            assert!(
                read(bytes.as_slice(), &window("since=7d&q=hunter2")?)?
                    .lines
                    .is_empty()
            );
            assert!(
                read(bytes.as_slice(), &window("since=7d&q=auditsyntheticvalue")?)?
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
        assert!(first.more);
        let next = window(&format!("since=7d&cursor={}&follow=1", first.cursor))?;
        let bytes = [label, blank, stderr.clone(), value.clone()].concat();
        let follow = read(bytes.as_slice(), &next)?;
        assert!(follow.lines.last().is_some_and(|line| line.ends_with(MASK)));
        for boundary in [
            "since=1796731200.400000000",
            "since=7d&cursor=1796731200.400000000",
        ] {
            let query = window(boundary)?;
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
    fn context_older_than_thirty_seconds_masks_known_events_after_cross_stream_prompts()
    -> io::Result<()> {
        for prompt in [
            b"2026-12-08T11:58:20.000000000Z password:\n".as_slice(),
            b"2026-12-08T11:58:20.000000000Z backup phrase:\n",
            b"2026-12-08T11:58:20.000000000Z \x1b[31mINFO -----BEGIN PRIVATE KEY-----\x1b[0m\n",
        ] {
            let bytes = [
                wire(2, prompt),
                record("2026-12-08T11:59:40.000000000Z \n"),
                record("2026-12-08T11:59:50.000000000Z (shown once)\n"),
                record("2026-12-08T11:59:51.000000000Z ------\n"),
                record("2026-12-08T12:00:00.000000000Z ready for connections\n"),
            ]
            .concat();
            for boundary in ["since=1796731200", "since=7d&cursor=1796731200&follow=1"] {
                let page = read(bytes.as_slice(), &window(boundary)?)?;
                assert_eq!(page.lines.len(), 1);
                assert!(page.lines.first().is_some_and(|line| line.ends_with(MASK)));
                assert!(
                    read(bytes.as_slice(), &window(&format!("{boundary}&q=ready"))?)?
                        .lines
                        .is_empty()
                );
            }
        }
        Ok(())
    }

    #[test]
    fn busy_context_is_capped_independently_of_the_page() -> io::Result<()> {
        let query = window("since=7d&cursor=1796731200&limit=1&follow=1")?;
        let (start, end) = query
            .context_window()
            .ok_or_else(|| io::Error::other("context bounds"))?;
        let busy = record(&format!(
            "2026-12-08T11:59:59.000000000Z {}\n",
            "x".repeat(4_000)
        ))
        .repeat(150);
        assert!(busy.len() > CONTEXT_BYTES);
        let context = read_context(busy.as_slice(), start, end);
        assert!(context.limited);
        let next = frame("service started");
        let page = super::read(next.as_slice(), &query, context)?;
        assert!(
            page.lines
                .first()
                .is_some_and(|line| line.ends_with("[started]"))
        );
        assert!(!page.more);
        Ok(())
    }

    #[test]
    fn a_stderr_warning_does_not_pin_follow_and_quiet_windows_show_known_events() -> io::Result<()>
    {
        let query = window("since=7d&cursor=1796731200&follow=1")?;
        let bytes = [
            wire(
                2,
                b"2026-12-08T11:59:01.000000000Z warning: invalid token\n",
            ),
            frame("ready for connections"),
        ]
        .concat();
        for input in [bytes.as_slice(), frame("ready for connections").as_slice()] {
            let page = read(input, &query)?;
            assert_eq!(page.lines.len(), 1);
            assert!(
                page.lines
                    .first()
                    .is_some_and(|line| line.ends_with("[ready]"))
            );
            assert_eq!(page.cursor.stamp, query.until);
        }
        let context = Context::unavailable();
        let bytes = [frame("unknown raw payload"), frame("service started")].concat();
        let page = super::read(bytes.as_slice(), &query, context)?;
        assert!(page.lines.first().is_some_and(|line| line.ends_with(MASK)));
        assert!(
            page.lines
                .last()
                .is_some_and(|line| line.ends_with("[started]"))
        );
        Ok(())
    }

    #[test]
    fn invalid_utf8_and_reordered_frames_leave_the_rest_of_the_page_available() -> io::Result<()> {
        let bytes = [
            record("2026-12-08T12:00:00.200000000Z server started\n"),
            record("2026-12-08T12:00:00.100000000Z server stopped\n"),
            wire(1, b"2026-12-08T12:00:00.300000000Z invalid \xff\n"),
            record("2026-12-08T12:00:00.400000000Z possible continuation\n"),
            record("2026-12-08T12:00:00.500000000Z shutdown complete\n"),
        ]
        .concat();
        let page = read(bytes.as_slice(), &window("since=7d")?)?;
        assert!(page.truncated);
        assert_eq!(page.lines.len(), 4);
        assert!(
            page.lines
                .first()
                .is_some_and(|line| line.ends_with("[started]"))
        );
        assert!(
            page.lines
                .last()
                .is_some_and(|line| line.ends_with("[shutdown complete]"))
        );
        assert_eq!(
            page.lines
                .iter()
                .filter(|line| line.ends_with(MASK))
                .count(),
            2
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
