//! Seed inputs consumed by the ordinary Lab report parsers.

use std::{fs::OpenOptions, io, io::Write, path::Path};

pub(crate) const COMPARISON: &str = "comparison.json";
pub(crate) const SERIES_ARCHIVE: &str = "series-archive.json";
pub(crate) const MAKER_COMPETITION: &str = "maker-competition.json";

pub(super) fn write(root: &Path) -> io::Result<()> {
    for (name, bytes) in [
        (COMPARISON, include_str!("../mock/comparison.json")),
        (SERIES_ARCHIVE, include_str!("../mock/series-archive.json")),
        (
            MAKER_COMPETITION,
            include_str!("../mock/maker-competition.json"),
        ),
    ] {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join(name))?
            .write_all(bytes.as_bytes())?;
    }
    Ok(())
}
