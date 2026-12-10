use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    io::{self, BufRead, BufReader, Read, Seek},
    path::Path,
};

use flate2::bufread::MultiGzDecoder;
use glitch_canon::{Strict, sha256_hex, sha256_reader};
use glitch_data::tick::schema::{MAX_FRAME_BYTES, ParsedMessage, parse_message};
use serde::{Deserialize, Deserializer, de};
use serde_json::{Value, value::RawValue};

const GIB: u64 = 1024 * 1024 * 1024;
const MAX_RECORD_BYTES: usize = MAX_FRAME_BYTES + 2048;

#[derive(Debug)]
pub enum ArchiveError {
    Io(io::Error),
    Invalid(&'static str),
    Frame(glitch_data::tick::schema::Error),
}

impl fmt::Display for ArchiveError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "capture I/O: {error}"),
            Self::Invalid(reason) => formatter.write_str(reason),
            Self::Frame(error) => write!(formatter, "invalid market message: {error}"),
        }
    }
}

impl std::error::Error for ArchiveError {}

impl From<io::Error> for ArchiveError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub use glitch_data::lead_lag::VerifiedArchive;

// Historical metadata contains additional runtime and environment fields.
#[derive(Deserialize)]
struct Declaration {
    schema_version: u32,
    classification: String,
    declared_at_ms: u64,
    coins: Vec<String>,
    channels: Vec<String>,
    requested_seconds: u64,
    max_raw_bytes: u64,
    max_records: u64,
    code_sha256: BTreeMap<String, String>,
    live_eligible: bool,
}

#[derive(Deserialize)]
struct Summary {
    declaration_sha256: String,
    ended_at_ms: u64,
    records: u64,
    raw_bytes: u64,
    trade_events: u64,
    complete: bool,
    continuous_connection: bool,
    live_eligible: bool,
    #[serde(deserialize_with = "chunk_manifest")]
    files: BTreeMap<String, Chunk>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Chunk {
    sha256: String,
    bytes: u64,
}

// Serde's derived struct decoder also accepts arrays in field order. The
// legacy manifest requires named fields for every chunk.
fn chunk_manifest<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, Chunk>, D::Error> {
    let chunks = BTreeMap::<String, serde_json::Map<String, Value>>::deserialize(deserializer)?;
    chunks
        .into_iter()
        .map(|(name, object)| {
            serde_json::from_value(Value::Object(object))
                .map(|chunk| (name, chunk))
                .map_err(de::Error::custom)
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    kind: String,
    received_ms: u64,
    monotonic_ns: u64,
    connection: u64,
    payload: Box<RawValue>,
}

fn require(condition: bool, reason: &'static str) -> Result<(), ArchiveError> {
    if condition {
        Ok(())
    } else {
        Err(ArchiveError::Invalid(reason))
    }
}

fn open_file(path: &Path) -> Result<fs::File, ArchiveError> {
    require(
        path.symlink_metadata()?.is_file(),
        "archive files must be regular files without symlinks",
    )?;
    Ok(fs::File::open(path)?)
}

fn bounded_file(path: &Path) -> Result<Vec<u8>, ArchiveError> {
    let mut raw = Vec::new();
    open_file(path)?
        .take(MAX_FRAME_BYTES as u64 + 1)
        .read_to_end(&mut raw)?;
    require(raw.len() <= MAX_FRAME_BYTES, "archive file exceeds 1 MiB")?;
    Ok(raw)
}

fn metadata<T: de::DeserializeOwned>(path: &Path) -> Result<(T, String), ArchiveError> {
    let raw = bounded_file(path)?;
    require(
        raw.iter().find(|byte| !byte.is_ascii_whitespace()) == Some(&b'{'),
        "capture metadata must be a JSON object",
    )?;
    let value = Strict::decode(&raw)
        .map_err(|_| ArchiveError::Invalid("capture metadata contains invalid JSON or fields"))?;
    Ok((value, sha256_hex(&raw)))
}

fn validate_declaration(declaration: &Declaration, summary: &Summary) -> Result<(), ArchiveError> {
    require(
        declaration.schema_version == 1
            && declaration.classification == "public_tick_capture_not_strategy_validation",
        "expected a schema 1 public tick capture declaration",
    )?;
    require(
        !declaration.live_eligible && !summary.live_eligible,
        "public capture must have live_eligible set to false",
    )?;
    require(
        declaration.declared_at_ms <= summary.ended_at_ms,
        "capture end precedes declaration",
    )?;
    let coins: BTreeSet<_> = declaration.coins.iter().collect();
    require(
        !coins.is_empty()
            && coins.len() == declaration.coins.len()
            && coins.iter().all(|coin| !coin.is_empty()),
        "declared symbols must be nonempty and unique",
    )?;
    let channels: BTreeSet<_> = declaration.channels.iter().map(String::as_str).collect();
    require(
        declaration.channels.len() == 3 && channels == BTreeSet::from(["bbo", "l2Book", "trades"]),
        "expected exactly bbo, l2Book, and trades",
    )?;
    require(
        (1..=3600).contains(&declaration.requested_seconds)
            && (1..=GIB).contains(&declaration.max_raw_bytes)
            && (1..=2_000_000).contains(&declaration.max_records),
        "declaration exceeds capture limits",
    )
}

fn directory_names(
    path: &Path,
    include: impl Fn(&str) -> bool,
) -> Result<BTreeSet<String>, ArchiveError> {
    let mut names = BTreeSet::new();
    for entry in path.read_dir()? {
        let name = entry?
            .file_name()
            .into_string()
            .map_err(|_| ArchiveError::Invalid("archive filename is not UTF-8"))?;
        if include(&name) {
            names.insert(name);
        }
    }
    Ok(names)
}

fn verify_source(capture: &Path, declaration: &Declaration) -> Result<(), ArchiveError> {
    let source = capture.join("source");
    require(
        source.symlink_metadata()?.is_dir(),
        "expected a source directory without symlinks",
    )?;
    let hashes = &declaration.code_sha256;
    require(
        (1..=32).contains(&hashes.len())
            && directory_names(&source, |_| true)?.iter().eq(hashes.keys()),
        "source archive must exactly match declaration",
    )?;
    for (name, expected_hash) in hashes {
        let valid_name = name.strip_suffix(".py").is_some_and(|stem| {
            let mut bytes = stem.bytes();
            bytes.next().is_some_and(|byte| byte.is_ascii_lowercase())
                && bytes
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        });
        require(valid_name, "unsafe legacy source filename")?;
        require(
            sha256_hex(&bounded_file(&source.join(name))?) == *expected_hash,
            "source archive hash differs from declaration",
        )?;
    }
    Ok(())
}

#[derive(Default)]
struct Totals {
    records: u64,
    raw_bytes: u64,
    trade_events: u64,
    monotonic_ns: u64,
}

fn object_payload(raw: &RawValue) -> Result<serde_json::Map<String, Value>, ArchiveError> {
    Strict::decode::<Value>(raw.get().as_bytes())
        .ok()
        .and_then(|value| match value {
            Value::Object(object) => Some(object),
            _ => None,
        })
        .ok_or(ArchiveError::Invalid("invalid control event payload"))
}

/// A validated record borrowed from the archive reader.
pub(super) struct Event<'a> {
    pub kind: &'a str,
    pub received_ms: u64,
    pub monotonic_ns: u64,
    pub connection: u64,
    pub message: Option<ParsedMessage>,
}

type Visitor<'a> = dyn FnMut(Event<'_>) -> Result<(), ArchiveError> + 'a;

fn validate_record(
    raw: &[u8],
    coins: &[&str],
    totals: &mut Totals,
    visit: &mut Visitor<'_>,
) -> Result<(), ArchiveError> {
    require(
        raw.trim_ascii_start().first() == Some(&b'{'),
        "capture record must be a JSON object",
    )?;
    let record: Record = serde_json::from_slice(raw)
        .map_err(|_| ArchiveError::Invalid("invalid capture record envelope"))?;
    require(
        record.monotonic_ns >= totals.monotonic_ns,
        "monotonic receipt timestamps decreased",
    )?;
    totals.monotonic_ns = record.monotonic_ns;
    require(
        (1..=3).contains(&record.connection),
        "capture connection must be in [1, 3]",
    )?;
    let mut event = Event {
        kind: &record.kind,
        received_ms: record.received_ms,
        monotonic_ns: record.monotonic_ns,
        connection: record.connection,
        message: None,
    };
    if record.kind == "message" {
        let message = parse_message(record.payload.get(), coins).map_err(ArchiveError::Frame)?;
        let stored: Value = serde_json::from_str(record.payload.get())
            .map_err(|_| ArchiveError::Invalid("invalid stored market payload"))?;
        require(
            stored == message.payload,
            "public trade payload contains unredacted trader addresses",
        )?;
        totals.trade_events += message.trade_count as u64;
        event.message = Some(message);
        return visit(event);
    }

    let payload = object_payload(&record.payload)?;
    let valid = match record.kind.as_str() {
        "connection_attempt" => {
            payload.len() == 1
                && payload.get("attempt").and_then(Value::as_u64) == Some(record.connection)
        }
        "connected" => payload.is_empty(),
        "disconnect" | "error" => {
            payload.len() == 1 && payload.get("reason").and_then(Value::as_str).is_some()
        }
        _ => false,
    };
    require(valid, "invalid capture control event")?;
    visit(event)
}

fn read_chunk(
    file: fs::File,
    declaration: &Declaration,
    coins: &[&str],
    totals: &mut Totals,
    visit: &mut Visitor<'_>,
) -> Result<(), ArchiveError> {
    let mut stream = BufReader::new(MultiGzDecoder::new(BufReader::new(file)));
    let mut raw = Vec::new();
    loop {
        raw.clear();
        let size = (&mut stream)
            .take(MAX_RECORD_BYTES as u64 + 1)
            .read_until(b'\n', &mut raw)?;
        if size == 0 {
            return Ok(());
        }
        require(
            size <= MAX_RECORD_BYTES && raw.last() == Some(&b'\n'),
            "capture record exceeds line limit or lacks a newline",
        )?;
        totals.raw_bytes += size as u64;
        totals.records += 1;
        require(
            totals.raw_bytes <= declaration.max_raw_bytes
                && totals.records <= declaration.max_records,
            "capture records exceed declared limits",
        )?;
        validate_record(&raw, coins, totals, visit)?;
    }
}

/// Verify a local Python-format capture by streaming all gzip records through the
/// public frame schema. Finalized incomplete captures are valid evidence and keep
/// their original completion flags. Source files are hashed and never executed.
pub fn verify_archive(capture: &Path) -> Result<VerifiedArchive, ArchiveError> {
    scan_archive(capture, None, &mut |_| Ok(()))
}

fn checked_capture_path(capture: &Path) -> Result<std::path::PathBuf, ArchiveError> {
    let capture = std::path::absolute(capture)?;
    for path in capture.ancestors().collect::<Vec<_>>().into_iter().rev() {
        require(
            !path.symlink_metadata()?.is_symlink(),
            "capture path contains a symlink",
        )?;
    }
    Ok(capture)
}

/// Check the identity of bounded archive metadata before reading any events.
/// Full validation still belongs to the archive scanner.
pub fn verify_archive_identity(
    capture: &Path,
    declaration_sha256: &str,
    summary_sha256: &str,
) -> Result<(), ArchiveError> {
    let capture = checked_capture_path(capture)?;
    for (name, expected, reason) in [
        (
            "declaration.json",
            declaration_sha256,
            "declaration.json: capture hash differs from the study declaration",
        ),
        (
            "summary.json",
            summary_sha256,
            "summary.json: capture hash differs from the study declaration",
        ),
    ] {
        require(
            sha256_hex(&bounded_file(&capture.join(name))?) == expected,
            reason,
        )?;
    }
    Ok(())
}

pub(super) fn scan_archive(
    capture: &Path,
    scope: Option<(&[&str], u64)>,
    visit: &mut Visitor<'_>,
) -> Result<VerifiedArchive, ArchiveError> {
    let capture = checked_capture_path(capture)?;
    let (declaration, declaration_sha256): (Declaration, _) =
        metadata(&capture.join("declaration.json"))?;
    let (summary, summary_sha256): (Summary, _) = metadata(&capture.join("summary.json"))?;
    require(
        summary.declaration_sha256 == declaration_sha256,
        "capture declaration hash differs from summary",
    )?;
    validate_declaration(&declaration, &summary)?;
    require(
        scope.is_none_or(|(coins, _)| {
            coins
                .iter()
                .all(|coin| declaration.coins.iter().any(|declared| declared == coin))
        }),
        "requested market was not declared in the archive",
    )?;
    require(
        scope.is_none_or(|(_, cutoff)| cutoff <= summary.ended_at_ms),
        "requested cutoff is after the capture ended",
    )?;
    verify_source(&capture, &declaration)?;

    let expected: BTreeSet<_> = (0..summary.files.len())
        .map(|index| format!("events-{index:04}.jsonl.gz"))
        .collect();
    require(
        expected.iter().eq(summary.files.keys())
            && directory_names(&capture, |name| name.ends_with(".jsonl.gz"))? == expected,
        "chunk files must exactly match the contiguous manifest",
    )?;

    let coins: Vec<_> = declaration.coins.iter().map(String::as_str).collect();
    let mut totals = Totals::default();
    let mut compressed_bytes = 0;
    for (name, chunk) in summary.files {
        let mut file = open_file(&capture.join(name))?;
        require(
            file.metadata()?.len() == chunk.bytes,
            "chunk byte count differs from summary",
        )?;
        require(
            chunk.bytes <= GIB / 2 - compressed_bytes,
            "compressed capture exceeds 512 MiB",
        )?;
        compressed_bytes += chunk.bytes;
        let (hash, read) = sha256_reader((&mut file).take(chunk.bytes + 1))?;
        require(
            read == chunk.bytes && hash == chunk.sha256,
            "capture chunk hash or byte count differs from summary",
        )?;
        file.rewind()?;
        read_chunk(file, &declaration, &coins, &mut totals, visit)?;
    }
    require(
        (totals.records, totals.raw_bytes, totals.trade_events)
            == (summary.records, summary.raw_bytes, summary.trade_events),
        "capture totals differ from summary",
    )?;
    Ok(VerifiedArchive {
        declaration_sha256,
        summary_sha256,
        records: totals.records,
        raw_bytes: totals.raw_bytes,
        trade_events: totals.trade_events,
        complete: summary.complete,
        continuous_connection: summary.continuous_connection,
        live_eligible: false,
    })
}
