use std::env;
use std::error::Error;
use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

use glitch_store::{Registry, Table};
use serde_json::json;

fn replay(study: &OsStr, data_root: &OsStr) -> Result<(), Box<dyn Error>> {
    let registry = Registry::open_rw(Path::new("legacy-replays.sqlite3"))?;
    let path = env::var_os("PATH").ok_or("PATH must contain uv and Python")?;
    let result = Command::new("uv")
        .env_clear()
        .env("PATH", path)
        .args([
            "--no-config",
            "--offline",
            "--no-python-downloads",
            "run",
            "--project",
            "legacy",
            "--locked",
            "--no-dev",
            "--",
            "python",
            "-I",
            "-S",
            "-B",
            "legacy/replay_shim.py",
        ])
        .arg(study)
        .arg("--offline")
        .arg("--data-root")
        .arg(data_root)
        .output();

    let matched = result.as_ref().is_ok_and(|output| output.status.success());
    let entry = result
        .as_ref()
        .ok()
        .filter(|_| matched)
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
    let event = json!({
        "kind": "legacy_replay",
        "study": study.to_string_lossy(),
        "result": if matched { "matched" } else { "failed" },
        "entry_point": entry,
        "live_eligible": false,
    });
    let time = i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
    let id = registry.append(Table::RunEvents, time, &event)?;
    let output = result?;
    if !matched {
        return Err(format!(
            "Replay failed (event {id}): {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    println!("Replay matched (event {id})");
    Ok(())
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os();
    args.next();
    if args.next().as_deref() == Some(OsStr::new("replay-legacy"))
        && let Some(study) = args.next()
    {
        match (args.next(), args.next(), args.next()) {
            (None, None, None) => return replay(&study, OsStr::new(".")),
            (Some(flag), Some(data_root), None) if flag == "--data-root" => {
                return replay(&study, &data_root);
            }
            _ => {}
        }
    }
    Err("Usage: glitch-lab replay-legacy STUDY [--data-root DIR] (from the repository root)".into())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
