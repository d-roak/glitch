#![allow(clippy::indexing_slicing, clippy::unwrap_used)]

use glitch_stats::multitest::{Benchmark, Panel, Plan, evaluate};
use std::collections::BTreeMap;

fn plan() -> Plan {
    Plan {
        trial_ids: vec!["a".into(), "b".into()],
        score_unit: "fixture points".into(),
        benchmark: Benchmark::EvenProbability,
        cscv_blocks: 4,
        expected_block_length: 2,
        draws: 199,
        seed: 70,
        alpha_ppm: 50_000,
        fdr_ppm: 50_000,
    }
}

fn panel(a: Vec<i64>, b: Vec<i64>) -> Panel {
    Panel {
        benchmark_scores: vec![0; a.len()],
        trial_scores: BTreeMap::from([("a".into(), a), ("b".into(), b)]),
    }
}

#[test]
fn rejects_missing_fields_unknown_fields_and_incomplete_families() {
    for key in ["benchmark", "expected_block_length"] {
        let mut json = serde_json::to_value(plan()).unwrap();
        json.as_object_mut().unwrap().remove(key);
        assert!(serde_json::from_value::<Plan>(json).is_err());
    }
    let mut json = serde_json::to_value(plan()).unwrap();
    json["unused"] = true.into();
    assert!(serde_json::from_value::<Plan>(json).is_err());

    let mut data = panel(vec![1; 8], vec![2; 8]);
    data.trial_scores.remove("b");
    assert!(evaluate(&plan(), &data).is_err());
    data.trial_scores.insert("b".into(), vec![2; 7]);
    assert!(evaluate(&plan(), &data).is_err());
}

#[test]
fn exact_extremes_and_benchmark_subtraction() {
    let report = evaluate(&plan(), &panel(vec![i64::MAX; 8], vec![i64::MIN; 8])).unwrap();
    assert_eq!(report.pbo.hits, 0);
    assert_eq!(report.pbo.total, 6);
    assert_eq!(report.reality_check.hits, 1);
    assert_eq!(report.reality_check.total, 200);
    assert_eq!(
        report.trials["a"].excess_sum,
        (i128::from(i64::MAX) * 8).to_string()
    );
    assert!(report.trials["a"].stepdown_reject);
    assert!(report.trials["a"].bh_reject);
    assert!(!report.trials["b"].stepdown_reject);
    assert!(!report.trials["b"].bh_reject);

    let mut data = panel(vec![1; 8], vec![0; 8]);
    data.benchmark_scores.fill(2);
    let shifted = evaluate(&plan(), &data).unwrap();
    assert_eq!(shifted.trials["a"].excess_sum, "-8");
    assert_eq!(shifted.reality_check.hits, 200);
}

#[test]
fn complementary_splits_and_midrank_ties() {
    let report = evaluate(&plan(), &panel(vec![0, 0, 0, 0, 0, 0, 0, 30], vec![2; 8])).unwrap();
    assert_eq!(report.pbo.hits, 6);
    let tied = evaluate(&plan(), &panel(vec![0; 8], vec![0; 8])).unwrap();
    assert_eq!(tied.pbo.hits, 6);
    assert_eq!(tied.trials["a"].is_selections, 6);
    assert_eq!(tied.trials["b"].is_selections, 0);
    assert_eq!(tied.reality_check.hits, 200);
}

#[test]
fn repeated_synthetic_calibration() {
    use rand_chacha::{
        ChaCha20Rng,
        rand_core::{RngCore, SeedableRng},
    };

    let mut rng = ChaCha20Rng::seed_from_u64(20261208);
    let mut plan = plan();
    plan.trial_ids.extend(["c".into(), "d".into()]);
    plan.expected_block_length = 8;
    let mut noise_hits = 0;
    let mut signal_hits = 0;
    let mut bh_false_discoveries = 0;
    let mut stepdown_false_discoveries = 0;
    const REPETITIONS: u64 = 160;
    const PERIODS: usize = 128;
    for _ in 0..REPETITIONS {
        let mut data = Panel {
            benchmark_scores: vec![0; PERIODS],
            trial_scores: BTreeMap::new(),
        };
        for id in &plan.trial_ids {
            let innovation: Vec<_> = (0..=PERIODS)
                .map(|_| i64::from(rng.next_u32() % 10_001) - 5_000)
                .collect();
            // Independent candidates with serially dependent, mean-zero scores.
            let series = innovation
                .windows(2)
                .map(|pair| 2 * pair[1] + pair[0])
                .collect();
            data.trial_scores.insert(id.clone(), series);
        }
        let noise = evaluate(&plan, &data).unwrap();
        noise_hits += noise.pbo.hits;
        bh_false_discoveries += u64::from(noise.trials.values().any(|trial| trial.bh_reject));
        stepdown_false_discoveries +=
            u64::from(noise.trials.values().any(|trial| trial.stepdown_reject));

        for score in data.trial_scores.get_mut("a").unwrap() {
            *score += 5_000;
        }
        signal_hits += evaluate(&plan, &data).unwrap().pbo.hits;
    }
    let splits = REPETITIONS * 6;
    assert!(
        (splits * 40 / 100..=splits * 60 / 100).contains(&noise_hits),
        "{noise_hits}/{splits}"
    );
    assert!(signal_hits <= splits / 20, "{signal_hits}/{splits}");
    // One-sided simulation tolerance for a 5% rate over 160 runs.
    assert!(
        bh_false_discoveries <= 15,
        "{bh_false_discoveries}/{REPETITIONS}"
    );
    assert!(
        stepdown_false_discoveries <= 15,
        "{stepdown_false_discoveries}/{REPETITIONS}"
    );
    eprintln!(
        "PBO noise {noise_hits}/{splits}, planted {signal_hits}/{splits}; BH {bh_false_discoveries}/{REPETITIONS}, stepdown {stepdown_false_discoveries}/{REPETITIONS}"
    );
}
