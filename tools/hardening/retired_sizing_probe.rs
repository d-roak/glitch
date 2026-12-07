use std::str::FromStr;
use std::sync::Arc;

use glitch_core::Side;
use glitch_risk::{
    AccountState, CircuitBreaker, CircuitBreakerConfig, IntentKind, Limits, OrderIntent,
    PositionMonitor, RiskEnvelope, RiskService, RiskViolation, SizeSpec, Tif,
};
use rust_decimal::Decimal;
use tokio::sync::Mutex;

#[tokio::main]
async fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [percent, max_position] = args.as_slice() else {
        panic!("expected percent and position cap");
    };
    let percent = Decimal::from_str(percent).unwrap();
    let cap = Decimal::from_str(max_position).unwrap();
    let state = AccountState::new(
        Decimal::from(10_000),
        Arc::new(Mutex::new(PositionMonitor::new())),
    );
    state
        .register_strategy("synthetic".into(), RiskEnvelope::default())
        .await;
    let service = RiskService::new(
        Limits {
            max_position_usd: cap,
            max_open_positions: 100,
            max_daily_loss_usd: Decimal::from(10_000),
        },
        CircuitBreaker::new(CircuitBreakerConfig {
            drawdown_pct: Decimal::from(99),
            concentration_pct: Decimal::from(99),
            bankroll_usd: Decimal::from(10_000),
        }),
    );
    let intent = OrderIntent {
        strategy_id: "synthetic".into(),
        asset: "BTC".into(),
        side: Side::Buy,
        size: SizeSpec::PctPortfolio {
            value: percent / Decimal::from(100),
        },
        leverage: None,
        kind: IntentKind::OpenPosition,
        venue_hint: None,
        limit: Some(Decimal::from(100)),
        time_in_force: Tif::Gtc,
    };
    match service.check(&intent, &state).await {
        Ok(()) => println!("accepted"),
        Err(RiskViolation::PositionSizeExceeded { .. }) => println!("position_cap"),
        Err(error) => panic!("unexpected risk result: {error}"),
    }
}
