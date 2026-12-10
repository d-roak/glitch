#![allow(
    clippy::disallowed_types,
    clippy::float_arithmetic,
    clippy::unwrap_used
)]

use glitch_stats::relative_drift::{Asset, Panel, ReturnWindow, TRIALS, Trial};

const BAR: u64 = 300_000;

fn panel(bars: u64) -> Panel {
    let end_ms = 24 * BAR;
    let window = |log_return| ReturnWindow {
        start_ms: end_ms - bars * BAR,
        end_ms,
        available_ms: end_ms,
        log_return,
    };
    Panel {
        btc: window(0.06),
        eth: window(0.03),
        sol: window(-0.03),
    }
}

#[test]
fn centers_the_three_assets_and_reverses_the_trial_sign() {
    let rows = panel(12);
    let at = rows.btc.end_ms;
    for (asset, centered, rank) in [
        (Asset::Btc, 0.04, 3.0),
        (Asset::Eth, 0.01, 2.0),
        (Asset::Sol, -0.05, 1.0),
    ] {
        let positive = rows.feature(at, asset, Trial::Bars12Positive).unwrap();
        let negative = rows.feature(at, asset, Trial::Bars12Negative).unwrap();
        assert!((positive.centered_log_return - centered).abs() < 1e-12);
        assert!((positive.centered_log_return + negative.centered_log_return).abs() < 1e-12);
        assert!((positive.rank - rank).abs() < 1e-12);
        assert!((negative.rank - rank).abs() < 1e-12);
    }
}

#[test]
fn tied_assets_receive_the_same_midrank() {
    let mut rows = panel(1);
    rows.sol.log_return = rows.btc.log_return;
    let at = rows.btc.end_ms;
    for asset in [Asset::Btc, Asset::Sol] {
        let feature = rows.feature(at, asset, Trial::Bars1Positive).unwrap();
        assert!((feature.rank - 2.5).abs() < 1e-12);
    }
    rows.eth.log_return = rows.btc.log_return;
    let feature = rows.feature(at, Asset::Eth, Trial::Bars1Positive).unwrap();
    assert!(feature.centered_log_return.abs() < f64::EPSILON);
    assert!((feature.rank - 2.0).abs() < 1e-12);
}

#[test]
fn rejects_stale_misaligned_late_and_invalid_inputs() {
    let baseline = panel(3);
    let at = baseline.btc.end_ms;
    let feature = |rows: Panel, decision| rows.feature(decision, Asset::Btc, Trial::Bars3Positive);
    assert!(feature(baseline, at).is_ok());
    assert!(feature(baseline, at - 1).is_err());
    assert!(feature(baseline, at + BAR).is_err());
    for eth in [
        ReturnWindow {
            start_ms: baseline.eth.start_ms + 1,
            ..baseline.eth
        },
        ReturnWindow {
            end_ms: at - BAR,
            ..baseline.eth
        },
        ReturnWindow {
            available_ms: at + 1,
            ..baseline.eth
        },
        ReturnWindow {
            available_ms: at - 1,
            ..baseline.eth
        },
        ReturnWindow {
            log_return: f64::INFINITY,
            ..baseline.eth
        },
    ] {
        assert!(feature(Panel { eth, ..baseline }, at).is_err());
    }
    let mut delayed = baseline;
    delayed.eth.available_ms += 1;
    assert!(feature(delayed, at + 1).is_ok());
    let mut overflow = baseline;
    overflow.btc.log_return = f64::MAX;
    overflow.eth.log_return = -f64::MAX;
    overflow.sol.log_return = -f64::MAX;
    assert!(feature(overflow, at).is_err());
}

#[test]
fn freezes_all_eight_trials_and_rejects_unknown_fields() {
    assert_eq!(
        serde_json::to_string(&TRIALS).unwrap(),
        r#"["relative_bars_1_positive","relative_bars_1_negative","relative_bars_3_positive","relative_bars_3_negative","relative_bars_6_positive","relative_bars_6_negative","relative_bars_12_positive","relative_bars_12_negative"]"#
    );
    for (bars, trials) in [1, 3, 6, 12].into_iter().zip(TRIALS.as_chunks::<2>().0) {
        let rows = panel(bars);
        for &trial in trials {
            assert!(rows.feature(rows.btc.end_ms, Asset::Btc, trial).is_ok());
        }
    }
    let rows = panel(6);
    let mut json = serde_json::to_value(rows).unwrap();
    json.get_mut("btc")
        .unwrap()
        .as_object_mut()
        .unwrap()
        .insert("extra".into(), true.into());
    assert!(serde_json::from_value::<Panel>(json).is_err());
    let mut json = serde_json::to_value(rows).unwrap();
    json.as_object_mut().unwrap().remove("sol");
    assert!(serde_json::from_value::<Panel>(json).is_err());
    assert!(serde_json::from_str::<Trial>(r#""relative_bars_2_positive""#).is_err());
}
