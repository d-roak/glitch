use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use glitch_collect::{
    BudgetScope, Error as CollectError, FeedClient, FeedReply, FeedValidators, RequestBudget,
};
use reqwest::header::HeaderValue;
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use crate::{
    Result,
    custom_candles::{Connector, RestDefinition},
};

pub(crate) enum Mode {
    Public,
    Authorized(PathBuf),
}

const INPUT_LIMIT: u64 = 16 * 1024;
const FIXTURE_LIMIT: u64 = 512 * 1024;
#[cfg(unix)]
const AUTH_LIMIT: u64 = 8 * 1024;

pub(crate) fn run(input: impl Read, mode: &Mode) -> Result<Value> {
    sample(&parse_definition(input)?, mode, read_binding, request)
}

pub(crate) fn run_fixture(input: impl Read, path: &Path) -> Result<Value> {
    let input = parse_definition(input)?;
    fixture(&input, || Ok(File::open(path)?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureRequest {
    definition: RestDefinition,
    wire_json: String,
}

pub(crate) fn http_fixture(body: &[u8]) -> std::result::Result<Value, &'static str> {
    let request: FixtureRequest =
        serde_json::from_slice(body).map_err(|_| "expected definition and wire_json")?;
    fixture(&request.definition, || Ok(request.wire_json.as_bytes()))
        .map_err(|_| "invalid REST definition or sample candle")
}

fn fixture<R: Read>(input: &RestDefinition, response: impl FnOnce() -> Result<R>) -> Result<Value> {
    let rows = input.sample(|_, _| {
        let mut bytes = Vec::new();
        response()?
            .take(FIXTURE_LIMIT + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > FIXTURE_LIMIT {
            return Err("REST fixture exceeds 512 KiB".into());
        }
        Ok(bytes)
    })?;
    Ok(json!({"mock": true, "rows": rows}))
}

pub(crate) fn collect_public(input: impl Read, candles: usize) -> Result<Value> {
    let input = parse_definition(input)?;
    let mut client = None;
    let mut budget = RequestBudget::new(crate::custom_candles::REST_MAX_PAGES)?;
    let mut scope = budget.scope();
    collect(&input, candles, |url| {
        let client = match &mut client {
            Some(client) => client,
            empty => empty.insert(new_client()?),
        };
        request_with(client, url, &mut scope, None)
    })
}

fn collect(
    input: &RestDefinition,
    candles: usize,
    fetch: impl FnMut(&Url) -> Result<Vec<u8>>,
) -> Result<Value> {
    let rows = input.public_window(candles, fetch)?;
    Ok(json!({"rows": rows}))
}

fn parse_definition(input: impl Read) -> Result<RestDefinition> {
    let mut bytes = Vec::new();
    input.take(INPUT_LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > INPUT_LIMIT {
        return Err("feed definition exceeds 16 KiB".into());
    }
    serde_json::from_slice(&bytes).map_err(|_| "invalid connector parameters".into())
}

fn sample(
    input: &RestDefinition,
    mode: &Mode,
    read: impl FnOnce(&Path) -> Result<String>,
    fetch: impl FnOnce(&Url, Option<HeaderValue>) -> Result<Vec<u8>>,
) -> Result<Value> {
    let mut token = None;
    let rows = input.sample(|url, reference| {
        let authorization = match (mode, reference) {
            (Mode::Public, None) => None,
            (Mode::Public, Some(_)) => return Err("public mode refuses auth references".into()),
            (Mode::Authorized(_), None) => {
                return Err("auth mode requires an auth reference".into());
            }
            (Mode::Authorized(path), Some(reference)) => {
                let binding = read(path)?;
                let secret = approved_token(&binding, reference, url)?;
                let mut header = HeaderValue::from_str(&format!("Bearer {secret}"))
                    .map_err(|_| "invalid REST auth token")?;
                header.set_sensitive(true);
                token = Some(secret.trim_end_matches('=').to_owned());
                Some(header)
            }
        };
        let body = fetch(url, authorization)?;
        if let Some(token) = &token
            && body
                .windows(token.len())
                .any(|part| part == token.as_bytes())
        {
            return Err("REST response contains the auth token".into());
        }
        Ok(body)
    })?;
    if let Some(token) = token
        && serde_json::to_string(&rows)?.contains(&token)
    {
        return Err("REST sample contains the auth token".into());
    }
    Ok(json!({"rows": rows}))
}

fn read_binding(path: &Path) -> Result<String> {
    read_private_file(path).map_err(|_| {
        "cannot read REST auth file (expected a regular 0600 UTF-8 file up to 8 KiB)".into()
    })
}

#[cfg(unix)]
fn read_private_file(path: &Path) -> std::io::Result<String> {
    use std::{fs::File, io, os::unix::fs::PermissionsExt};

    use rustix::fs::{Mode, OFlags, open};

    let file = File::from(open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::empty(),
    )?);
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.permissions().mode() & 0o7777 != 0o600 {
        return Err(io::Error::other("invalid REST auth file permissions"));
    }
    let mut contents = String::new();
    file.take(AUTH_LIMIT + 1).read_to_string(&mut contents)?;
    if contents.len() as u64 > AUTH_LIMIT {
        return Err(io::Error::other("auth file too large"));
    }
    Ok(contents)
}

#[cfg(not(unix))]
fn read_private_file(_: &Path) -> std::io::Result<String> {
    Err(std::io::Error::other("REST auth files require Unix"))
}

fn approved_token<'a>(binding: &'a str, reference: &str, url: &Url) -> Result<&'a str> {
    let url_key = format!("{reference}_URL");
    let mut target = None;
    let mut token = None;
    for line in binding.lines().filter(|line| !line.is_empty()) {
        let (name, value) = line.split_once('=').ok_or("invalid REST auth file")?;
        match name {
            name if name == url_key && target.is_none() => target = Some(value),
            name if name == reference && token.is_none() => token = Some(value),
            _ => return Err("invalid REST auth file".into()),
        }
    }
    if target != Some(url.as_str()) {
        return Err("REST request URL is not approved by the auth file".into());
    }
    token
        .filter(|token| {
            let core = token.trim_end_matches('=');
            core.len() >= 16
                && token.len() <= 2048
                && core.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric()
                        || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'+' | b'/')
                })
        })
        .ok_or_else(|| "invalid REST auth token".into())
}

fn request(url: &Url, authorization: Option<HeaderValue>) -> Result<Vec<u8>> {
    let mut budget = RequestBudget::new(1)?;
    request_with(&mut new_client()?, url, &mut budget.scope(), authorization)
}

fn new_client() -> Result<FeedClient> {
    FeedClient::new().map_err(|_| "cannot initialize guarded transport".into())
}

fn request_with(
    client: &mut FeedClient,
    url: &Url,
    scope: &mut BudgetScope<'_>,
    authorization: Option<HeaderValue>,
) -> Result<Vec<u8>> {
    let result = match authorization {
        Some(header) => client.get_authorized(url, scope, header),
        None => client.get(url, &FeedValidators::default(), scope),
    };
    match result {
        Ok(FeedReply::Updated(bytes, _)) => Ok(bytes),
        Err(CollectError::RateLimited) => Err("REST endpoint rate limited".into()),
        Err(CollectError::GeoBlocked) => {
            Err("REST endpoint blocked by geographic restriction".into())
        }
        Err(CollectError::ResponseTooLarge) => Err("REST response exceeds 512 KiB".into()),
        Err(CollectError::HttpStatus(code)) => Err(format!("REST endpoint HTTP {code}").into()),
        _ => Err("REST endpoint request failed or was refused".into()),
    }
}

#[cfg(test)]
#[path = "rest_endpoint_test.rs"]
mod tests;
