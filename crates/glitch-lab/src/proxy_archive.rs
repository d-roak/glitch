//! Durable publication of a local proxy replay attempt and its result.

use std::{
    fs::{self, File},
    io::{self, Write},
    path::Path,
};

use tempfile::NamedTempFile;

/// Reserve a fresh directory and persist the declaration before replay.
pub fn start(run: &Path, declaration: &[u8]) -> io::Result<()> {
    fs::create_dir(run)?;
    let parent = run.parent().filter(|path| !path.as_os_str().is_empty());
    File::open(parent.unwrap_or_else(|| Path::new(".")))?.sync_all()?;
    publish(run, "declaration.json", declaration)
}

/// Publish the completed or rejected attempt without replacing an earlier result.
pub fn finish(run: &Path, result: &[u8]) -> io::Result<()> {
    File::open(run.join("declaration.json"))?;
    publish(run, "result.json", result)
}

fn publish(run: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let mut staged = NamedTempFile::new_in(run)?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    staged
        .persist_noclobber(run.join(name))
        .map_err(|error| error.error)?;
    File::open(run)?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_missing_declaration_and_preserves_existing_result() {
        let root = tempfile::tempdir().unwrap();
        let run = root.path().join("run");
        assert_eq!(
            finish(&run, b"missing declaration").unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        start(&run, b"declaration").unwrap();
        finish(&run, b"result").unwrap();
        assert_eq!(
            finish(&run, b"replacement").unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(
            fs::read(run.join("declaration.json")).unwrap(),
            b"declaration"
        );
        assert_eq!(fs::read(run.join("result.json")).unwrap(), b"result");
    }
}
