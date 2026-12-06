#![allow(clippy::unwrap_used)]

use glitch_journal::{Binding, Error, Journal, Market};
use proptest::prelude::*;
use tempfile::tempdir;

fn release(journal: &mut Journal, reviewed_halt: &str, audit_reason: &str) -> Result<(), Error> {
    journal
        .confirm_halt_release(reviewed_halt, audit_reason)?
        .release_halt()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn mismatched_review_preserves_the_active_halt(active in any::<u32>(), reviewed in any::<u32>()) {
        let active = format!("active stop {active}");
        let wrong = format!("previous stop {reviewed}");
        let root = tempdir().unwrap();
        let path = root.path().join("journal.sqlite3");
        let binding = Binding::new(Market::Hyperliquid, "testnet", "synthetic account").unwrap();
        let mut journal = Journal::open(&path, &binding).unwrap();
        journal.halt(&active).unwrap();

        let attempt = release(&mut journal, &wrong, "operator reviewed");
        drop(journal);

        let mut journal = Journal::open(&path, &binding).unwrap();
        let retained = journal.halt_reason().unwrap();
        prop_assert_eq!(retained.as_deref(), Some(active.as_str()));
        prop_assert!(attempt.is_err());
        release(&mut journal, &active, "operator reviewed").unwrap();
        prop_assert_eq!(journal.halt_reason().unwrap(), None);
    }
}
