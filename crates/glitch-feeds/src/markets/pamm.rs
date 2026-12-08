use super::{Dec, MINUTE, ROUND, Result, Value, freshness, json, ranking_row, sample_times, text};

struct Fixture {
    size: &'static str,
    bid_cents: i64,
    ask_cents: i64,
}

const VENUE_A: [Fixture; 5] = [
    Fixture {
        size: "0.01",
        bid_cents: 249_800,
        ask_cents: 250_200,
    },
    Fixture {
        size: "0.1",
        bid_cents: 249_700,
        ask_cents: 250_300,
    },
    Fixture {
        size: "1",
        bid_cents: 249_550,
        ask_cents: 250_500,
    },
    Fixture {
        size: "10",
        bid_cents: 248_750,
        ask_cents: 251_600,
    },
    Fixture {
        size: "100",
        bid_cents: 237_400,
        ask_cents: 263_400,
    },
];

const VENUE_B: [Fixture; 4] = [
    Fixture {
        size: "0.01",
        bid_cents: 249_900,
        ask_cents: 250_400,
    },
    Fixture {
        size: "0.1",
        bid_cents: 249_750,
        ask_cents: 250_450,
    },
    Fixture {
        size: "1",
        bid_cents: 249_600,
        ask_cents: 250_600,
    },
    Fixture {
        size: "10",
        bid_cents: 248_300,
        ask_cents: 251_900,
    },
];

pub(super) fn quote_history(
    venue: &str,
    now: i64,
    latest: i64,
    size: Dec,
    window: i64,
    mid: Dec,
) -> Result<(Value, Option<(Dec, Value)>)> {
    let fixtures: &[Fixture] = match venue {
        "mock-pamm-a" => &VENUE_A,
        "mock-pamm-b" => &VENUE_B,
        _ => return Err("unknown mock pAMM quote venue".into()),
    };
    let mut matched = None;
    for fixture in fixtures {
        if Dec::parse(fixture.size)?.compare(&size).is_eq() {
            matched = Some(fixture);
            break;
        }
    }

    let mut ranking = None;
    let cents = Dec::parse("100")?;
    let points = sample_times(latest, window)
        .map(|time| {
            let Some(fixture) = matched else {
                return Ok(json!({
                    "sample_time_ms": time,
                    "bid": super::unsupported(), "ask": super::unsupported(),
                }));
            };
            let status = freshness(time, if time == latest { now } else { time });
            let (bid, ask) = if status == "ok" {
                let shift = (time / MINUTE).rem_euclid(61) * 10;
                let price = |value: i64| -> Result<Dec> {
                    Ok(Dec::parse(&(value + shift).to_string())?.div_round(&cents, -2, ROUND)?)
                };
                let bid = price(fixture.bid_cents)?;
                let ask = price(fixture.ask_cents)?;
                if time == latest {
                    ranking = Some(ranking_row(venue, time, bid, ask, mid)?);
                }
                (
                    json!({"status": "ok", "price": text(bid)}),
                    json!({"status": "ok", "price": text(ask)}),
                )
            } else {
                (json!({"status": status}), json!({"status": status}))
            };
            Ok(json!({
                "sample_time_ms": time, "source_time_ms": time, "time_basis": "synthetic_quote",
                "bid": bid, "ask": ask,
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    let series = json!({
        "venue": venue, "points": points,
        "fee": { "kind": "synthetic_inclusive",
            "label": "MOCK pAMM quote · pool fee included in fixture price · excludes gas" },
    });
    Ok((series, ranking))
}
