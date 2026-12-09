//! Verified UTC opening equity for the native Hyperliquid account.
mod files;

use std::{error::Error, ffi::OsStr, fs::File, path::PathBuf, thread};

use glitch_journal::{Journal, Market};
use glitch_num::Dec;
use glitch_risk::account::{
    AccountSnapshot, Binding, DailyBaseline, Network, Venue, check_bounded,
};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use time::{OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339};

pub type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
type Post<'a> = dyn Fn(Network, &Value) -> Result<Value> + Sync + 'a;
const DAY_MS: i64 = 86_400_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unverified {
    MissingMidnight,
    UnaccountedLedger,
}

impl Unverified {
    pub fn reason(self) -> &'static str {
        match self {
            Self::MissingMidnight => "missing_midnight",
            Self::UnaccountedLedger => "unaccounted_ledger",
        }
    }
}

pub struct BaselineStore {
    seed_path: PathBuf,
}

impl BaselineStore {
    pub fn new(seed_path: PathBuf) -> Self {
        Self { seed_path }
    }

    /// Apply to a validated account snapshot. A bound account journal enables
    /// checkpointing and rollover. Without it this operation is read-only.
    /// The history reader must return complete, strictly decoded JSON responses
    /// and propagate transport errors. Rollover calls it concurrently.
    pub fn apply(
        &self,
        snapshot: &mut AccountSnapshot,
        journal: Option<&mut Journal>,
        post: impl Fn(Network, &Value) -> Result<Value> + Sync,
    ) -> Result<Option<Unverified>> {
        snapshot.daily_pnl = None;
        snapshot.opening_equity = None;
        if snapshot.venue != Venue::Default {
            return Err("the baseline file format binds only the native default venue".into());
        }
        let binding = &snapshot.binding;
        let equity = check_bounded(snapshot.equity, "equity", true)?;
        let at_ms = snapshot.clock.exchange_ms;
        let at = OffsetDateTime::from_unix_timestamp_nanos(i128::from(at_ms) * 1_000_000)?;
        let day = at.date().to_string();

        let mut can_checkpoint = false;
        if let Some(journal) = journal.as_ref() {
            if journal.binding().market() != Market::Hyperliquid
                || journal.binding().network() != network_name(binding.network())
                || journal.binding().account() != binding.address()
            {
                return Err("baseline journal account/network binding mismatch".into());
            }
            can_checkpoint = snapshot.positions.is_empty()
                && snapshot.orders.is_empty()
                && journal.unresolved()?.is_empty();
        }
        let (parent, name) = files::parent(&self.seed_path)?;
        let mut archive_name = name.to_os_string();
        archive_name.push(".days");
        let archive = files::archive(&parent, &archive_name, journal.is_some())?;
        let day_filename = format!("{day}.json");
        let day_file = OsStr::new(&day_filename);
        let seed = files::read::<Record>(&parent, name)?
            .map(|record| record.validate(binding, at, None))
            .transpose()?;
        let archived = if let Some(directory) = &archive {
            files::read::<Record>(directory, day_file)?
                .map(|record| record.validate(binding, at, Some(&day)))
                .transpose()?
        } else {
            None
        };
        let checkpoint_file = OsStr::new("checkpoint.json");
        let checkpoint = match (&archive, journal.is_some()) {
            (Some(directory), true) => files::read::<Checkpoint>(directory, checkpoint_file)?
                .map(|checkpoint| checkpoint.validate(binding, at))
                .transpose()?,
            _ => None,
        };
        if let Some((stamp, saved)) = checkpoint
            && can_checkpoint
            && stamp == at
            && !saved.compare(&equity).is_eq()
        {
            return Err("checkpoint has the same timestamp with different equity".into());
        }
        let baseline = choose(seed.filter(|seed| seed.day == day), archived)?;
        let history = History {
            binding,
            at_ms,
            post: &post,
        };
        let mut renewed = None;
        let outcome = if let Some(saved) = baseline {
            if saved.through < at
                && !history.empty("userNonFundingLedgerUpdates", ms(saved.through)? + 1)?
            {
                Err(Unverified::UnaccountedLedger)
            } else {
                Ok((saved.opening, saved.transfers))
            }
        } else if let Some((start, saved)) = checkpoint
            && can_checkpoint
            && start.date() < at.date()
            && saved.compare(&equity).is_eq()
        {
            match history.renew(ms(start)?)? {
                Some(reason) => Err(reason),
                None => {
                    let text = equity.to_canonical_string();
                    let through = at.format(&Rfc3339)?;
                    renewed = Some(Record {
                        network: network_name(binding.network()).into(),
                        account_address: binding.address().into(),
                        day,
                        opening_equity: text.clone(),
                        net_transfers: "0".into(),
                        transfers_through: through.clone(),
                        proof: Some(Proof {
                            kind: "flat_interval_v1".into(),
                            start: start.format(&Rfc3339)?,
                            end: through,
                            equity: text,
                        }),
                    });
                    Ok((equity, Dec::parse("0")?))
                }
            }
        } else {
            Err(Unverified::MissingMidnight)
        };
        if let Ok((opening, _)) = outcome
            && let Some(journal) = journal
        {
            journal.pin_daily_opening(snapshot.venue.dex(), at_ms.div_euclid(DAY_MS), opening)?;
        }
        if let Some(directory) = archive.as_ref() {
            if let Some(record) = renewed {
                persist_opening(directory, day_file, &record)?;
            }
            if can_checkpoint && checkpoint.is_none_or(|(stamp, _)| stamp != at) {
                files::write(
                    directory,
                    checkpoint_file,
                    &Checkpoint {
                        network: network_name(binding.network()).into(),
                        account_address: binding.address().into(),
                        at: at.format(&Rfc3339)?,
                        equity: equity.to_canonical_string(),
                    },
                    false,
                )?;
            }
        }
        match outcome {
            Ok((opening_equity, net_transfers)) => {
                snapshot.apply_daily_baseline(&DailyBaseline {
                    binding: snapshot.binding.clone(),
                    venue: snapshot.venue,
                    utc_day: at_ms.div_euclid(DAY_MS),
                    opening_equity,
                    net_transfers,
                    transfers_through_ms: at_ms,
                })?;
                Ok(None)
            }
            Err(reason) => Ok(Some(reason)),
        }
    }
}

struct History<'a> {
    binding: &'a Binding,
    at_ms: i64,
    post: &'a Post<'a>,
}

impl History<'_> {
    fn empty(&self, kind: &str, start_ms: i64) -> Result<bool> {
        if start_ms > self.at_ms {
            return Ok(true);
        }
        let mut request = json!({
            "type": kind, "user": self.binding.address(), "startTime": start_ms, "endTime": self.at_ms
        });
        if kind == "userFillsByTime" {
            request
                .as_object_mut()
                .ok_or("invalid history request")?
                .insert("aggregateByTime".into(), json!(false));
        }
        Ok((self.post)(self.binding.network(), &request)?
            .as_array()
            .is_some_and(Vec::is_empty))
    }

    fn renew(&self, since: i64) -> Result<Option<Unverified>> {
        thread::scope(|scope| {
            let ledger = scope.spawn(|| self.empty("userNonFundingLedgerUpdates", since));
            let fills = scope.spawn(|| self.empty("userFillsByTime", since));
            let funding = self.empty("userFunding", since);
            let ledger = ledger.join();
            let fills = fills.join();
            let ledger = ledger.map_err(|_| "ledger history reader panicked")??;
            let fills = fills.map_err(|_| "fill history reader panicked")??;
            let funding = funding?;
            Ok(if !ledger {
                Some(Unverified::UnaccountedLedger)
            } else if !fills || !funding {
                Some(Unverified::MissingMidnight)
            } else {
                None
            })
        })
    }
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Record {
    network: String,
    account_address: String,
    day: String,
    opening_equity: String,
    net_transfers: String,
    transfers_through: String,
    #[serde(
        default,
        deserialize_with = "present_proof",
        skip_serializing_if = "Option::is_none"
    )]
    proof: Option<Proof>,
}

fn present_proof<'de, D: Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<Proof>, D::Error> {
    Proof::deserialize(input).map(Some)
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Proof {
    kind: String,
    start: String,
    end: String,
    equity: String,
}

struct Validated {
    day: String,
    opening: Dec,
    transfers: Dec,
    through: OffsetDateTime,
}

impl Record {
    fn validate(
        self,
        binding: &Binding,
        at: OffsetDateTime,
        archive_day: Option<&str>,
    ) -> Result<Validated> {
        check_binding(&self.network, &self.account_address, binding)?;
        let through = timestamp(&self.transfers_through)?;
        if through.date().to_string() != self.day || through > at {
            return Err("baseline transfer coverage has the wrong day or is in the future".into());
        }
        let opening = check_bounded(Dec::parse(&self.opening_equity)?, "opening equity", true)?;
        let transfers = check_bounded(Dec::parse(&self.net_transfers)?, "net transfers", false)?;
        match (archive_day, self.proof) {
            (None, None) => {}
            (Some(day), Some(proof))
                if day == self.day
                    && proof.kind == "flat_interval_v1"
                    && timestamp(&proof.start)?.date() < through.date()
                    && timestamp(&proof.end)? == through
                    && check_bounded(Dec::parse(&proof.equity)?, "proof equity", true)?
                        .compare(&opening)
                        .is_eq()
                    && transfers.compare(&Dec::parse("0")?).is_eq() => {}
            _ => return Err("invalid baseline record or immutable flat interval proof".into()),
        }
        Ok(Validated {
            day: self.day,
            opening,
            transfers,
            through,
        })
    }
}

fn choose(seed: Option<Validated>, archived: Option<Validated>) -> Result<Option<Validated>> {
    match (seed, archived) {
        (Some(seed), Some(archived)) => {
            if !seed.opening.compare(&archived.opening).is_eq() {
                return Err("manual seed conflicts with the immutable daily opening".into());
            }
            Ok(Some(if seed.through >= archived.through {
                seed
            } else {
                archived
            }))
        }
        (seed, archived) => Ok(seed.or(archived)),
    }
}

fn persist_opening(directory: &File, file: &OsStr, record: &Record) -> Result<()> {
    if !files::write(directory, file, record, true)?
        && files::read::<Record>(directory, file)?.as_ref() != Some(record)
    {
        return Err("conflicting immutable daily baseline".into());
    }
    Ok(())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    network: String,
    account_address: String,
    at: String,
    equity: String,
}

impl Checkpoint {
    fn validate(self, binding: &Binding, at: OffsetDateTime) -> Result<(OffsetDateTime, Dec)> {
        check_binding(&self.network, &self.account_address, binding)?;
        let stamp = timestamp(&self.at)?;
        if stamp > at {
            return Err("checkpoint is newer than the account snapshot".into());
        }
        Ok((
            stamp,
            check_bounded(Dec::parse(&self.equity)?, "checkpoint equity", true)?,
        ))
    }
}

fn check_binding(network: &str, address: &str, binding: &Binding) -> Result<()> {
    if network != network_name(binding.network()) || address != binding.address() {
        return Err("baseline account/network binding mismatch".into());
    }
    Ok(())
}

fn network_name(network: Network) -> &'static str {
    match network {
        Network::Mainnet => "mainnet",
        Network::Testnet => "testnet",
    }
}

fn timestamp(text: &str) -> Result<OffsetDateTime> {
    Ok(OffsetDateTime::parse(text, &Rfc3339)?.to_offset(UtcOffset::UTC))
}

fn ms(timestamp: OffsetDateTime) -> Result<i64> {
    Ok(timestamp
        .unix_timestamp_nanos()
        .div_euclid(1_000_000)
        .try_into()?)
}
