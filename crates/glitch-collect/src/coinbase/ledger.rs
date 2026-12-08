use super::{Backfill, Candle, Error, Product, Window, normalize};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions, create_dir_all, rename};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub schema_version: u32,
    pub product: Product,
    pub granularity: u64,
    pub window: Window,
    /// UTC epoch milliseconds when the complete HTTP body had been read.
    pub retrieved_at_ms: u64,
    /// Monotonic request time through body receipt, excluding pacing.
    pub round_trip_ms: u64,
    pub sha256: String,
    pub response: String,
    pub candles: Vec<Candle>,
}

impl Record {
    fn digest(&self) -> Result<String, Error> {
        Ok(glitch_canon::sha256_hex(&serde_json::to_vec(&(
            self.schema_version,
            self.product,
            self.granularity,
            self.window,
            self.retrieved_at_ms,
            self.round_trip_ms,
            &self.response,
        ))?))
    }
}

#[derive(Debug, Default, Serialize)]
pub struct Summary {
    pub reused_windows: u64,
    pub fetched_windows: u64,
    pub candles: u64,
    pub live_eligible: bool,
}

const MAX_RECORD_BYTES: u64 = 4 * 1024 * 1024;

fn lock_directory(directory: &Path) -> Result<(File, File), Error> {
    create_dir_all(directory)?;
    let dir = File::open(directory)?;
    // Serialize runs sharing an output directory, including across processes.
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(directory.join(".coinbase.lock"))?;
    lock.lock()?;
    Ok((dir, lock))
}

pub(super) fn run(
    directory: &Path,
    request: Backfill,
    mut fetch: impl FnMut(Window) -> Result<super::PageResponse, Error>,
) -> Result<Summary, Error> {
    let (dir, _lock) = lock_directory(directory)?;
    let mut summary = Summary::default();
    for window in request.windows() {
        let (record, written) = page(directory, &dir, request, window, MAX_RECORD_BYTES, || {
            fetch(window)
        })?;
        if written == 0 {
            summary.reused_windows += 1;
        } else {
            summary.fetched_windows += 1;
        }
        summary.candles += record.candles.len() as u64;
    }
    Ok(summary)
}

pub(super) fn one_page(
    directory: &Path,
    request: Backfill,
    remaining_bytes: u64,
    fetch: impl FnOnce() -> Result<super::PageResponse, Error>,
) -> Result<(Record, u64), Error> {
    request.check_page()?;
    let (dir, _lock) = lock_directory(directory)?;
    page(
        directory,
        &dir,
        request,
        request.window,
        remaining_bytes,
        fetch,
    )
}

fn page(
    directory: &Path,
    dir: &File,
    request: Backfill,
    window: Window,
    remaining_bytes: u64,
    fetch: impl FnOnce() -> Result<super::PageResponse, Error>,
) -> Result<(Record, u64), Error> {
    let path = directory.join(format!(
        "{}-{}-{}-{}.json",
        request.product.id(),
        request.granularity,
        window.start,
        window.end
    ));
    match File::open(&path) {
        Ok(file) => {
            let mut bytes = Vec::new();
            file.take(MAX_RECORD_BYTES + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > MAX_RECORD_BYTES {
                return Err(Error::CoinbaseLedger);
            }
            let record: Record =
                serde_json::from_slice(&bytes).map_err(|_| Error::CoinbaseLedger)?;
            if record.schema_version != 1
                || record.product != request.product
                || record.granularity != request.granularity
                || record.window != window
                || record.digest()? != record.sha256
                || normalize(
                    record.product,
                    window,
                    record.granularity,
                    record.retrieved_at_ms,
                    record.response.as_bytes(),
                )? != record.candles
            {
                return Err(Error::CoinbaseLedger);
            }
            Ok((record, 0))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let super::PageResponse {
                received_ms,
                round_trip_ms,
                bytes,
            } = fetch()?;
            let candles = normalize(
                request.product,
                window,
                request.granularity,
                received_ms,
                &bytes,
            )?;
            let response = String::from_utf8(bytes).map_err(|_| Error::CoinbaseLedger)?;
            let mut record = Record {
                schema_version: 1,
                product: request.product,
                granularity: request.granularity,
                window,
                retrieved_at_ms: received_ms,
                round_trip_ms,
                sha256: String::new(),
                response,
                candles,
            };
            record.sha256 = record.digest()?;
            let encoded = serde_json::to_vec(&record)?;
            let written = encoded.len() as u64;
            if written > remaining_bytes.min(MAX_RECORD_BYTES) {
                return Err(Error::CoinbaseArchiveBudget);
            }
            let staging = directory.join(".coinbase-window.tmp");
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&staging)?;
            file.write_all(&encoded)?;
            file.sync_all()?;
            rename(staging, path)?;
            dir.sync_all()?;
            Ok((record, written))
        }
        Err(error) => Err(error.into()),
    }
}
