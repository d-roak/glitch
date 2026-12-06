#![allow(clippy::unwrap_used)]

use glitch_lab::study::StudyDeclaration;
use serde_json::json;

#[test]
fn validation_parameters_are_strict_and_change_the_declaration_digest() {
    let mut fields = json!({
        "id": "synthetic",
        "declared_trials": 1,
        "splitter": "chronological",
        "cost_cases": ["fixture"],
        "delays": [],
        "controls": [],
        "thresholds": {"minimum": "1"},
        "grid": {"candidate": ["example"]},
        "layers": {}
    });
    let old = StudyDeclaration::from_json(&serde_json::to_vec(&fields).unwrap()).unwrap();
    assert!(!old.canonical_json().contains("validation"));
    *fields.get_mut("splitter").unwrap() = json!("label_intervals");
    assert!(StudyDeclaration::from_json(&serde_json::to_vec(&fields).unwrap()).is_err());
    fields.as_object_mut().unwrap().insert(
        "validation".into(),
        json!({
            "groups": 6,
            "test_groups": 2,
            "initial_train_groups": 1,
            "embargo_ms": 20,
            "max_label_horizon_ms": 10
        }),
    );
    let freeze = |fields: &serde_json::Value| {
        StudyDeclaration::from_json(&serde_json::to_vec(fields).unwrap())
    };
    let frozen = freeze(&fields).unwrap();
    for (name, value) in [
        ("groups", 7),
        ("test_groups", 3),
        ("initial_train_groups", 2),
        ("embargo_ms", 21),
        ("max_label_horizon_ms", 11),
    ] {
        let mut modified = fields.clone();
        *modified
            .get_mut("validation")
            .unwrap()
            .get_mut(name)
            .unwrap() = json!(value);
        assert_ne!(freeze(&modified).unwrap().sha256(), frozen.sha256());
    }
    assert!(freeze(&fields).unwrap().validation_plan(&[]).is_err());
    fields
        .get_mut("validation")
        .unwrap()
        .as_object_mut()
        .unwrap()
        .insert("unknown".into(), json!(1));
    assert!(freeze(&fields).is_err());
}
