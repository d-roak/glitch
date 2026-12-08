use glitch_canon::manifest::CodeManifest;
use serde::Serialize;

use crate::code_manifest::{Staleness, staleness};

const PRE_TWAP_REASON: &str = "archive predates the current settlement/delay regime";

const MIN_DAYS: u64 = 90;
const MIN_CLOSED: u64 = 30;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Badge {
    Exploratory,
    Prospective,
    Synthetic,
}

impl Badge {
    fn label(self) -> &'static str {
        match self {
            Self::Exploratory => "EXPLORATORY",
            Self::Prospective => "PROSPECTIVE",
            Self::Synthetic => "SYNTHETIC",
        }
    }
}

/// Evidence for each evaluated dataset. Unknown provenance must use
/// `Unverified`. A minimum receipt time is valid only when receipt times are
/// present for every evaluated record and at least one record was evaluated.
pub enum DatasetEvidence {
    Synthetic,
    Unverified,
    PreTwapArchive,
    Collected {
        collection_started_ms: u64,
        earliest_received_ms: Option<u64>,
    },
}

pub struct RunEvidence<'a> {
    pub declared_at_ms: u64,
    pub declared_classification: Option<&'a str>,
    pub declaration_code: &'a CodeManifest,
    pub run_code: &'a CodeManifest,
    pub datasets: &'a [DatasetEvidence],
    pub observation_days: u64,
    pub fully_accounted_closed: u64,
}

#[derive(Debug, Serialize)]
pub struct Evidence {
    badge: Badge,
    reason: &'static str,
    stale: bool,
    changed_paths: Vec<String>,
    insufficient: Option<Insufficient>,
    live_eligible: bool,
    consistent_return_demonstrated: bool,
}

#[derive(Debug, Serialize)]
struct Insufficient {
    days: u64,
    closed: u64,
}

impl Evidence {
    fn new(badge: Badge, reason: &'static str) -> Self {
        Self {
            badge,
            reason,
            stale: false,
            changed_paths: Vec::new(),
            insufficient: None,
            live_eligible: false,
            consistent_return_demonstrated: false,
        }
    }

    pub fn badge(&self) -> Badge {
        self.badge
    }

    pub fn reason(&self) -> &'static str {
        self.reason
    }

    pub fn changed_paths(&self) -> &[String] {
        &self.changed_paths
    }

    pub fn label(&self) -> String {
        let prefix = if self.stale { "STALE + " } else { "" };
        let badge = self.badge.label();
        match &self.insufficient {
            Some(Insufficient { days, closed }) => {
                format!(
                    "{prefix}{badge} (insufficient: {days}/{MIN_DAYS} days, {closed}/{MIN_CLOSED} closed)"
                )
            }
            None => format!("{prefix}{badge}"),
        }
    }
}

/// Classify against the frozen declaration, then overlay changes in the
/// current checkout. The caller supplies verified dataset provenance.
pub fn classify(run: &RunEvidence<'_>, current_code: &CodeManifest) -> Evidence {
    let exploratory = |reason| Evidence::new(Badge::Exploratory, reason);
    let mut evidence = if run
        .datasets
        .iter()
        .any(|source| matches!(source, DatasetEvidence::PreTwapArchive))
    {
        exploratory(PRE_TWAP_REASON)
    } else if run.datasets.is_empty() {
        exploratory("no evaluated datasets")
    } else if run
        .datasets
        .iter()
        .all(|source| matches!(source, DatasetEvidence::Synthetic))
    {
        Evidence::new(
            Badge::Synthetic,
            "synthetic inputs establish diagnostics only",
        )
    } else if run
        .declared_classification
        .is_some_and(|value| value.starts_with("exploratory"))
    {
        exploratory("study was declared exploratory")
    } else if run.run_code != run.declaration_code || run.run_code.files.is_empty() {
        exploratory("run code does not establish a match to the frozen declaration")
    } else if run.datasets.iter().all(|source| {
        matches!(
            source,
            DatasetEvidence::Collected {
                collection_started_ms,
                earliest_received_ms: Some(received),
            } if *collection_started_ms > run.declared_at_ms && *received >= *collection_started_ms
        )
    }) {
        let mut result = Evidence::new(
            Badge::Prospective,
            "collection and every evaluated receipt follow the declaration",
        );
        if run.observation_days < MIN_DAYS || run.fully_accounted_closed < MIN_CLOSED {
            result.insufficient = Some(Insufficient {
                days: run.observation_days,
                closed: run.fully_accounted_closed,
            });
        }
        result
    } else {
        exploratory(
            "post-declaration collection and receipt times are not established for every dataset",
        )
    };
    if let Staleness::Stale { changed } = staleness(run.run_code, current_code) {
        evidence.stale = true;
        evidence.changed_paths = changed;
    }
    evidence
}

/// Existing digest-only records have no receipt or file-level evidence.
pub(crate) fn unverified(stale: bool, synthetic: bool) -> Evidence {
    let mut result = if synthetic {
        Evidence::new(
            Badge::Synthetic,
            "synthetic inputs establish diagnostics only",
        )
    } else {
        Evidence::new(
            Badge::Exploratory,
            "verified collection and receipt times are unavailable",
        )
    };
    result.stale = stale;
    result
}

pub(crate) fn archive_unverified(stale: bool, pre_twap: bool) -> Evidence {
    let mut result = if pre_twap {
        Evidence::new(Badge::Exploratory, PRE_TWAP_REASON)
    } else {
        unverified(stale, false)
    };
    result.stale = stale;
    result
}
