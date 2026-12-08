use super::*;
use std::fs;

#[test]
fn independent_pacers_share_weight_and_cooldown() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("state.json");
    let pacer = Pacer::at(path.clone());
    let mut budget = RequestBudget::default();
    let mut scope = budget.scope();
    pacer.admit(120, &mut scope)?;
    let second_pacer = Pacer::at(path.clone());
    second_pacer.admit(120, &mut scope)?;
    let state: PacingState = serde_json::from_slice(&fs::read(path)?)?;
    assert_eq!(state.events.len(), 2);
    assert_eq!(state.events.iter().map(|event| event.1).sum::<u64>(), 240);
    let [first, second] = state.events.as_slice() else {
        return Err(Error::InvalidPacing);
    };
    assert!(second.0 >= first.0 + SPACING);
    assert!(state.wait(state.last_time, 2, SPACING) > 50.0);
    pacer.cooldown(Some("45"))?;
    let state: PacingState = serde_json::from_slice(&fs::read(&pacer.path)?)?;
    assert!(state.cooldown_until >= state.last_time + 45.0);
    Ok(())
}

#[test]
fn refuses_invalid_and_future_state_without_spending_budget() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("state.json");
    let pacer = Pacer::at(path.clone());
    let mut budget = RequestBudget::default();
    for state in [
        r#"[[],0,0]"#,
        r#"{"events":[[1,241]],"last_time":1,"cooldown_until":0}"#,
        r#"{"events":[],"last_time":1,"last_time":2,"cooldown_until":0}"#,
        r#"{"events":[],"last_time":999999999999,"cooldown_until":0}"#,
        r#"{"events":[[2,2]],"last_time":1,"cooldown_until":0}"#,
    ] {
        fs::write(&path, state)?;
        assert!(pacer.admit(2, &mut budget.scope()).is_err());
        assert_eq!(fs::read_to_string(&path)?, state);
    }
    assert_eq!(budget.requests(), 0);
    Ok(())
}

#[test]
fn nested_budget_exhaustion_does_not_reserve_another_attempt() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("state.json");
    let pacer = Pacer::at(path.clone());
    let mut parent = RequestBudget::new(1)?;
    let mut child = RequestBudget::new(2)?;
    let mut scope = parent.scope();
    let mut nested = scope.nest(&mut child);
    pacer.admit(2, &mut nested)?;
    let admitted = fs::read(&path)?;
    assert!(matches!(
        pacer.admit(2, &mut nested),
        Err(Error::BudgetExhausted)
    ));
    assert_eq!(fs::read(path)?, admitted);
    assert_eq!(parent.requests(), 1);
    assert_eq!(child.requests(), 1);
    Ok(())
}
