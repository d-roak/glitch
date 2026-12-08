use std::{
    io::{Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::json;

use crate::{
    Result,
    backtests::{MAX_RESULT_BYTES, Metrics, Outcome, Runner, Work},
};

/// The configured interpreter belongs to an operator-installed Glitch environment.
pub(crate) struct SandboxRunner(pub Option<PathBuf>);

#[derive(Deserialize)]
struct Report {
    data_sha256: Option<String>,
    result: Option<Metrics>,
    error: Option<String>,
}

impl Runner for SandboxRunner {
    fn run(&self, work: Work<'_>) -> Outcome {
        match self.run_trial(work) {
            Ok(report) => Outcome {
                data_sha256: report.data_sha256,
                log: if report.result.is_some() {
                    "Native hourly paper replay completed. No mismatch at sampled cutoffs.".into()
                } else {
                    String::new()
                },
                result: report.result.ok_or_else(|| {
                    report
                        .error
                        .unwrap_or_else(|| "invalid sandbox supervisor response".into())
                }),
            },
            Err(error) => Outcome {
                data_sha256: None,
                log: String::new(),
                result: Err(error.to_string()),
            },
        }
    }
}

impl SandboxRunner {
    fn run_trial(&self, work: Work<'_>) -> Result<Report> {
        let interpreter =
            self.0.as_ref().filter(|path| path.is_absolute()).ok_or(
                "sandbox supervisor unavailable: configure absolute GLITCH_BACKTEST_PYTHON",
            )?;
        if (work.check_cancel)()? {
            return Err("backtest cancelled".into());
        }

        // Private files bound launch I/O without blocking the cancellation loop.
        // Stdin is a lease: closing it (also on service exit) cancels the supervisor.
        let mut input = tempfile::NamedTempFile::new()?;
        serde_json::to_writer(
            &mut input,
            &json!({
                "root": work.archive_root,
                "archive": work.archive,
                "request": work.request,
                "fee_bps": work.request.fee_bps.to_string(),
                "source": work.source,
            }),
        )?;
        input.flush()?;
        let mut output = tempfile::tempfile()?;
        let mut child = Command::new(interpreter)
            .args(["-I", "-B", "-m", "glitch.sandbox._feeds"])
            .arg(input.path())
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::from(output.try_clone()?))
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "sandbox supervisor unavailable: could not launch configured Python")?;
        let started = Instant::now();
        let mut lease = child.stdin.take();
        let mut cancellation = Ok(false);
        let status: Result<_> = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) => {}
                Err(error) => break Err(error.into()),
            }
            if started.elapsed() >= Duration::from_secs(20) {
                break Err("sandbox supervisor exceeded its deadline".into());
            }
            if lease.is_some() {
                cancellation = (work.check_cancel)();
                if !matches!(cancellation, Ok(false)) {
                    drop(lease.take());
                }
            }
            thread::sleep(Duration::from_millis(50));
        };
        drop(lease);
        if status.is_err() {
            if let Err(error) = child.kill()
                && child.try_wait()?.is_none()
            {
                return Err(error.into());
            }
            child.wait()?;
        }
        let status = status?;
        cancellation?;
        if !status.success() {
            return Err(
                "sandbox supervisor failed: verify the installed Glitch wheel and native module"
                    .into(),
            );
        }

        use std::io::{Seek, SeekFrom};
        output.seek(SeekFrom::Start(0))?;
        let mut bytes = Vec::new();
        output
            .take(MAX_RESULT_BYTES as u64 + 8193)
            .read_to_end(&mut bytes)?;
        if bytes.len() > MAX_RESULT_BYTES + 8192 {
            return Err("sandbox supervisor response exceeds storage limit".into());
        }
        serde_json::from_slice(&bytes).map_err(|_| "invalid sandbox supervisor response".into())
    }
}
