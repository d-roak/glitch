use glitch_chain::ChainCatalog;
use glitch_mev::{
    deadline::{
        Cutoff, Error, Forecast, LeaderTiming, ObservedSend, Outcome, RoundKey, ScheduledRound,
    },
    placement::Section,
};

const TARGET: RoundKey = RoundKey {
    chain: 900_002,
    block: 101,
    round: 117,
};
const LEADER: [u8; 32] = [3; 32];
const DECISION: u64 = 2_000_000;
const SCHEDULE: ScheduledRound = ScheduledRound {
    target: TARGET,
    leader: LEADER,
    fetched_at_us: 1_000_001,
    auction_listed: true,
};
const TIMING: LeaderTiming = LeaderTiming {
    target: TARGET,
    leader: LEADER,
    available_at_us: DECISION,
    estimated_seal_us: 2_300_000,
    rtt_us: 55_001,
    auction_intake_us: 8_000,
    priority_intake_us: 1_000,
    safety_margin_us: 10_000,
};
const SEND: ObservedSend = ObservedSend {
    target: TARGET,
    leader: LEADER,
    send_us: 2_254_499,
    outcome: Outcome::Landed(Section::AfterAuction),
};

fn catalog() -> Result<ChainCatalog, glitch_chain::ProfileError> {
    let source = include_str!("../../glitch-chain/tests/fixtures/page.toml").replace(
        r#"{ kind = "priority_fee" }"#,
        r#"{ kind = "onchain_auction", handler = "0x0101010101010101010101010101010101010101", section = "before_public" }, { kind = "priority_fee" }"#,
    );
    ChainCatalog::from_toml([source.as_str()])
}

#[test]
fn compares_auction_cutoff_with_late_placement_and_retains_misses()
-> Result<(), Box<dyn std::error::Error>> {
    let catalog = catalog()?;
    let forecast = Forecast::new(&catalog, TARGET, DECISION, SCHEDULE, Some(TIMING))?;
    assert_eq!(
        forecast.cutoff(),
        Cutoff::Auction {
            send_by_us: 2_254_499
        }
    );
    let late = forecast.clone().compare(SEND)?;
    assert_eq!(late.sent_by_cutoff, Some(true));
    assert_eq!(
        late.observed.outcome,
        Outcome::Landed(Section::AfterAuction)
    );
    let miss = forecast.compare(ObservedSend {
        send_us: SEND.send_us + 1,
        outcome: Outcome::Missed,
        ..SEND
    })?;
    assert_eq!(miss.sent_by_cutoff, Some(false));
    assert_eq!(miss.observed.outcome, Outcome::Missed);
    Ok(())
}

#[test]
fn fresh_priority_round_uses_priority_intake() -> Result<(), Box<dyn std::error::Error>> {
    let forecast = Forecast::new(
        &catalog()?,
        TARGET,
        DECISION,
        ScheduledRound {
            auction_listed: false,
            ..SCHEDULE
        },
        Some(TIMING),
    )?;
    assert_eq!(
        forecast.cutoff(),
        Cutoff::Priority {
            send_by_us: 2_261_499
        }
    );
    Ok(())
}

#[test]
fn stale_schedule_keeps_priority_ordering_without_scoring_a_cutoff()
-> Result<(), Box<dyn std::error::Error>> {
    let stale = ScheduledRound {
        fetched_at_us: 1_000_000,
        ..SCHEDULE
    };
    let forecast = Forecast::new(&catalog()?, TARGET, DECISION, stale, None)?;
    assert_eq!(forecast.cutoff(), Cutoff::PriorityFallback);
    assert_eq!(
        forecast
            .compare(ObservedSend {
                leader: [5; 32],
                ..SEND
            })?
            .sent_by_cutoff,
        None
    );
    Ok(())
}

#[test]
fn same_height_in_a_later_round_cannot_reuse_schedule_timing_or_outcome()
-> Result<(), Box<dyn std::error::Error>> {
    let catalog = catalog()?;
    let later = RoundKey {
        round: TARGET.round + 1,
        ..TARGET
    };
    assert_eq!(
        Forecast::new(&catalog, later, DECISION, SCHEDULE, Some(TIMING)),
        Err(Error::RoundMismatch)
    );
    assert_eq!(
        Forecast::new(
            &catalog,
            later,
            DECISION,
            ScheduledRound {
                target: later,
                ..SCHEDULE
            },
            Some(TIMING)
        ),
        Err(Error::RoundMismatch)
    );
    let forecast = Forecast::new(&catalog, TARGET, DECISION, SCHEDULE, Some(TIMING))?;
    assert_eq!(
        forecast.compare(ObservedSend {
            target: later,
            ..SEND
        }),
        Err(Error::RoundMismatch)
    );
    Ok(())
}

#[test]
fn rejects_future_inputs_and_mismatched_leader() -> Result<(), Box<dyn std::error::Error>> {
    let catalog = catalog()?;
    assert_eq!(
        Forecast::new(
            &catalog,
            TARGET,
            DECISION,
            ScheduledRound {
                fetched_at_us: DECISION + 1,
                ..SCHEDULE
            },
            Some(TIMING)
        ),
        Err(Error::FutureInput)
    );
    assert_eq!(
        Forecast::new(
            &catalog,
            TARGET,
            DECISION,
            SCHEDULE,
            Some(LeaderTiming {
                available_at_us: DECISION + 1,
                ..TIMING
            })
        ),
        Err(Error::FutureInput)
    );
    assert_eq!(
        Forecast::new(
            &catalog,
            TARGET,
            DECISION,
            SCHEDULE,
            Some(LeaderTiming {
                leader: [4; 32],
                ..TIMING
            })
        ),
        Err(Error::LeaderMismatch)
    );
    let forecast = Forecast::new(&catalog, TARGET, DECISION, SCHEDULE, Some(TIMING))?;
    assert_eq!(
        forecast.compare(ObservedSend {
            leader: [4; 32],
            ..SEND
        }),
        Err(Error::LeaderMismatch)
    );
    Ok(())
}

#[test]
fn rejects_underflow_and_a_send_before_its_decision() -> Result<(), Box<dyn std::error::Error>> {
    let catalog = catalog()?;
    assert_eq!(
        Forecast::new(
            &catalog,
            TARGET,
            DECISION,
            SCHEDULE,
            Some(LeaderTiming {
                estimated_seal_us: 1,
                ..TIMING
            })
        ),
        Err(Error::CutoffUnderflow)
    );
    let forecast = Forecast::new(&catalog, TARGET, DECISION, SCHEDULE, Some(TIMING))?;
    assert_eq!(
        forecast.compare(ObservedSend {
            send_us: DECISION - 1,
            ..SEND
        }),
        Err(Error::SendBeforeDecision)
    );
    Ok(())
}

#[test]
fn rejects_missing_timing_and_unknown_or_unsupported_profiles()
-> Result<(), Box<dyn std::error::Error>> {
    let source = include_str!("../../glitch-chain/tests/fixtures/page.toml");
    let priority = ChainCatalog::from_toml([source])?;
    assert_eq!(
        Forecast::new(&priority, TARGET, DECISION, SCHEDULE, None),
        Err(Error::MissingTiming),
    );
    let cutoff = Forecast::new(&priority, TARGET, DECISION, SCHEDULE, Some(TIMING))?.cutoff();
    assert_eq!(
        cutoff,
        Cutoff::Priority {
            send_by_us: 2_261_499
        }
    );

    let outside = RoundKey {
        block: 200,
        ..TARGET
    };
    assert_eq!(
        Forecast::new(
            &priority,
            outside,
            DECISION,
            ScheduledRound {
                target: outside,
                ..SCHEDULE
            },
            None
        ),
        Err(Error::UnknownProfile),
    );

    let fcfs = source.replace(r#"{ kind = "priority_fee" }"#, r#"{ kind = "fcfs" }"#);
    let fcfs = ChainCatalog::from_toml([fcfs.as_str()])?;
    assert_eq!(
        Forecast::new(&fcfs, TARGET, DECISION, SCHEDULE, Some(TIMING)),
        Err(Error::UnsupportedOrdering),
    );
    Ok(())
}
