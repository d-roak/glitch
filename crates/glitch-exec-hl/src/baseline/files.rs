use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Read, Write},
    path::{Component, Path},
    sync::atomic::{AtomicU64, Ordering},
};

use rustix::fs::{AtFlags, CWD, Mode, OFlags, linkat, mkdirat, openat, renameat, unlinkat};
use serde::de::DeserializeOwned;

use super::Result;

const MAX_BYTES: u64 = 16 * 1024 * 1024;
const DIRECTORY: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(super) fn parent(path: &Path) -> Result<(File, &OsStr)> {
    let name = path.file_name().ok_or("baseline requires a file name")?;
    let parent = path
        .parent()
        .ok_or("baseline requires a parent directory")?;
    let mut directory = File::from(openat(
        CWD,
        if path.is_absolute() { "/" } else { "." },
        DIRECTORY,
        Mode::empty(),
    )?);
    for component in parent.components() {
        match component {
            Component::Normal(name) => {
                directory = File::from(openat(&directory, name, DIRECTORY, Mode::empty())?);
            }
            Component::RootDir | Component::CurDir => {}
            _ => return Err("baseline path contains a parent traversal".into()),
        }
    }
    Ok((directory, name))
}

pub(super) fn archive(parent: &File, name: &OsStr, writable: bool) -> Result<Option<File>> {
    match openat(parent, name, DIRECTORY, Mode::empty()) {
        Ok(fd) => return Ok(Some(File::from(fd))),
        Err(rustix::io::Errno::NOENT) if !writable => return Ok(None),
        Err(rustix::io::Errno::NOENT) => {}
        Err(error) => return Err(error.into()),
    }
    match mkdirat(parent, name, Mode::from_bits_truncate(0o700)) {
        Ok(()) | Err(rustix::io::Errno::EXIST) => parent.sync_all()?,
        Err(error) => return Err(error.into()),
    }
    Ok(Some(File::from(openat(
        parent,
        name,
        DIRECTORY,
        Mode::empty(),
    )?)))
}

pub(super) fn read<T: DeserializeOwned>(directory: &File, name: &OsStr) -> Result<Option<T>> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = match openat(directory, name, flags, Mode::empty()) {
        Ok(fd) => File::from(fd),
        Err(rustix::io::Errno::NOENT) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !file.metadata()?.is_file() {
        return Err("baseline state must be a regular file".into());
    }
    let mut bytes = Vec::new();
    if file.take(MAX_BYTES + 1).read_to_end(&mut bytes)? as u64 > MAX_BYTES {
        return Err("baseline state exceeds 16 MiB".into());
    }
    Ok(Some(serde_json::from_slice(&bytes)?))
}

/// Returns false when an immutable target already exists.
pub(super) fn write<T: serde::Serialize>(
    directory: &File,
    name: &OsStr,
    value: &T,
    immutable: bool,
) -> Result<bool> {
    let (temp, mut file) = temporary(directory)?;
    let result = (|| {
        serde_json::to_writer(&mut file, value)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        if immutable {
            match linkat(directory, temp.as_str(), directory, name, AtFlags::empty()) {
                Ok(()) => {}
                Err(rustix::io::Errno::EXIST) => return Ok(false),
                Err(error) => return Err(error.into()),
            }
        } else {
            renameat(directory, temp.as_str(), directory, name)?;
        }
        Ok(true)
    })();
    match unlinkat(directory, temp.as_str(), AtFlags::empty()) {
        Ok(()) | Err(rustix::io::Errno::NOENT) => {}
        Err(error) => return Err(error.into()),
    }
    directory.sync_all()?;
    result
}

fn temporary(directory: &File) -> io::Result<(String, File)> {
    loop {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let name = format!(".baseline-{}-{sequence}.tmp", std::process::id());
        let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC;
        match openat(
            directory,
            name.as_str(),
            flags,
            Mode::from_bits_truncate(0o600),
        ) {
            Ok(fd) => return Ok((name, File::from(fd))),
            Err(rustix::io::Errno::EXIST) => {}
            Err(error) => return Err(error.into()),
        }
    }
}
