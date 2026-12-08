use std::{ffi::OsStr, fs, path::Path};

use super::Leaderboard;
use crate::study::StudyDeclaration;

pub const USAGE: &str = "glitch-lab leaderboard DECLARATION REGISTRY SCORES [--sort metric [--top K]] [--format markdown|html|json]";

pub fn run(args: &[impl AsRef<OsStr>]) -> Result<String, Box<dyn std::error::Error>> {
    let args: Vec<_> = args.iter().map(AsRef::as_ref).collect();
    if matches!(args.as_slice(), [flag] if *flag == "--help" || *flag == "-h") {
        return Ok(format!("Usage: {USAGE}"));
    }
    let [declaration, registry, scores, options @ ..] = args.as_slice() else {
        return Err(format!("Usage: {USAGE}").into());
    };
    let mut sorted = false;
    let mut top = None;
    let mut format = None;
    let (pairs, remainder) = options.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(format!("Usage: {USAGE}").into());
    }
    for [flag, value] in pairs {
        match (flag.to_str(), value.to_str()) {
            (Some("--sort"), Some("metric")) if !sorted => sorted = true,
            (Some("--top"), Some(k)) if top.is_none() => top = Some(k.parse::<usize>()?),
            (Some("--format"), Some(value @ ("markdown" | "html" | "json")))
                if format.is_none() =>
            {
                format = Some(value);
            }
            _ => return Err(format!("Usage: {USAGE}").into()),
        }
    }
    if top.is_some() && !sorted {
        return Err("--top requires --sort metric".into());
    }
    let study = StudyDeclaration::from_toml(&fs::read_to_string(declaration)?)?;
    let board = Leaderboard::read(&study, Path::new(registry), &fs::read(scores)?)?;
    if sorted {
        let board = board.sort_metric()?;
        let board = match top {
            Some(k) => board.top(k),
            None => board,
        };
        return Ok(match format {
            Some("json") => serde_json::to_string(&board)?,
            Some("html") => board.html(),
            _ => board.markdown(),
        });
    }
    Ok(match format {
        Some("json") => serde_json::to_string(&board)?,
        Some("html") => board.html(),
        _ => board.markdown(),
    })
}
