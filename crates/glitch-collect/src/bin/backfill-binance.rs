use std::{
    path::Path,
    process::ExitCode,
    time::{SystemTime, UNIX_EPOCH},
};

use glitch_collect::{
    RequestBudget,
    binance::{Collector, Failure, Feed, Outcome, Unit, UsdM},
};

fn run() -> Result<bool, Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (feed, period, directory, spot) = match args.as_slice() {
        [flag, dataset, symbol, interval, period, directory] if flag == "--usd-m" => {
            let dataset = match dataset.as_str() {
                "klines" => UsdM::Klines,
                "markPriceKlines" => UsdM::MarkPriceKlines,
                _ => return Err("USD-M candle dataset must be klines or markPriceKlines".into()),
            };
            (Feed::usd_m(dataset, symbol, interval)?, period, directory, false)
        }
        [flag, dataset, symbol, period, directory] if flag == "--usd-m" && dataset == "fundingRate" => {
            (Feed::usd_m(UsdM::FundingRate, symbol, "")?, period, directory, false)
        }
        [symbol, interval, period, directory] if !symbol.starts_with('-') => {
            if period.len() != 7 {
                return Err("specify a UTC month as YYYY-MM".into());
            }
            (Feed::new(symbol, interval)?, period, directory, true)
        }
        _ => return Err(concat!(
            "usage: backfill-binance SYMBOL INTERVAL YYYY-MM OUTPUT_DIRECTORY\n",
            "       backfill-binance --usd-m klines|markPriceKlines SYMBOL INTERVAL PERIOD OUTPUT_DIRECTORY\n",
            "       backfill-binance --usd-m fundingRate SYMBOL PERIOD OUTPUT_DIRECTORY",
        ).into()),
    };
    let unit = Unit::new(feed, period)?;
    let now = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
    let units: Vec<_> = if unit.is_complete(now) {
        vec![unit]
    } else {
        unit.days(now).collect()
    };
    if units.is_empty() {
        return Err("the requested month has no completed UTC days".into());
    }
    let mut budget = RequestBudget::new(155)?;
    let mut scope = budget.scope();
    let mut collector = Collector::new()?;
    let mut tail = spot;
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
