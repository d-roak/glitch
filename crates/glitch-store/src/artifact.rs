use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use tempfile::NamedTempFile;

use crate::{Error, sha256};

/// Immutable content addressed by lowercase SHA-256.
///
/// The caller provides an existing storage root on a filesystem that supports
/// directory fsync and atomic no-clobber publication.
pub struct ArtifactStore {
    root: PathBuf,
}

impl ArtifactStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn put(&self, bytes: &[u8]) -> Result<String, Error> {
        let digest = sha256(bytes);
        let path = self.path(&digest)?;
        let algorithm = self.root.join("sha256");
        let shard = path.parent().ok_or(Error::InvalidPath)?;
        create_directory(&algorithm)?;
        create_directory(shard)?;

        if !path.try_exists()? {
            let mut staged = NamedTempFile::new_in(shard)?;
            staged.write_all(bytes)?;
            staged.as_file().sync_all()?;
            match staged.persist_noclobber(&path) {
                Ok(_) => {}
                Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                    self.get(&digest)?;
                }
                Err(error) => return Err(error.error.into()),
            }
        } else {
            self.get(&digest)?;
        }

        for directory in [shard, algorithm.as_path(), self.root.as_path()] {
            File::open(directory)?.sync_all()?;
        }
        Ok(digest)
    }

    pub fn get(&self, digest: &str) -> Result<Vec<u8>, Error> {
        let bytes = fs::read(self.path(digest)?)?;
        if sha256(&bytes) != digest {
            return Err(Error::DigestMismatch);
        }
        Ok(bytes)
    }

    fn path(&self, digest: &str) -> Result<PathBuf, Error> {
        if digest.len() != 64
            || !digest
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(Error::InvalidDigest);
        }
        Ok(self
            .root
            .join("sha256")
            .join(&digest[..2])
            .join(&digest[2..]))
    }
}

fn create_directory(path: &Path) -> std::io::Result<()> {
    match fs::create_dir(path) {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && path.is_dir() => Ok(()),
        result => result,
    }
}
