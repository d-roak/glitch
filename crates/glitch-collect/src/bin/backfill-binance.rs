use std::{
    path::Path,
    process::ExitCode,
    time::{SystemTime, UNIX_EPOCH},
};

use glitch_collect::{
    RequestBudget,
    binance::{Collector, Failure, Feed, Outcome, Unit},
};

fn run() -> Result<bool, Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [symbol, interval, month, directory] = args.as_slice() else {
        return Err("usage: backfill-binance SYMBOL INTERVAL YYYY-MM OUTPUT_DIRECTORY".into());
    };
    if month.len() != 7 {
        return Err("specify a UTC month as YYYY-MM".into());
    }
    let month = Unit::new(Feed::new(symbol, interval)?, month)?;
    let now = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
    let units: Vec<_> = if month.is_complete(now) {
        vec![month]
    } else {
        month.days(now).collect()
    };
    if units.is_empty() {
        return Err("the requested month has no completed UTC days".into());
    }
    let mut budget = RequestBudget::new(155)?;
    let mut scope = budget.scope();
    let mut collector = Collector::new()?;
    let mut tail = true;
    let mut success = true;
    for unit in units {
        match collector.collect(&unit, Path::new(directory), tail, &mut scope) {
            Ok(outcome) => {
                if matches!(outcome, Outcome::Archived(_) | Outcome::CachedArchive) {
                    tail = false;
                }
                println!("{} {}", unit.period(), serde_json::to_string(&outcome)?);
            }
            Err(error) => {
                success = false;
                if let Failure::Quarantine(reason) = &error {
                    eprintln!("{} {}", unit.period(), serde_json::to_string(reason)?);
                } else {
                    eprintln!("{} {error}", unit.period());
                }
                if error.stops_run() {
                    break;
                }
                tail = false;
            }
        }
    }
    Ok(success)
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
