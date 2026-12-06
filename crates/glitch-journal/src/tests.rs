use super::*;

#[test]
fn transition_table() {
    use State::{Accepted, Pending, Reconciled, Rejected, Unknown};
    use VenueStatus::{Canceled, Filled, Open};
    let states = [
        Pending,
        Accepted,
        Rejected,
        Unknown,
        Reconciled(Open),
        Reconciled(Filled),
        Reconciled(Canceled),
        Reconciled(VenueStatus::Rejected),
    ];
    // Each row lists the permitted next states for the corresponding state above.
    let allowed: [&[State]; 8] = [
        &[
            Accepted,
            Rejected,
            Unknown,
            Reconciled(Open),
            Reconciled(Filled),
            Reconciled(Canceled),
            Reconciled(VenueStatus::Rejected),
        ],
        &[
            Unknown,
            Reconciled(Open),
            Reconciled(Filled),
            Reconciled(Canceled),
            Reconciled(VenueStatus::Rejected),
        ],
        &[],
        &[
            Reconciled(Open),
            Reconciled(Filled),
            Reconciled(Canceled),
            Reconciled(VenueStatus::Rejected),
        ],
        &[
            Unknown,
            Reconciled(Open),
            Reconciled(Filled),
            Reconciled(Canceled),
            Reconciled(VenueStatus::Rejected),
        ],
        &[],
        &[],
        &[],
    ];
    for (from, allowed_next) in states.into_iter().zip(allowed) {
        for to in states {
            assert_eq!(
                from.permits(to),
                allowed_next.contains(&to),
                "{from:?} -> {to:?}"
            );
        }
    }
}

#[test]
fn full_sync_and_permit_follow_a_durable_commit() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("orders.db");
    let binding = Binding::new(Market::Hyperliquid, "testnet", "account")?;
    let mut journal = Journal::open(&path, &binding)?;
    let synchronous = |journal: &Journal| {
        journal
            .db
            .pragma_query_value(None, "synchronous", |row| row.get::<_, i64>(0))
    };
    assert_eq!(synchronous(&journal)?, 2); // SQLite FULL
    let mut reader = Connection::open(&path)?;
    let read = reader.transaction()?;
    assert_eq!(
        read.query_row("SELECT count(*) FROM intents", [], |row| row
            .get::<_, i64>(0))?,
        0
    );
    journal.db.busy_timeout(std::time::Duration::ZERO)?;
    let intent = Intent::new(
        "client-1",
        "BTC",
        Side::Buy,
        Dec::parse("10")?,
        Dec::parse("0.1")?,
        false,
    )?;
    assert!(matches!(
        journal.record_intent(&intent),
        Err(Error::Database(rusqlite::Error::SqliteFailure(error, _)))
            if error.code == rusqlite::ErrorCode::DatabaseBusy
    ));
    read.commit()?;
    assert!(matches!(journal.state("client-1"), Err(Error::Missing)));
    let permit = journal.record_intent(&intent)?;
    let (price, state): (String, String) = reader.query_row(
        "SELECT price, state FROM intents JOIN events USING (client_id) WHERE client_id = ?1",
        [permit.intent().client_id()],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    assert_eq!((price.as_str(), state.as_str()), ("10", "pending"));
    assert_eq!(permit.binding(), &binding);
    assert_eq!(
        permit.intent().quantity().compare(&Dec::parse("0.1")?),
        Ordering::Equal
    );
    drop(journal);
    assert_eq!(synchronous(&Journal::open(&path, &binding)?)?, 2);
    Ok(())
}

#[test]
fn halt_blocks_each_mutation_and_preserves_audit_history() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("orders.db");
    let binding = Binding::new(Market::Hyperliquid, "testnet", "account")?;
    let mut journal = Journal::open(&path, &binding)?;
    let intent = Intent::new(
        "client-1",
        "BTC",
        Side::Buy,
        Dec::parse("10")?,
        Dec::parse("0.1")?,
        false,
    )?;
    let _permit = journal.record_intent(&intent)?;
    journal.halt("investigate venue mismatch")?;
    assert!(matches!(
        journal.mark("client-1", Outcome::Accepted),
        Err(Error::Halted)
    ));
    assert!(matches!(
        journal.transition("client-1", State::Accepted),
        Err(Error::Halted)
    ));
    let wrong_binding = Binding::new(Market::Polymarket, "testnet", "account")?;
    assert!(matches!(
        journal.reconcile(
            "client-1",
            Observation::new(wrong_binding, intent.clone(), VenueStatus::Filled)
        ),
        Err(Error::Halted)
    ));
    assert!(matches!(
        journal.reconcile(
            "client-1",
            Observation::new(binding.clone(), intent.clone(), VenueStatus::Filled)
        ),
        Err(Error::Halted)
    ));
    assert_eq!(journal.history("client-1")?, [State::Pending]);
    assert_eq!(
        journal.halt_reason()?.as_deref(),
        Some("investigate venue mismatch")
    );
    assert!(matches!(
        journal.confirm_halt_release("investigate venue mismatch", " "),
        Err(Error::InvalidInput)
    ));
    journal
        .confirm_halt_release("investigate venue mismatch", "operator verified venue")?
        .release_halt()?;
    let events = journal
        .db
        .prepare("SELECT active, reason FROM halt_events ORDER BY seq")?
        .query_map([], |row| {
            Ok((row.get::<_, bool>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(
        events,
        [
            (true, "investigate venue mismatch".into()),
            (false, "operator verified venue".into())
        ]
    );
    assert!(matches!(
        journal.confirm_halt_release("investigate venue mismatch", "replay"),
        Err(Error::HaltConfirmation)
    ));
    journal.reconcile(
        "client-1",
        Observation::new(binding, intent, VenueStatus::Filled),
    )?;
    assert_eq!(
        journal.state("client-1")?,
        State::Reconciled(VenueStatus::Filled)
    );
    Ok(())
}
