//! JSON codecs and hashing for Glitch research records.
mod decode;
mod encode;
pub mod manifest;

pub use decode::{DecimalString, Strict};
pub use encode::{EncodeError, Indent, Jcs, LegacyDigest, PyJson};

use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

/// JSON values with distinct integer and binary64 representations and ordered object entries.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Integer(i64),
    #[allow(clippy::disallowed_types)] // Python and ECMAScript JSON represent floats as binary64.
    Float(f64),
    String(String),
    Array(Vec<Value>),
    Object(Vec<(String, Value)>),
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Hash byte slices in sequence without allocating a contiguous buffer.
pub fn sha256_parts<'a>(parts: impl IntoIterator<Item = &'a [u8]>) -> String {
    let mut digest = Sha256::new();
    for part in parts {
        digest.update(part);
    }
    hex::encode(digest.finalize())
}

pub fn sha256_file(path: impl AsRef<Path>) -> io::Result<String> {
    sha256_reader(File::open(path)?).map(|(hash, _)| hash)
}

/// Hash an existing reader and return the digest and number of bytes read.
pub fn sha256_reader(mut reader: impl Read) -> io::Result<(String, u64)> {
    let mut digest = Sha256::new();
    let bytes = io::copy(&mut reader, &mut DigestWriter(&mut digest))?;
    Ok((hex::encode(digest.finalize()), bytes))
}

struct DigestWriter<'a>(&'a mut Sha256);

impl Write for DigestWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub trait Clock {
    /// Milliseconds since the Unix epoch.
    fn wall_ms(&self) -> u64;

    /// Milliseconds from a clock-specific monotonic origin.
    fn monotonic_ms(&self) -> u64;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixedClock {
    pub wall_ms: u64,
    pub monotonic_ms: u64,
}

impl Clock for FixedClock {
    fn wall_ms(&self) -> u64 {
        self.wall_ms
    }

    fn monotonic_ms(&self) -> u64 {
        self.monotonic_ms
    }
}
