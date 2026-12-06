use super::*;
use std::process::Command;
use std::{fs, path::Path};

#[test]
fn python_and_rust_share_weight_and_cooldown() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("state.json");
    let pacer = Pacer::at(path.clone());
    let mut budget = RequestBudget::default();
    let mut scope = budget.scope();
    pacer.admit(120, &mut scope)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = r#"
import sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
from quant import public_http as p
p._state_path = lambda: Path(sys.argv[2])
p.admit_request({"type": "fundingHistory"})

def check_wait(seconds):
    sys.exit(0 if seconds > 50 else 3)

p.time.sleep = check_wait
p.admit_request({"type": "allMids"})
sys.exit(4)
"#;
    let python = Command::new("python3")
        .args(["-I", "-B", "-c", script])
        .arg(root)
        .arg(&path)
        .status()?;
    assert!(python.success(), "{python}");
    let state: PacingState = serde_json::from_slice(&fs::read(path)?)?;
    assert_eq!(state.events.len(), 2);
    assert_eq!(state.events.iter().map(|event| event.1).sum::<u64>(), 240);
    let [first, second] = state.events.as_slice() else {
        return Err(Error::InvalidPacing.into());
    };
    assert!(second.0 >= first.0 + SPACING);
    assert!(state.wait(state.last_time, 2) > 50.0);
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
