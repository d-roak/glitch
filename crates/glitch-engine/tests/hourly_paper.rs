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
