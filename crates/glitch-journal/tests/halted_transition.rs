#![allow(clippy::unwrap_used)]

use glitch_journal::{
    Binding, Error, Intent, Journal, Market, Observation, Outcome, Side, State, VenueStatus,
};
use glitch_num::Dec;
use proptest::prelude::*;
use tempfile::tempdir;

fn record(journal: &mut Journal, intent: &Intent) -> Result<(), Error> {
    let _permit = journal.record_intent(intent)?;
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn halted_journal_preserves_pending_history(
        suffix in any::<u32>(),
        price in 1u32..100_000,
        outcome in prop_oneof![Just(Outcome::Accepted), Just(Outcome::Rejected), Just(Outcome::Unknown)],
        status in prop_oneof![
            Just(VenueStatus::Open),
            Just(VenueStatus::Filled),
            Just(VenueStatus::Canceled),
            Just(VenueStatus::Rejected),
        ],
    ) {
        let root = tempdir().unwrap();
        let binding = Binding::new(Market::Hyperliquid, "testnet", "synthetic account").unwrap();
        let id = format!("client-{suffix}");
        let price = Dec::parse(&price.to_string()).unwrap();
        let quantity = Dec::parse("0.1").unwrap();
        let intent = Intent::new(&id, "BTC", Side::Buy, price, quantity, false).unwrap();
        let mut results = Vec::new();

        for reconcile in [false, true] {
            let path = root.path().join(if reconcile { "reconcile.sqlite3" } else { "mark.sqlite3" });
            let mut journal = Journal::open(&path, &binding).unwrap();
            record(&mut journal, &intent).unwrap();
            journal.halt("operator reviewing venue mismatch").unwrap();
            drop(journal);

            let mut journal = Journal::open(&path, &binding).unwrap();
            let attempt = if reconcile {
                journal.reconcile(&id, Observation::new(binding.clone(), intent.clone(), status))
            } else {
                journal.mark(&id, outcome)
            };
            drop(journal);

            let journal = Journal::open(&path, &binding).unwrap();
            results.push((journal.history(&id).unwrap(), matches!(attempt, Err(Error::Halted))));
        }
        prop_assert_eq!(
            results,
            [(vec![State::Pending], true), (vec![State::Pending], true)],
        );
    }
}
