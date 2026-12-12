use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use glitch_canon::{Strict, sha256_reader};
use serde::{Deserialize, Serialize};
use serde_json::{Value, value::RawValue};

use crate::splitter::{Fold, NamedSplitter, SplitWindow, Splitter};
use crate::{DatasetRecord, Outcome, StudyError};

const MAX_OUTPUT: u64 = 1024 * 1024;
const TIME_LIMIT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerSplitter {
    #[serde(rename = "chronological_3_1_1_v1")]
    Chronological311V1,
    BlocksIndexV1,
}

impl From<WorkerSplitter> for NamedSplitter {
    fn from(splitter: WorkerSplitter) -> Self {
        match splitter {
            WorkerSplitter::Chronological311V1 => Self::Chronological311V1,
            WorkerSplitter::BlocksIndexV1 => Self::BlocksIndexV1,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerCell {
    pub id: String,
    pub datasets: Vec<DatasetRecord>,
    pub splitter: WorkerSplitter,
    pub config: Value,
}

#[derive(Serialize)]
struct Request<'a> {
    version: u32,
    cell: &'a WorkerCell,
    seed: &'a str,
    inputs: Vec<Input<'a>>,
}

#[derive(Serialize)]
struct Input<'a> {
    dataset_id: &'a str,
    rows: Vec<Box<RawValue>>,
    folds: Vec<Fold>,
}

pub(crate) struct Worker {
    executable: PathBuf,
    digest: String,
}

impl Worker {
    pub(crate) fn open(path: &Path) -> Result<(Self, String), StudyError> {
        let executable = fs::canonicalize(path)?;
        if !fs::metadata(&executable)?.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a regular worker executable",
            )
            .into());
        }
        let (digest, _) = sha256_reader(File::open(&executable)?)?;
        Ok((
            Self {
                executable,
                digest: digest.clone(),
            },
            digest,
        ))
    }

    pub(crate) fn evaluate(
        &self,
        cell: &WorkerCell,
        data: Vec<Vec<u8>>,
        seed: &str,
    ) -> Result<Outcome, StudyError> {
        let splitter = NamedSplitter::from(cell.splitter);
        let mut inputs = Vec::with_capacity(data.len());
        for (record, bytes) in cell.datasets.iter().zip(data) {
            let dataset_id = record.id();
            let Ok(rows) = Strict::decode::<Vec<Box<RawValue>>>(&bytes) else {
                return Ok(Outcome::Untestable {
                    reason: format!("{dataset_id}: expected a JSON array of rows"),
                });
            };
            if rows.len() < 5 {
                return Ok(Outcome::Untestable {
                    reason: format!("{dataset_id}: splitting requires at least five rows"),
                });
            }
            let plan = match splitter.folds(
                SplitWindow {
                    rows: rows.len(),
                    bars_per_hour: None,
                },
                None,
            ) {
                Ok(plan) => plan,
                Err(error) => return Ok(error.into()),
            };
            inputs.push(Input {
                dataset_id,
                rows,
                folds: plan.folds,
            });
        }
        self.run(&Request {
            version: 1,
            cell,
            seed,
            inputs,
        })
    }

    fn run(&self, request: &Request<'_>) -> Result<Outcome, StudyError> {
        let mut input = tempfile::tempfile()?;
        serde_json::to_writer(&mut input, request)?;
        input.write_all(b"\n")?;
        input.rewind()?;
        let mut output = tempfile::tempfile()?;
        if sha256_reader(File::open(&self.executable)?)?.0 != self.digest {
            return Err(StudyError::EvaluatorMismatch);
        }
        let mut child = Command::new(&self.executable)
            .env_clear()
            .stdin(input)
            .stdout(output.try_clone()?)
            .stderr(Stdio::null())
            .spawn()?;
        let started = Instant::now();
        let status = loop {
            let size = output.metadata().map(|metadata| metadata.len());
            if started.elapsed() >= TIME_LIMIT || !matches!(&size, Ok(size) if *size <= MAX_OUTPUT)
            {
                child.kill().or_else(|error| {
                    if child.try_wait()?.is_some() {
                        Ok(())
                    } else {
                        Err(error)
                    }
                })?;
                child.wait()?;
                size?;
                return Err(StudyError::WorkerLimit);
            }
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => thread::sleep(Duration::from_millis(10)),
                Err(error) => {
                    child.kill()?;
                    child.wait()?;
                    return Err(error.into());
                }
            }
        };
        if !status.success() {
            return Err(StudyError::WorkerExit(status));
        }
        output.rewind()?;
        let mut bytes = Vec::new();
        output.take(MAX_OUTPUT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_OUTPUT {
            return Err(StudyError::WorkerLimit);
        }
        Ok(Strict::decode(&bytes)?)
    }
}
