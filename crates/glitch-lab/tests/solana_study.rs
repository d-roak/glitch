use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;

use glitch_canon::sha256_hex;
use glitch_lab::study::StudyDeclaration;

#[test]
fn frozen_solana_plan_has_one_preflight_outcome_per_cell() -> Result<(), Box<dyn Error>> {
    let plan = include_str!("../../../docs/experiments/solana-new-pair-001-trial-plan.toml");
    let ledger = include_str!("../../../docs/experiments/solana-new-pair-001-ledger.md");
    let study = StudyDeclaration::from_toml(plan)?;
    let digest = "92687a4f32f66a25c5df08963d894ed1c9f2901231d2950b6a1d526797c9e085";
    assert_eq!(sha256_hex(plan.as_bytes()), digest);
    assert!(ledger.contains(&format!("Frozen TOML SHA-256 `{digest}`.")));

    let mut recorded = BTreeSet::new();
    for row in ledger.lines().filter(|row| row.starts_with("| ")).skip(2) {
        let fields: Vec<_> = row.trim_matches('|').split('|').map(str::trim).collect();
        let [strategy, delay, cost, research, holdout] = fields.as_slice() else {
            return Err(format!("invalid ledger row {row}").into());
        };
        for (split, status) in [("research", research), ("holdout", holdout)] {
            assert_eq!(*status, "unavailable");
            let cell = BTreeMap::from([
                ("strategy".into(), (*strategy).into()),
                ("delay_ms".into(), (*delay).into()),
                ("cost".into(), (*cost).into()),
                ("split".into(), split.into()),
            ]);
            assert!(recorded.insert(cell), "duplicate ledger cell in {row}");
        }
    }
    assert_eq!(study.declared_trial_count(), 36);
    assert_eq!(recorded.into_iter().collect::<Vec<_>>(), study.cells());
    Ok(())
}
