use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

const MAX_ASSET_BYTES: u64 = 16 * 1024 * 1024;
const REVALIDATE: &str = "no-cache";
const IMMUTABLE: &str = "public, max-age=31536000, immutable";

pub(super) struct Web {
    root: PathBuf,
    index: Vec<u8>,
}

pub(super) enum Response<'a> {
    Index(&'a [u8]),
    Asset {
        data: Vec<u8>,
        content_type: &'static str,
        cache_control: &'static str,
    },
    InvalidPath,
    Missing,
}

impl Web {
    pub(super) fn open(root: &Path) -> io::Result<Self> {
        let root = root.canonicalize()?;
        let index = read_asset(&root, &root.join("index.html"))?
            .filter(|data| !data.is_empty())
            .ok_or_else(|| io::Error::other("web directory must contain a nonempty index.html"))?;
        Ok(Self { root, index })
    }

    pub(super) fn response(&self, path: &str) -> io::Result<Response<'_>> {
        let Some(relative) = path.strip_prefix('/') else {
            return Ok(Response::InvalidPath);
        };
        let trimmed = relative.strip_suffix('/').unwrap_or(relative);
        if path != "/"
            && (trimmed.is_empty()
                || !trimmed.split('/').all(|segment| {
                    !segment.is_empty()
                        && !matches!(segment, "." | "..")
                        && !segment.starts_with('.')
                        && segment.bytes().all(|byte| {
                            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
                        })
                }))
        {
            return Ok(Response::InvalidPath);
        }

        if matches!(trimmed, "" | "index.html" | "feeds" | "jobs")
            || trimmed.strip_prefix("feeds/").is_some_and(|id| {
                !id.is_empty()
                    && id
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            })
        {
            return Ok(Response::Index(&self.index));
        }

        let Some((filename, extension)) = trimmed.rsplit_once('.') else {
            return Ok(Response::Missing);
        };
        let Some(content_type) = content_type(extension) else {
            return Ok(Response::Missing);
        };
        if relative != trimmed {
            return Ok(Response::Missing);
        }
        let cache_control = if filename.strip_prefix("assets/").is_some_and(has_hash) {
            IMMUTABLE
        } else {
            REVALIDATE
        };
        Ok(match read_asset(&self.root, &self.root.join(relative))? {
            Some(data) => Response::Asset {
                data,
                content_type,
                cache_control,
            },
            None => Response::Missing,
        })
    }
}

fn has_hash(filename: &str) -> bool {
    if filename.contains('/') {
        return false;
    }
    filename
        .len()
        .checked_sub(9)
        .and_then(|offset| filename.get(offset..))
        .and_then(|suffix| suffix.strip_prefix('-'))
        .is_some_and(|hash| {
            hash.bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        })
}

fn read_asset(root: &Path, path: &Path) -> io::Result<Option<Vec<u8>>> {
    let path = match path.canonicalize() {
        Ok(path) => path,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !path.starts_with(root) || !path.metadata()?.is_file() {
        return Ok(None);
    }
    let mut data = Vec::new();
    File::open(path)?
        .take(MAX_ASSET_BYTES + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > MAX_ASSET_BYTES {
        return Err(io::Error::other("web asset exceeds the response limit"));
    }
    Ok(Some(data))
}

fn content_type(extension: &str) -> Option<&'static str> {
    match extension {
        "css" => Some("text/css; charset=utf-8"),
        "js" | "mjs" => Some("text/javascript; charset=utf-8"),
        "svg" => Some("image/svg+xml"),
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "ico" => Some("image/x-icon"),
        "woff2" => Some("font/woff2"),
        "woff" => Some("font/woff"),
        _ => None,
    }
}
