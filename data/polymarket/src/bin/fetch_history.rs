//! Fetch historical Polymarket data and write to JSONL files.
//!
//! Usage:
//!   fetch_history --condition-ids <id1,id2,...> \
//!                 --start <YYYY-MM-DD> \
//!                 --end   <YYYY-MM-DD> \
//!                 [--output <dir>]       (default: data/)
//!                 [--fidelity <minutes>] (default: 1)
//!                 [--trades]             (also fetch trade-level data)
//!
//! Outputs per condition ID:
//!   <output>/<condition_id>_candles.jsonl  — one Candle JSON object per line
//!   <output>/<condition_id>_trades.jsonl   — one HistoricalTrade JSON object per line (with --trades)

use std::fs;
use std::io::Write;
use std::path::PathBuf;

use chrono::{NaiveDate, TimeZone, Utc};
use tracing::info;

use glitch_data_polymarket::history::HistoryClient;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_target(false).init();

    let args: Vec<String> = std::env::args().collect();
    let opts = parse_args(&args);

    fs::create_dir_all(&opts.output_dir).expect("failed to create output directory");

    let client = HistoryClient::new();

    for condition_id in &opts.condition_ids {
        info!(condition_id = %condition_id, "fetching price history");

        match client
            .fetch_price_history(condition_id, opts.start, opts.end, opts.fidelity)
            .await
        {
            Ok(candles) => {
                let path = opts
                    .output_dir
                    .join(format!("{}_candles.jsonl", sanitize(condition_id)));
                write_jsonl(&path, &candles);
                info!(
                    condition_id = %condition_id,
                    candles = candles.len(),
                    path = %path.display(),
                    "wrote candles"
                );
            }
            Err(e) => {
                eprintln!("error fetching candles for {condition_id}: {e}");
            }
        }

        if opts.fetch_trades {
            info!(condition_id = %condition_id, "fetching trades");

            match client
                .fetch_trades(condition_id, None, opts.start, opts.end)
                .await
            {
                Ok(trades) => {
                    let path = opts
                        .output_dir
                        .join(format!("{}_trades.jsonl", sanitize(condition_id)));
                    write_jsonl(&path, &trades);
                    info!(
                        condition_id = %condition_id,
                        trades = trades.len(),
                        path = %path.display(),
                        "wrote trades"
                    );
                }
                Err(e) => {
                    eprintln!("error fetching trades for {condition_id}: {e}");
                }
            }
        }
    }
}

fn write_jsonl<T: serde::Serialize>(path: &PathBuf, items: &[T]) {
    let mut f = fs::File::create(path)
        .unwrap_or_else(|e| panic!("failed to create {}: {e}", path.display()));
    for item in items {
        let line = serde_json::to_string(item).expect("serialization failed");
        writeln!(f, "{}", line).expect("write failed");
    }
}

/// Replace characters unsafe for filenames.
fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

struct Opts {
    condition_ids: Vec<String>,
    start: chrono::DateTime<Utc>,
    end: chrono::DateTime<Utc>,
    output_dir: PathBuf,
    fidelity: u32,
    fetch_trades: bool,
}

fn parse_args(args: &[String]) -> Opts {
    let mut condition_ids: Vec<String> = Vec::new();
    let mut start_str: Option<String> = None;
    let mut end_str: Option<String> = None;
    let mut output_dir = PathBuf::from("data");
    let mut fidelity: u32 = 1;
    let mut fetch_trades = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--condition-ids" => {
                i += 1;
                condition_ids = args[i].split(',').map(|s| s.trim().to_string()).collect();
            }
            "--start" => {
                i += 1;
                start_str = Some(args[i].clone());
            }
            "--end" => {
                i += 1;
                end_str = Some(args[i].clone());
            }
            "--output" => {
                i += 1;
                output_dir = PathBuf::from(&args[i]);
            }
            "--fidelity" => {
                i += 1;
                fidelity = args[i].parse().expect("--fidelity must be a positive integer");
            }
            "--trades" => {
                fetch_trades = true;
            }
            other => {
                eprintln!("unknown argument: {other}");
                print_usage();
                std::process::exit(1);
            }
        }
        i += 1;
    }

    if condition_ids.is_empty() || start_str.is_none() || end_str.is_none() {
        eprintln!("missing required arguments");
        print_usage();
        std::process::exit(1);
    }

    let start = parse_date(&start_str.unwrap());
    let end = parse_date(&end_str.unwrap());

    Opts {
        condition_ids,
        start,
        end,
        output_dir,
        fidelity,
        fetch_trades,
    }
}

fn parse_date(s: &str) -> chrono::DateTime<Utc> {
    let nd = NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .unwrap_or_else(|_| panic!("invalid date: {s} (expected YYYY-MM-DD)"));
    Utc.from_utc_datetime(&nd.and_hms_opt(0, 0, 0).unwrap())
}

fn print_usage() {
    eprintln!(
        "Usage: fetch_history --condition-ids <id1,id2,...> --start <YYYY-MM-DD> --end <YYYY-MM-DD> [--output <dir>] [--fidelity <mins>] [--trades]"
    );
}
