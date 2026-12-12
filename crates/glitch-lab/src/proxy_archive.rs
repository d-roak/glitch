use std::{
    fs::{self, File},
    io::{self, Write},
    path::Path,
};

use tempfile::NamedTempFile;

pub fn start(run: &Path, declaration: &[u8]) -> io::Result<()> {
    fs::create_dir(run)?;
    let parent = run.parent().filter(|path| !path.as_os_str().is_empty());
    File::open(parent.unwrap_or_else(|| Path::new(".")))?.sync_all()?;
    publish(run, "declaration.json", declaration)
}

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
    fn rejects_missing_declaration_and_preserves_existing_result() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let run = root.path().join("run");
        assert!(
            finish(&run, b"missing declaration")
                .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
        );
        start(&run, b"declaration")?;
        finish(&run, b"result")?;
        assert!(
            finish(&run, b"replacement")
                .is_err_and(|error| error.kind() == io::ErrorKind::AlreadyExists)
        );
        assert_eq!(fs::read(run.join("declaration.json"))?, b"declaration");
        assert_eq!(fs::read(run.join("result.json"))?, b"result");
        Ok(())
    }
}
