use glitch_engine::hourly_paper::{Bar, Config, Error, Funding, simulate};
use glitch_num::{Dec, NumError};

const HOUR: u64 = 3_600_000;

fn bars() -> Result<Vec<Bar>, NumError> {
    (0..5)
        .map(|index| {
            Ok(Bar {
                start_ms: index * HOUR,
                open: Dec::parse("100")?,
                high: Dec::parse("101")?,
                low: Dec::parse("99")?,
                close: Dec::parse("100")?,
            })
        })
        .collect()
}

fn config(credit_funding: bool) -> Result<Config, NumError> {
    Ok(Config {
        initial_cash: Dec::parse("100")?,
        exposure: Dec::parse(".25")?,
        min_notional: Dec::parse("10")?,
        size_decimals: 2,
        fee_bps: Dec::parse("10")?,
        slippage_bps: Dec::parse("100")?,
        credit_funding,
    })
}

#[test]
fn boundary_funding_precedes_reversal_and_terminal_exit() -> Result<(), Error> {
    let events = [
        Funding {
            time_ms: HOUR,
            rate: Dec::parse(".1")?,
        },
        Funding {
            time_ms: 2 * HOUR,
            rate: Dec::parse(".01")?,
        },
        Funding {
            time_ms: 2 * HOUR + 1,
            rate: Dec::parse(".01")?,
        },
        Funding {
            time_ms: 4 * HOUR,
            rate: Dec::parse("-.01")?,
        },
    ];
    let signals = [1, -1, -1, 1, 1];
    let base = simulate(&bars()?, &events, &signals, config(true)?)?;
    assert_eq!(
        base.fills
            .iter()
            .map(|fill| (fill.time_ms, fill.direction, fill.reduce_only))
            .collect::<Vec<_>>(),
        [
            (HOUR, 1, false),
            (2 * HOUR, -1, true),
            (2 * HOUR, -1, false),
            (4 * HOUR, 1, true)
        ],
    );
    for (fill, quantity) in base.fills.iter().zip([".24", ".24", ".25", ".25"]) {
        assert!(fill.quantity.compare(&Dec::parse(quantity)?).is_eq());
    }
    assert!(base.funding_paid.compare(&Dec::parse(".24")?).is_eq());
    let ending = Dec::parse("98.682")?;
    assert!(
        base.equity
            .last()
            .is_some_and(|value| value.compare(&ending).is_eq())
    );

    let stress = simulate(&bars()?, &events, &signals, config(false)?)?;
    assert!(stress.funding_paid.compare(&Dec::parse(".49")?).is_eq());
    Ok(())
}

#[test]
fn rejects_bad_inputs_and_insolvency() -> Result<(), Error> {
    let mut bars = bars()?;
    let signals = [1; 5];
    let config = config(true)?;
    let bad_funding = [Funding {
        time_ms: 5 * HOUR,
        rate: Dec::parse(".01")?,
    }];
    assert!(matches!(
        simulate(&bars, &bad_funding, &signals, config),
        Err(Error::InvalidInput)
    ));
    assert!(matches!(
        simulate(&bars, &[], &[2; 5], config),
        Err(Error::InvalidInput)
    ));
    if let Some(bar) = bars.get_mut(1) {
        bar.high = Dec::parse("1000")?;
    }
    assert!(matches!(
        simulate(&bars, &[], &[-1; 5], config),
        Err(Error::Insolvent)
    ));
    Ok(())
}

#[test]
fn skipped_orders_wait_for_a_direction_change() -> Result<(), Error> {
    let config = Config {
        size_decimals: 0,
        ..config(true)?
    };
    let result = simulate(&bars()?, &[], &[1, 1, -1, -1, 0], config)?;
    assert_eq!(result.skipped_entries, 2);
    assert!(result.fills.is_empty());
    assert_eq!(result.equity.len(), 6);
    Ok(())
}

#[test]
fn closed_session_gap_is_rejected() -> Result<(), Error> {
    let mut bars = bars()?;
    for bar in bars.iter_mut().skip(2) {
        bar.start_ms += 48 * HOUR;
    }
    assert!(matches!(
        simulate(&bars, &[], &[1; 5], config(true)?),
        Err(Error::InvalidInput)
    ));
    Ok(())
}

#[test]
fn literal_entry_exit_fees_and_signed_funding() -> Result<(), Error> {
    let bars = bars()?;
    for (rate, paid, final_equity) in [("0.01", "0.24", "99.232"), ("-0.01", "-0.24", "99.712")] {
        let replay = simulate(
            &bars,
            &[Funding {
                time_ms: 4 * HOUR,
                rate: Dec::parse(rate)?,
            }],
            &[1; 5],
            config(true)?,
        )?;
        assert_eq!(replay.fills.len(), 2);
        let entry = replay.fills.first().ok_or(Error::InvalidInput)?;
        let exit = replay.fills.last().ok_or(Error::InvalidInput)?;
        assert_eq!((entry.time_ms, exit.time_ms), (HOUR, 4 * HOUR));
        assert!(!entry.reduce_only && exit.reduce_only);
        for (actual, expected) in [
            (entry.quantity, "0.24"),
            (exit.quantity, "0.24"),
            (entry.price, "101"),
            (exit.price, "99"),
            (entry.fee, "0.02424"),
            (exit.fee, "0.02376"),
            (replay.funding_paid, paid),
        ] {
            assert!(actual.compare(&Dec::parse(expected)?).is_eq());
        }
        let ending = Dec::parse(final_equity)?;
        assert!(
            replay
                .equity
                .last()
                .is_some_and(|value| value.compare(&ending).is_eq())
        );
    }
    Ok(())
}

#[test]
fn candle_adapter_records_funding_before_terminal_exit() -> Result<(), Box<dyn std::error::Error>> {
    use glitch_engine::contract::{
        CANDLE_PERP_V1, CostModel, EngineSpec, Event, FundingPolicy, PitFeed, TerminalPolicy,
        check_conformance,
    };
    use glitch_engine::hourly_paper::{CandleEngine, CandleFeed, CandlePipeline};

    let config = config(true)?;
    let bars = bars()?;
    let rate = Dec::parse("-.01")?;
    let inputs = || {
        (
            CandleFeed::new(
                "BTC".into(),
                bars.clone(),
                vec![Funding {
                    time_ms: 4 * HOUR,
                    rate,
                }],
            ),
            CandlePipeline {
                signals: vec![1; 5],
                initial_cash: config.initial_cash,
                exposure: config.exposure,
                min_notional: config.min_notional,
                size_decimals: config.size_decimals,
            },
        )
    };
    let mut spec = EngineSpec {
        engine: CANDLE_PERP_V1.into(),
        costs: CostModel {
            fee_bps_taker: Some(config.fee_bps),
            slippage_bps: config.slippage_bps,
            funding_policy: FundingPolicy::CreditAndDebit,
            taker_delay_ms: 0,
            regime_tag: Some("paper".into()),
        },
        terminal_policy: TerminalPolicy::LastCoveredOpenAfterBoundaryFundingNoNewEntry,
        reconciliation_tolerance: Dec::parse("0")?,
        seed: None,
    };
    let (feed, _) = inputs();
    assert_eq!(feed.next_open_ms("ETH", 4 * HOUR - 1), None);
    assert_eq!(feed.next_open_ms("BTC", 4 * HOUR), None);
    let report = check_conformance(&CandleEngine, &spec, inputs)?;
    let [
        Event::Fill(entry),
        Event::Funding(funding),
        Event::Fill(exit),
    ] = report.ledger().events.as_slice()
    else {
        return Err("expected entry, funding, exit".into());
    };
    assert_eq!(entry.time.decision_ms, HOUR - 1);
    assert_eq!(entry.time.effective_ms, HOUR);
    assert_eq!(funding.time.effective_ms, 4 * HOUR);
    assert_eq!(exit.time.effective_ms, 4 * HOUR);
    assert!(funding.paid.compare(&Dec::parse("-.24")?).is_eq());
    assert!(exit.pnl.compare(&Dec::parse("-.48")?).is_eq());

    spec.costs.funding_policy = FundingPolicy::DiscardReceipts;
    let report = check_conformance(&CandleEngine, &spec, inputs)?;
    assert!(matches!(
        report.ledger().events.as_slice(),
        [Event::Fill(_), Event::Fill(_)]
    ));
    assert!(
        report
            .reconciliation()
            .ledger_change
            .compare(&Dec::parse("-.528")?)
            .is_eq()
    );
    Ok(())
}
