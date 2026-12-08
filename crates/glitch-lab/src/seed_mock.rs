use std::{fs, io, io::Write, path::Path};

use glitch_store::Registry;

const MARKER: &str = ".glitch-lab-mock";
const VERSION: &[u8] = b"glitch-lab mock v1\n";
pub(crate) const REGISTRY: &str = "registry.sqlite3";

pub const USAGE: &str = "glitch-lab seed-mock <directory>";

/// Create a separate mock registry and report inputs without opening an existing registry.
pub fn seed(root: &Path) -> Result<(), crate::viewer::ViewerError> {
    fs::create_dir_all(root)?;
    if root.symlink_metadata()?.is_symlink() || fs::read_dir(root)?.next().is_some() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "seed-mock requires a new or empty directory",
        )
        .into());
    }
    let mut marker = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(MARKER))?;
    marker.write_all(VERSION)?;
    crate::mock_reports::write(root)?;

    // Reserve the path first so an existing file can never be opened for writes.
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(REGISTRY))?;
    let db = root.join(REGISTRY);
    let mut registry = Registry::open_rw(&db)?;
    crate::mock_evidence::populate(root, &db, &mut registry)?;
    Ok(())
}

pub(crate) fn require_marker(root: &Path) -> io::Result<()> {
    if fs::read(root.join(MARKER))? != VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid Lab mock marker",
        ));
    }
    Ok(())
}

/// Identify a seeded mock registry through its directory marker.
pub fn is_marked_registry(path: &Path) -> io::Result<bool> {
    let path = path.canonicalize()?;
    if path.file_name().is_none_or(|name| name != REGISTRY) {
        return Ok(false);
    }
    match path.with_file_name(MARKER).symlink_metadata() {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}
