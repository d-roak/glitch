#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "test failures should identify their assertion"
)]

use glitch_journal::{
    Binding, Error, Intent, Journal, Market, Observation, Outcome, Side, State, VenueStatus,
};
use glitch_num::Dec;
use std::{env, path::PathBuf, process::Command};
use tempfile::tempdir;

fn binding() -> Binding {
    Binding::new(Market::Hyperliquid, "testnet", "dedicated account").expect("test binding")
}

fn order() -> Intent {
    Intent::new(
        "client-1",
        "BTC",
        Side::Buy,
        Dec::parse("100.01").expect("price"),
        Dec::parse("0.001").expect("quantity"),
        false,
    )
    .expect("test intent")
}

#[test]
#[ignore = "only run by kill_recovery in a child process"]
fn crash_child() {
    let path = PathBuf::from(env::var_os("GLITCH_JOURNAL_CRASH_PATH").expect("test path"));
    let mut journal = Journal::open(&path, &binding()).expect("open");
    let intent = order();
    let _permit = journal.record_intent(&intent).expect("commit intent");
    std::fs::write(path.with_extension("ready"), []).expect("notify parent");
    loop {
        std::thread::park();
    }
}

#[test]
fn kill_recovery() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempdir()?;
    let path = dir.path().join("orders.db");
    let mut child = Command::new(env::current_exe()?)
        .args(["--ignored", "--exact", "crash_child"])
        .env("GLITCH_JOURNAL_CRASH_PATH", &path)
        .spawn()?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !path.with_extension("ready").exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let ready = path.with_extension("ready").exists();
    let locked = matches!(Journal::open(&path, &binding()), Err(Error::Locked));
    child.kill()?;
    let status = child.wait()?;
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(status.signal(), Some(9));
    }
    assert!(ready && locked && !status.success());
    let mut journal = Journal::open(&path, &binding())?;
    assert_eq!(journal.state("client-1")?, State::Pending);
    assert!(journal.record_intent(&order()).is_err());
    assert_eq!(journal.history("client-1")?, [State::Pending]);
    Ok(())
}

#[test]
fn restart_reconciles_before_snapshot_and_persists_mismatch()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempdir()?;
    let path = dir.path().join("orders.db");
    let bound = binding();
    let mut journal = Journal::open(&path, &bound)?;
    let intent = order();
    let _permit = journal.record_intent(&intent)?;
    journal.mark("client-1", Outcome::Unknown)?;
    assert!(matches!(
        journal.recover(
            |_, _| None,
            &true,
            |_| panic!("snapshot before reconciliation")
        ),
        Err(Error::Unresolved)
    ));
    assert_eq!(journal.state("client-1")?, State::Unknown);
    assert!(matches!(
        journal.recover(
            |lookup_binding, id| {
                assert_eq!(lookup_binding, &bound);
                assert_eq!(id, "client-1");
                Some(Observation::new(
                    bound.clone(),
                    order(),
                    VenueStatus::Filled,
                ))
            },
            &true,
            |_| Some((bound.clone(), false)),
        ),
        Err(Error::Mismatch)
    ));
    drop(journal);
    let mut journal = Journal::open(&path, &bound)?;
    assert_eq!(
        journal.history("client-1")?,
        [
            State::Pending,
            State::Unknown,
            State::Reconciled(VenueStatus::Filled)
        ]
    );
    assert!(journal.halt_reason()?.is_some());
    assert!(matches!(
        journal.record_intent(&order()),
        Err(Error::Halted)
    ));
    assert!(matches!(
        journal.recover(|_, _| None, &true, |_| Some((bound.clone(), true))),
        Err(Error::Halted)
    ));
    let halt = journal.halt_reason()?.expect("persisted halt");
    assert!(matches!(
        journal.confirm_halt_release("different halt", "operator reviewed evidence"),
        Err(Error::HaltConfirmation)
    ));
    journal
        .confirm_halt_release(&halt, "operator reviewed evidence")?
        .release_halt()?;
    journal.recover(|_, _| None, &true, |_| Some((bound.clone(), true)))?;
    assert!(journal.halt_reason()?.is_none());
    Ok(())
}

#[test]
fn changed_order_evidence_halts_without_resolving() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempdir()?;
    let path = dir.path().join("orders.db");
    let mut journal = Journal::open(&path, &binding())?;
    let intent = order();
    let _permit = journal.record_intent(&intent)?;
    let wrong = Intent::new(
        "client-1",
        "BTC",
        Side::Sell,
        Dec::parse("100.01")?,
        Dec::parse("0.001")?,
        false,
    )?;
    assert!(matches!(
        journal.reconcile(
            "client-1",
            Observation::new(binding(), wrong, VenueStatus::Filled)
        ),
        Err(Error::Mismatch)
    ));
    assert_eq!(journal.state("client-1")?, State::Pending);
    assert!(journal.halt_reason()?.is_some());
    Ok(())
}

#[test]
fn binding_and_foreign_databases_are_rejected() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempdir()?;
    let path = dir.path().join("orders.db");
    drop(Journal::open(&path, &binding())?);
    let other = Binding::new(Market::Polymarket, "testnet", "dedicated account")?;
    assert!(matches!(Journal::open(&path, &other), Err(Error::Binding)));
    let foreign = dir.path().join("foreign.db");
    let db = rusqlite::Connection::open(&foreign)?;
    db.execute_batch("CREATE TABLE intents (id TEXT);")?;
    assert!(matches!(
        Journal::open(&foreign, &binding()),
        Err(Error::Format)
    ));
    Ok(())
}

#[test]
fn unknown_and_open_orders_block_new_intents() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempdir()?;
    let mut journal = Journal::open(&dir.path().join("orders.db"), &binding())?;
    let another = Intent::new(
        "client-2",
        "BTC",
        Side::Buy,
        Dec::parse("100.01")?,
        Dec::parse("0.001")?,
        false,
    )?;
    let intent = order();
    let _permit = journal.record_intent(&intent)?;
    journal.mark("client-1", Outcome::Accepted)?;
    journal.mark("client-1", Outcome::Unknown)?;
    assert!(matches!(
        journal.record_intent(&another),
        Err(Error::Unresolved)
    ));
    let same_order = Intent::new(
        "client-1",
        "BTC",
        Side::Buy,
        Dec::parse("100.0100")?,
        Dec::parse("0.0010")?,
        false,
    )?;
    journal.reconcile(
        "client-1",
        Observation::new(binding(), same_order, VenueStatus::Open),
    )?;
    assert!(matches!(
        journal.record_intent(&another),
        Err(Error::Unresolved)
    ));
    journal.reconcile(
        "client-1",
        Observation::new(binding(), order(), VenueStatus::Canceled),
    )?;
    assert!(matches!(
        journal.record_intent(&order()),
        Err(Error::Duplicate)
    ));
    assert!(matches!(
        journal.mark("client-1", Outcome::Unknown),
        Err(Error::Transition)
    ));
    let _permit = journal.record_intent(&another)?;
    Ok(())
}
