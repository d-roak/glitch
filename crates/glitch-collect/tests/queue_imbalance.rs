#![allow(clippy::unwrap_used)]

use glitch_collect::ticks::imbalance::{BinnedMicroprice, BookSample, HorizonPair, QuoteTiming};
use glitch_num::Dec;

fn book(bid: u32, ask: u32, bid_size: u32, ask_size: u32) -> String {
    format!(
        r#"{{"channel":"bbo","data":{{"coin":"BTC","time":100,"bbo":[{{"px":"{bid}","sz":"{bid_size}","n":1}},{{"px":"{ask}","sz":"{ask_size}","n":1}}]}}}}"#
    )
}

fn timing(at_ms: u64) -> QuoteTiming {
    QuoteTiming {
        received_ms: 100,
        at_ms,
        max_age_ms: 5,
        segment: Some(1),
    }
}

fn sample(bid: u32, ask: u32, size: u32, at_ms: u64) -> BookSample {
    let frame = book(bid, ask, size, 1).replace("\"time\":100", &format!("\"time\":{at_ms}"));
    BookSample::from_frame(
        &frame,
        "BTC",
        QuoteTiming {
            received_ms: at_ms,
            ..timing(at_ms)
        },
    )
    .unwrap()
}

fn equal(actual: Dec, expected: &str) {
    assert!(actual.compare(&Dec::parse(expected).unwrap()).is_eq());
}

#[test]
fn book_features_use_opposite_side_weights() {
    let quote = sample(100, 102, 3, 100);
    equal(quote.mid(), "101");
    equal(quote.spread(), "2");
    equal(quote.imbalance(), "0.5");
    equal(quote.weighted_mid(), "101.5");
}

#[test]
fn rejects_stale_future_crossed_locked_and_gap_flagged_books() {
    for (frame, time) in [
        (book(102, 101, 3, 1), timing(100)),
        (book(101, 101, 3, 1), timing(100)),
        (book(100, 102, 0, 1), timing(100)),
        (book(100, 102, 3, 1), timing(106)),
        (book(100, 102, 3, 1), timing(99)),
        (
            book(100, 102, 3, 1),
            QuoteTiming {
                segment: None,
                ..timing(100)
            },
        ),
    ] {
        assert!(BookSample::from_frame(&frame, "BTC", time).is_err());
    }
}

#[test]
fn estimates_conditional_mean_and_purges_labels_at_cutoff() {
    let pairs = [
        HorizonPair::new(
            sample(100, 102, 3, 100),
            sample(102, 104, 3, 30_100),
            30_000,
        )
        .unwrap(),
        HorizonPair::new(
            sample(100, 102, 3, 200),
            sample(104, 106, 3, 30_200),
            30_000,
        )
        .unwrap(),
        HorizonPair::new(
            sample(100, 102, 3, 300),
            sample(198, 200, 3, 30_300),
            30_000,
        )
        .unwrap(),
    ];
    let fit = BinnedMicroprice::fit(
        "BTC",
        "bbo",
        30_000,
        vec![Dec::parse("0").unwrap()],
        vec![Dec::parse("3").unwrap()],
        30_300,
        &pairs,
    )
    .unwrap();
    let estimate = fit.estimate(&sample(110, 112, 3, 30_300)).unwrap().unwrap();
    assert_eq!(estimate.observations, 2);
    equal(estimate.adjustment, "3");
    equal(estimate.microprice, "114");
    assert!(
        fit.estimate(&sample(110, 114, 3, 30_300))
            .unwrap()
            .is_none()
    );
    assert!(fit.estimate(&sample(110, 112, 3, 30_299)).is_err());
}

#[test]
fn accepts_fast_l2_top_levels_and_rejects_cross_segment_labels() {
    let fast = r#"{"channel":"l2Book","data":{"coin":"BTC","time":100,"fast":true,"levels":[[{"px":"100","sz":"3","n":1},{"px":"98","sz":"10","n":1}],[{"px":"102","sz":"1","n":1}]]}}"#;
    let quote = BookSample::from_frame(fast, "BTC", timing(100)).unwrap();
    equal(quote.imbalance(), "0.5");
    assert!(BookSample::from_frame(&fast.replace("true", "false"), "BTC", timing(100)).is_err());

    let later = book(102, 104, 3, 1).replace("\"time\":100", "\"time\":30100");
    let end = BookSample::from_frame(
        &later,
        "BTC",
        QuoteTiming {
            received_ms: 30_100,
            segment: Some(2),
            ..timing(30_100)
        },
    )
    .unwrap();
    assert!(HorizonPair::new(sample(100, 102, 3, 100), end, 30_000).is_err());
}

#[test]
fn logistic_walk_forward_scores_matched_rows_and_purges_boundary_labels() {
    use glitch_collect::ticks::imbalance::{LogisticPlan, walk_forward};

    let pairs: Vec<_> = (0..4)
        .flat_map(|block| {
            [0, 1000, 570_000].into_iter().map(move |offset| {
                let at = 600_000 * block + offset;
                let (size, end) = if offset == 1000 { (1, 98) } else { (7, 102) };
                HorizonPair::new(
                    sample(100, 102, size, at),
                    sample(end, end + 2, size, at + 30_000),
                    30_000,
                )
                .unwrap()
            })
        })
        .collect();
    let plan = LogisticPlan {
        imbalance_edges: vec!["0.5".into()],
        spread_edges: vec![],
    };
    let report = walk_forward("BTC", "bbo", 30_000, &plan, &pairs).unwrap();
    assert_eq!(report.len(), 4);
    assert!(report.first().unwrap().scores.is_none());
    assert!(report.get(1).unwrap().scores.is_none());
    assert_eq!(report.get(2).unwrap().training_rows, 2);
    let scores = report.get(2).unwrap().scores.as_ref().unwrap();
    assert_eq!(scores.rows, 3);
    assert!(scores.logistic_brier < scores.no_signal_brier);
    let control = scores.threshold_control.as_ref().unwrap();
    // Two up calls are correct; the neutral queue abstains and incurs 0.25.
    assert_eq!(control.up_calls, 2);
    assert_eq!(control.down_calls, 0);
    assert_eq!(control.abstentions, 1);
    assert!((control.brier - 0.25 / 3.0).abs() < 1e-12);
    let prefix = walk_forward("BTC", "bbo", 30_000, &plan, pairs.get(..9).unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(prefix).unwrap(),
        serde_json::to_value(report.get(..3).unwrap()).unwrap()
    );
    assert!(walk_forward("ETH", "bbo", 30_000, &plan, &pairs).is_err());
    assert!(
        serde_json::from_str::<LogisticPlan>(
            r#"{"imbalance_edges":[],"spread_edges":[],"extra":123}"#
        )
        .is_err()
    );
}

#[test]
fn threshold_control_counts_inclusive_calls_and_wrong_directions() {
    use glitch_collect::ticks::imbalance::{LogisticPlan, walk_forward};

    let pairs: Vec<_> = (0..3)
        .flat_map(|block| {
            [(4, 1, 98), (1, 4, 102), (1, 1, 102)]
                .into_iter()
                .enumerate()
                .map(move |(offset, (bid_size, ask_size, end))| {
                    let at = 600_000 * block + 1000 * offset as u64;
                    let frame = book(100, 102, bid_size, ask_size)
                        .replace("\"time\":100", &format!("\"time\":{at}"));
                    let start = BookSample::from_frame(
                        &frame,
                        "BTC",
                        QuoteTiming {
                            received_ms: at,
                            ..timing(at)
                        },
                    )
                    .unwrap();
                    HorizonPair::new(start, sample(end, end + 2, 1, at + 30_000), 30_000).unwrap()
                })
        })
        .collect();
    let plan = LogisticPlan {
        imbalance_edges: vec![],
        spread_edges: vec![],
    };
    let report = walk_forward("BTC", "bbo", 30_000, &plan, &pairs).unwrap();
    let scores = report.last().unwrap().scores.as_ref().unwrap();
    assert_eq!(scores.rows, 3);
    let control = scores.threshold_control.as_ref().unwrap();
    assert_eq!(control.up_calls, 1);
    assert_eq!(control.down_calls, 1);
    assert_eq!(control.abstentions, 1);
    assert!((control.brier - 0.75).abs() < 1e-12);
}

#[test]
fn fold_scores_accept_legacy_reports_and_reject_unknown_control_fields() {
    use glitch_collect::ticks::imbalance::FoldScores;
    use serde_json::json;

    let scores = json!({"rows": 3, "logistic_brier": 0.1, "no_signal_brier": 0.25});
    assert!(
        serde_json::from_value::<FoldScores>(scores.clone())
            .unwrap()
            .threshold_control
            .is_none()
    );
    let mut scores = json!({
        "rows": 3, "logistic_brier": 0.1, "no_signal_brier": 0.25,
        "threshold_control": {"up_calls": 1, "down_calls": 1, "abstentions": 1, "brier": 0.75}
    });
    assert!(serde_json::from_value::<FoldScores>(scores.clone()).is_ok());
    scores
        .get_mut("threshold_control")
        .and_then(serde_json::Value::as_object_mut)
        .unwrap()
        .insert("extra".into(), json!(true));
    assert!(serde_json::from_value::<FoldScores>(scores).is_err());
}
