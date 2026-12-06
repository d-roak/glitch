//! Fixed synthetic fee and liquidity checks for the lab launcher.

use glitch_polymarket::{
    Book, Decimal, Error, Level, Market, MarketSpec, QuoteTime, Side, complete_set, estimate_buy,
};
use serde_json::{Value, json};

const NOW: u64 = 20_000;

fn book(market: &Market, side: Side, size: Decimal) -> Result<Book, Box<dyn std::error::Error>> {
    Ok(Book::new(
        market.spec().condition_id.clone(),
        market.token_for(side).into(),
        NOW,
        NOW,
        vec![],
        vec![Level::new("0.49".parse()?, size)?],
    )?)
}

pub(crate) fn report() -> Result<String, Box<dyn std::error::Error>> {
    let mut cases = Vec::new();
    let mut checks_passed = true;
    let shares = Decimal::from(5_u8);
    let time = QuoteTime {
        now_ms: NOW,
        max_age_ms: 0,
    };
    for asset in ["BTC", "ETH", "SOL"] {
        for interval in [300, 900, 3600, 14400] {
            for (rate, expected_fee, expected_plan) in [
                ("0.07", "0.08747", false),
                ("0.05", "0.06248", false),
                ("0.01", "0.01250", true),
            ] {
                let hourly = interval == 3600;
                let id = cases.len() + 1;
                let market = Market::new(MarketSpec {
                    asset: asset.into(),
                    condition_id: format!("0x{id:064x}"),
                    up_token: (id * 2).to_string(),
                    down_token: (id * 2 + 1).to_string(),
                    start_ms: 0,
                    end_ms: interval * 1000,
                    strike: Decimal::from(100_u8),
                    oracle: if hourly {
                        "binance_candle"
                    } else {
                        "chainlink_twap60"
                    }
                    .into(),
                    twap_seconds: if hourly { 0 } else { 60 },
                    rule_hash: format!("{id:064x}"),
                    tick_size: "0.01".parse()?,
                    min_shares: shares,
                    fee_rate: rate.parse()?,
                    fee_exponent: 1,
                    up_inclusive: true,
                })?;
                let up = book(&market, Side::Up, shares)?;
                let down = book(&market, Side::Down, shares)?;
                let thin = book(&market, Side::Down, Decimal::from(4_u8))?;
                let estimate = estimate_buy(&market, &up, shares, time)?;
                let plan = complete_set(&market, &up, &down, shares, Decimal::from(0_u8), time)?;
                let insufficient_depth_rejected = matches!(
                    complete_set(&market, &up, &thin, shares, Decimal::from(0_u8), time),
                    Err(Error::Depth)
                );
                let live_eligible = plan.as_ref().is_some_and(|plan| plan.live_eligible());
                let atomic = plan.as_ref().is_some_and(|plan| plan.atomic());
                let passed = estimate.fee == expected_fee.parse::<Decimal>()?
                    && plan.is_some() == expected_plan
                    && insufficient_depth_rejected
                    && !live_eligible
                    && !atomic;
                checks_passed &= passed;
                cases.push(json!({
                    "asset": asset,
                    "interval_seconds": interval,
                    "fee_rate": rate,
                    "fee_per_leg": estimate.fee.to_string(),
                    "cost_per_leg": estimate.total_cost.to_string(),
                    "plan_accepted": plan.is_some(),
                    "insufficient_depth_rejected": insufficient_depth_rejected,
                    "live_eligible": live_eligible,
                    "atomic": atomic,
                    "checks_passed": passed,
                }));
            }
        }
    }

    let report: Value = json!({
        "schema_version": 1,
        "study": "native-synthetic-binary-fee-depth",
        "evidence": "synthetic_accounting_only",
        "checks_passed": checks_passed,
        "live_eligible": false,
        "realized_pnl": null,
        "observed_market_opportunities": null,
        "cases": cases,
    });
    Ok(serde_json::to_string_pretty(&report)? + "\n")
}
