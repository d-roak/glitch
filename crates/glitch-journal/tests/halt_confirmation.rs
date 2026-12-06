use glitch_journal::{Binding, Error, Journal, Market};

fn attempt_release(
    journal: &mut Journal,
    reviewed_halt: &str,
    review_reason: &str,
) -> Result<bool, Error> {
    match journal.confirm_halt_release(reviewed_halt, review_reason) {
        Ok(release) => {
            release.release_halt()?;
            Ok(true)
        }
        Err(Error::HaltConfirmation) => Ok(false),
        Err(error) => Err(error),
    }
}

#[test]
fn only_the_active_halt_can_be_confirmed() -> Result<(), Box<dyn std::error::Error>> {
    let binding = Binding::new(Market::Hyperliquid, "testnet", "test account")?;

    for symbol in ["a", "Z", "7", "é", "停", "🚧"] {
        for length in [1, 2, 8, 24] {
            for punctuation in [".", "!", "?"] {
                let base = symbol.repeat(length);
                let stale_halt = format!("{base}{punctuation}");
                let active_halt = format!("{stale_halt}{punctuation}");
                let review_reason = format!("Reviewed {active_halt}");
                let directory = tempfile::tempdir()?;
                let path = directory.path().join("journal.sqlite");

                let mut journal = Journal::open(&path, &binding)?;
                journal.halt(&stale_halt)?;
                journal.halt(&active_halt)?;
                let released = attempt_release(&mut journal, &stale_halt, &review_reason)?;
                drop(journal);

                let mut journal = Journal::open(&path, &binding)?;
                assert_eq!(
                    journal.halt_reason()?.as_deref(),
                    Some(active_halt.as_str()),
                    "stale confirmation changed the persisted halt (reviewed {stale_halt:?})"
                );
                assert!(!released, "stale halt {stale_halt:?} was accepted");
                assert!(attempt_release(&mut journal, &active_halt, &review_reason)?);
                drop(journal);

                let journal = Journal::open(&path, &binding)?;
                assert_eq!(journal.halt_reason()?, None);
            }
        }
    }
    Ok(())
}
