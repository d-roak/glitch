// Python's shared pacing schema uses fractional Unix seconds. Keep binary
// floating point confined to this clock and rate-limit protocol.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)]

use crate::Error;
use serde::{Deserialize, Serialize};
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{Read, Seek, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const WINDOW: f64 = 60.0;
const LIMIT: u64 = 240;
const SPACING: f64 = 0.1;

pub struct RequestBudget {
    max_requests: u16,
    requests: u16,
}

impl Default for RequestBudget {
    fn default() -> Self {
        Self {
            max_requests: 40,
            requests: 0,
        }
    }
}

impl RequestBudget {
    pub fn new(max_requests: u16) -> Result<Self, Error> {
        if !(1..=1000).contains(&max_requests) {
            return Err(Error::InvalidBudget);
        }
        Ok(Self {
            max_requests,
            requests: 0,
        })
    }

    pub fn requests(&self) -> u16 {
        self.requests
    }

    pub fn scope(&mut self) -> BudgetScope<'_> {
        BudgetScope {
            budgets: vec![self],
        }
    }
}

/// A request spends one attempt from every enclosing budget after admission.
pub struct BudgetScope<'a> {
    budgets: Vec<&'a mut RequestBudget>,
}

impl BudgetScope<'_> {
    pub fn nest<'a>(&'a mut self, budget: &'a mut RequestBudget) -> BudgetScope<'a> {
        let mut budgets: Vec<_> = self
            .budgets
            .iter_mut()
            .map(|parent| &mut **parent)
            .collect();
        budgets.push(budget);
        BudgetScope { budgets }
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PacingState {
    events: Vec<(f64, u64)>,
    cooldown_until: f64,
    last_time: f64,
}

impl PacingState {
    fn validate(&self) -> Result<(), Error> {
        let valid_time = |time: f64| time.is_finite() && time >= 0.0;
        if !valid_time(self.cooldown_until)
            || !valid_time(self.last_time)
            || self.events.iter().any(|&(time, weight)| {
                !valid_time(time) || time > self.last_time || !(1..=LIMIT).contains(&weight)
            })
            || !self.events.iter().map(|event| event.0).is_sorted()
        {
            return Err(Error::InvalidPacing);
        }
        Ok(())
    }

    fn wait(&self, now: f64, weight: u64, spacing: f64) -> f64 {
        let mut wait = (self.cooldown_until - now).max(0.0);
        if let Some(&(last, _)) = self.events.last() {
            wait = wait.max(last + spacing - now);
        }
        let mut total = self.events.iter().map(|event| event.1).sum::<u64>() + weight;
        for &(time, reserved) in &self.events {
            if total <= LIMIT {
                break;
            }
            wait = wait.max(time + WINDOW - now);
            total -= reserved;
        }
        wait
    }

    fn save(&self, file: &mut File) -> Result<(), Error> {
        let bytes = serde_json::to_vec(self)?;
        file.rewind()?;
        file.write_all(&bytes)?;
        file.set_len(bytes.len() as u64)?;
        file.sync_all()?;
        Ok(())
    }
}

pub(crate) struct Pacer {
    path: PathBuf,
    spacing: f64,
}

impl Pacer {
    pub(crate) fn shared() -> Result<Self, Error> {
        Self::shared_file("public-info-rate-limit.json")
    }

    pub(crate) fn shared_file(name: &str) -> Result<Self, Error> {
        let home = std::env::home_dir().ok_or(Error::MissingHome)?;
        Ok(Self {
            path: home.join(".cache/glitch").join(name),
            spacing: SPACING,
        })
    }

    pub(crate) fn coinbase() -> Result<Self, Error> {
        let name = "coinbase-rate-limit.json";
        let mut pacer = match std::env::var_os("GLITCH_COINBASE_PACING_DIR") {
            Some(directory) => Self {
                path: PathBuf::from(directory).join(name),
                spacing: SPACING,
            },
            None => Self::shared_file(name)?,
        };
        pacer.spacing = 1.0;
        Ok(pacer)
    }

    pub(crate) fn dex_screener() -> Result<Self, Error> {
        let home = std::env::home_dir().ok_or(Error::MissingHome)?;
        Ok(Self {
            path: home.join(".cache/glitch/dex-screener-rate-limit.json"),
            spacing: SPACING,
        })
    }

    #[cfg(test)]
    pub(crate) fn at(path: PathBuf) -> Self {
        Self {
            path,
            spacing: SPACING,
        }
    }

    fn locked_state(&self) -> Result<(File, PacingState, f64), Error> {
        let parent = self.path.parent().ok_or(Error::MissingHome)?;
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&self.path)?;
        // On Unix File::lock uses flock, interoperating with Python fcntl.flock.
        file.lock()?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let state = if bytes.is_empty() {
            PacingState::default()
        } else {
            let value = crate::wire::decode(&bytes)?;
            if !value.is_object() {
                return Err(Error::InvalidPacing);
            }
            serde_json::from_value(value)?
        };
        state.validate()?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| Error::InvalidPacing)?
            .as_secs_f64();
        if now < state.last_time {
            return Err(Error::InvalidPacing);
        }
        Ok((file, state, now))
    }

    pub(crate) fn admit(&self, weight: u64, scope: &mut BudgetScope<'_>) -> Result<(), Error> {
        self.admit_before(weight, scope, None)
    }

    pub(crate) fn admit_before(
        &self,
        weight: u64,
        scope: &mut BudgetScope<'_>,
        deadline: Option<Instant>,
    ) -> Result<(), Error> {
        if scope
            .budgets
            .iter()
            .any(|budget| budget.requests >= budget.max_requests)
        {
            return Err(Error::BudgetExhausted);
        }
        loop {
            let (mut file, mut state, now) = self.locked_state()?;
            if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                return Err(Error::AdmissionDeadline);
            }
            state.events.retain(|&(time, _)| now - time < WINDOW);
            state.last_time = now;
            let wait = state.wait(now, weight, self.spacing);
            if wait <= 0.0 {
                state.events.push((now, weight));
                state.save(&mut file)?;
                for budget in &mut scope.budgets {
                    budget.requests += 1;
                }
                return Ok(());
            }
            state.save(&mut file)?;
            drop(file);
            let wait = Duration::from_secs_f64(wait.min(WINDOW));
            if deadline.is_some_and(|deadline| Instant::now() + wait >= deadline) {
                return Err(Error::AdmissionDeadline);
            }
            std::thread::sleep(wait);
        }
    }

    pub(crate) fn cooldown(&self, retry_after: Option<&str>) -> Result<(), Error> {
        let (mut file, mut state, now) = self.locked_state()?;
        let minimum = 15.0;
        let delay = match retry_after {
            None => minimum,
            Some(header) => header
                .trim()
                .parse::<f64>()
                .ok()
                .or_else(|| {
                    let date = httpdate::parse_http_date(header).ok()?;
                    Some(date.duration_since(UNIX_EPOCH).ok()?.as_secs_f64() - now)
                })
                .filter(|seconds| seconds.is_finite() && (now + seconds).is_finite())
                .map_or(WINDOW, |seconds| seconds.max(minimum)),
        };
        state.cooldown_until = state.cooldown_until.max(now + delay);
        state.save(&mut file)
    }
}

#[cfg(test)]
#[path = "pacing_test.rs"]
mod tests;
