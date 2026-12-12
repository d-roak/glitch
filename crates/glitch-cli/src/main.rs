use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use glitch_collect::ticks::verify_archive;
use glitch_engine::catalog::{Coverage, STRATEGIES, Verdict};
use serde::Serialize;

mod imbalance_study;

#[derive(Parser)]
#[command(
    about = "Hyperliquid and Polymarket research tools",
    disable_help_subcommand = true
)]
struct Cli {
    #[command(subcommand)]
    command: OperatorCommand,
}

#[derive(Subcommand)]
enum OperatorCommand {
    Strategies,
    SummarizeTicks {
        #[arg(long)]
        capture: PathBuf,
    },
    QueueImbalance {
        #[arg(long)]
        plan: PathBuf,
        #[arg(long)]
        capture: PathBuf,
        #[arg(long)]
        registry: PathBuf,
        #[arg(long)]
        artifacts: PathBuf,
    },
    #[command(about = "Replay a BTC EMA/VWAP signal offline with order proposals disabled")]
    ReplayBtcEmaVwap {
        #[arg(long)]
        record: PathBuf,
        #[arg(long)]
        journal: PathBuf,
    },
}

#[derive(Serialize)]
struct StrategyRow {
    name: &'static str,
    interval: &'static str,
    coin: Option<&'static str>,
    coverage: &'static str,
    verdict: &'static str,
    study: Option<&'static str>,
}

fn write_strategies(mut output: impl Write) -> io::Result<()> {
    let rows: Vec<_> = STRATEGIES
        .iter()
        .map(|rule| {
            let (verdict, study) = match rule.verdict {
                Verdict::Rejected { study } => ("rejected", Some(study)),
                Verdict::Observing { study } => ("observing", Some(study)),
                Verdict::Unvalidated => ("unvalidated", None),
            };
            StrategyRow {
                name: rule.name,
                interval: rule.interval,
                coin: rule.coin,
                coverage: match rule.coverage {
                    Coverage::Series => "series",
                    Coverage::Latest => "latest",
                },
                verdict,
                study,
            }
        })
        .collect();
    serde_json::to_writer_pretty(&mut output, &rows)?;
    writeln!(output)
}

fn write_tick_summary(
    capture: &Path,
    mut output: impl Write,
) -> Result<(), Box<dyn std::error::Error>> {
    let report = verify_archive(capture)?;
    serde_json::to_writer_pretty(&mut output, &report)?;
    writeln!(output)?;
    Ok(())
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        OperatorCommand::Strategies => write_strategies(io::stdout().lock()).map_err(Into::into),
        OperatorCommand::SummarizeTicks { capture } => {
            write_tick_summary(&capture, io::stdout().lock())
        }
        OperatorCommand::QueueImbalance {
            plan,
            capture,
            registry,
            artifacts,
        } => imbalance_study::command(&plan, &capture, &registry, &artifacts),
        OperatorCommand::ReplayBtcEmaVwap { record, journal } => {
            glitch_exec_hl::btc_replay::run(&record, &journal, io::stdout().lock())
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
