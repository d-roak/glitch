#![cfg(all(target_os = "linux", target_pointer_width = "64"))]

use std::io;
use std::os::unix::process::CommandExt;
use std::process::{Command, Output};

const fn instruction(code: u16, jf: u8, k: u32) -> libc::sock_filter {
    libc::sock_filter { code, jt: 0, jf, k }
}

fn block_network() -> io::Result<()> {
    // Load the syscall number, then kill the child on socket creation or connection.
    let kill = instruction(0x06, 0, libc::SECCOMP_RET_KILL_PROCESS);
    let mut instructions = [
        instruction(0x20, 0, 0),
        instruction(0x15, 1, libc::SYS_socket as u32),
        kill,
        instruction(0x15, 1, libc::SYS_socketpair as u32),
        kill,
        instruction(0x15, 1, libc::SYS_connect as u32),
        kill,
        instruction(0x15, 1, libc::SYS_bind as u32),
        kill,
        instruction(0x15, 1, libc::SYS_listen as u32),
        kill,
        instruction(0x06, 0, libc::SECCOMP_RET_ALLOW),
    ];
    let program = libc::sock_fprog {
        len: instructions.len() as u16,
        filter: instructions.as_mut_ptr(),
    };
    // SAFETY: the kernel copies the live filter, and both operations affect only this process.
    unsafe {
        if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0
            || libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &program) != 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

fn invoke(args: &[&str]) -> io::Result<Output> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_glitch"));
    command.env_clear().args(args);
    // SAFETY: the child hook only installs a kernel filter using stack data.
    unsafe { command.pre_exec(block_network) };
    command.output()
}

#[test]
fn root_and_every_command_help_succeed_with_network_blocked() -> io::Result<()> {
    let root = invoke(&["--help"])?;
    assert_eq!(root.status.code(), Some(0));
    assert!(root.stderr.is_empty());
    let help = String::from_utf8_lossy(&root.stdout);
    let commands = help.split_once("Commands:\n").map(|(_, section)| section);
    let commands = commands.ok_or_else(|| io::Error::other("missing commands section"))?;
    let commands: Vec<_> = commands
        .lines()
        .take_while(|line| !line.trim().is_empty())
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert!(commands.contains(&"strategies"));
    for command in commands {
        let output = invoke(&[command, "--help"])?;
        assert_eq!(output.status.code(), Some(0), "{command}");
        assert!(output.stderr.is_empty());
        assert!(String::from_utf8_lossy(&output.stdout).contains("Usage:"));
    }
    Ok(())
}

#[test]
fn strategies_returns_json_with_fixed_catalog_metadata() -> Result<(), Box<dyn std::error::Error>> {
    let output = invoke(&["strategies"])?;
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout)?;
    assert_eq!(rows.len(), 21);
    assert!(rows.contains(&serde_json::json!({
        "name": "ema_vwap_3", "interval": "3m", "coin": "BTC", "coverage": "latest",
        "verdict": "unvalidated", "study": null,
    })));
    for row in &rows {
        let name = row["name"].as_str().ok_or("strategy name")?;
        let (verdict, study) = match name {
            "ema_vwap_3" => ("unvalidated", None),
            "breakout_168_48" => ("observing", Some("strategy-batch-001")),
            "connors_r2_hourly"
            | "alvarez_rsi5_hourly"
            | "bollinger_squeeze_hourly"
            | "btc_session_reversal"
            | "eth_session_reversal"
            | "reversal_15m" => ("rejected", Some("replication-001")),
            _ => ("rejected", Some("strategy-batch-001")),
        };
        assert_eq!(row["verdict"], verdict, "{name}");
        assert_eq!(row["study"], serde_json::json!(study), "{name}");
    }
    Ok(())
}

#[test]
fn invalid_arguments_exit_two_without_stdout() -> io::Result<()> {
    for args in [&["strategies", "--unknown"][..], &["unknown"][..], &[][..]] {
        let output = invoke(args)?;
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
    }
    Ok(())
}

fn replay_record(equity: &str, observed_ms: i64) -> serde_json::Value {
    // Committed #39 regression vector: the first nine bars end at midnight.
    let closes = std::iter::repeat_n(100, 479).chain([120, 110]);
    let candles: Vec<_> = (0_i64..)
        .zip(closes)
        .map(|(i, close)| {
            serde_json::json!({
                "start_ms": i * 180_000,
                "high": close.to_string(), "low": close.to_string(),
                "close": close.to_string(), "volume": "1"
            })
        })
        .collect();
    serde_json::json!({
        "market": "BTC", "decision_ms": 86_580_100,
        "snapshot": {
            "observed_ms": observed_ms, "positions": [], "open_orders": [],
            "available": "1000.00001", "equity": equity, "entry_limit": "110",
            "baseline": {"utc_day": 1, "opening_equity": "1000",
                         "net_transfers": "51", "transfers_through_ms": observed_ms}
        },
        "candles": candles
    })
}

fn replay(
    dir: &tempfile::TempDir,
    record: serde_json::Value,
) -> Result<Output, Box<dyn std::error::Error>> {
    let path = dir.path().join("record.json");
    let journal = dir.path().join("replay.sqlite3");
    std::fs::write(&path, serde_json::to_vec(&record)?)?;
    Ok(invoke(&[
        "replay-btc-ema-vwap",
        "--record",
        path.to_str().ok_or("record path")?,
        "--journal",
        journal.to_str().ok_or("journal path")?,
    ])?)
}

#[test]
fn recorded_crossing_plans_rounded_entry_and_conditional_reduce_only_triggers()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let output = replay(&dir, replay_record("1060", 86_580_050))?;
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(
        report,
        serde_json::json!({
            "mode": "dry_run", "network": "testnet", "live_eligible": false,
            "ema": "105.2", "utc_vwap": "110", "direction": "sell",
            "entry": {"side": "sell", "limit_price": "110", "quantity": "0.90909",
                      "reduce_only": false},
            "conditional_bracket": {"side": "buy", "reduce_only": true,
                                    "take_profit": "109.505", "stop_loss": "110.33"}
        })
    );
    Ok(())
}

#[test]
fn halts_durably_at_loss_boundary_and_on_stale_or_partial_input()
-> Result<(), Box<dyn std::error::Error>> {
    let mut partial = replay_record("1060", 86_580_050);
    let positions = partial
        .get_mut("snapshot")
        .and_then(|snapshot| snapshot.get_mut("positions"))
        .ok_or("missing fixture positions")?;
    *positions = serde_json::json!(["BTC"]);
    for (record, expected) in [
        (replay_record("1001", 86_580_050), "UTC-day loss limit"),
        (replay_record("1060", 86_570_000), "snapshot timestamp"),
        (partial, "account is not flat"),
    ] {
        let dir = tempfile::tempdir()?;
        for next in [record, replay_record("1060", 86_580_050)] {
            let output = replay(&dir, next)?;
            assert_eq!(output.status.code(), Some(1));
            assert!(output.stdout.is_empty());
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains(expected), "{stderr}");
        }
    }
    Ok(())
}

#[test]
fn rejects_missing_baseline_evidence_and_candle_gaps() -> Result<(), Box<dyn std::error::Error>> {
    let mut record = replay_record("1060", 86_580_050);
    let candles = record
        .get_mut("candles")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or("missing fixture candles")?;
    let last = candles.pop().ok_or("missing fixture candle")?;
    let output = replay(&tempfile::tempdir()?, record.clone())?;
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("latest completed"));

    record
        .get_mut("candles")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or("missing fixture candles")?
        .push(last);
    let transfers = record
        .get_mut("snapshot")
        .and_then(|snapshot| snapshot.get_mut("baseline"))
        .and_then(|baseline| baseline.get_mut("transfers_through_ms"))
        .ok_or("missing fixture baseline")?;
    *transfers = serde_json::json!(86_580_049);
    let output = replay(&tempfile::tempdir()?, record)?;
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("exactly the exchange snapshot"));
    Ok(())
}

#[test]
fn summarizes_a_finalized_failed_capture_offline() -> Result<(), Box<dyn std::error::Error>> {
    let capture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/failed-tick-capture"
    );
    let output = invoke(&["summarize-ticks", "--capture", capture])?;
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let summary: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/failed-tick-capture/summary.json"))?;
    for field in [
        "declaration_sha256",
        "records",
        "raw_bytes",
        "trade_events",
        "complete",
        "continuous_connection",
        "live_eligible",
    ] {
        assert_eq!(report.get(field), summary.get(field), "{field}");
    }
    assert!(
        report
            .get("summary_sha256")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|hash| hash.len() == 64)
    );
    Ok(())
}

#[test]
fn rejects_missing_capture_metadata_and_unknown_options() -> Result<(), Box<dyn std::error::Error>>
{
    let dir = tempfile::tempdir()?;
    let capture = dir.path().to_str().ok_or("capture path")?;
    let output = invoke(&["summarize-ticks", "--capture", capture])?;
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("capture I/O"));

    for args in [
        &["summarize-ticks"][..],
        &["summarize-ticks", "--capture", capture, "--unknown"][..],
    ] {
        let output = invoke(args)?;
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
    }
    Ok(())
}

#[test]
fn replay_rejects_replacing_the_opening_after_restart() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let record = replay_record("1060", 86_580_050);
    let first = replay(&dir, record.clone())?;
    assert_eq!(
        first.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let mut replacement = record;
    let opening = replacement
        .pointer_mut("/snapshot/baseline/opening_equity")
        .ok_or("missing opening")?;
    *opening = serde_json::json!("1001");
    let second = replay(&dir, replacement)?;
    assert_eq!(second.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&second.stderr).contains("immutable daily opening"));
    Ok(())
}
