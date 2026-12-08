use bigdecimal::BigDecimal as Dec;
use glitch_data::tick::order_flow::{
    Book, FlowError, Level, Snapshot, Trade, Window, order_flow, trade_flow,
};

fn level(price: i64, size: i64) -> Level {
    Level {
        price: price.into(),
        size: size.into(),
    }
}

fn quote(receipt_ms: u64, bid: Level, ask: Level) -> Snapshot<1> {
    Snapshot {
        receipt_ms,
        book: Book {
            bids: [bid],
            asks: [ask],
        },
    }
}

#[test]
fn quote_price_branches_use_the_correct_queue() -> Result<(), FlowError> {
    let window = Window::new(3000, 1000, 1000, 0)?;
    let previous = quote(1000, level(100, 2), level(110, 3));
    for (bid, ask, expected) in [
        (level(101, 5), level(110, 3), 5),
        (level(99, 5), level(110, 3), -2),
        (level(100, 5), level(110, 3), 3),
        (level(100, 2), level(111, 7), 3),
        (level(100, 2), level(109, 7), -7),
        (level(100, 2), level(110, 7), -4),
    ] {
        let depth = &bid.size + &ask.size;
        let result = order_flow(window, &[previous.clone(), quote(2000, bid, ask)])?
            .ok_or(FlowError::InvalidBook)?;
        assert!(result.approximate);
        assert_eq!(result.normalized_numerators, [Dec::from(2 * expected)]);
        assert_eq!(result.depth_denominator, depth);
    }
    Ok(())
}

#[test]
fn delay_and_missing_predecessor_fail_closed() -> Result<(), FlowError> {
    assert_eq!(
        Window::new(3000, 1000, 999, 0),
        Err(FlowError::InvalidWindow)
    );
    assert_eq!(
        Window::new(3000, 1000, 1019, 20),
        Err(FlowError::InvalidWindow)
    );
    assert_eq!(
        Window::new(1999, 1000, 1000, 0),
        Err(FlowError::InvalidWindow)
    );
    let window = Window::new(3020, 1000, 1020, 20)?;
    let start = quote(1000, level(100, 2), level(110, 3));
    let end = quote(2000, level(100, 4), level(110, 3));
    let future = quote(2001, level(120, 9), level(110, 3));
    assert_eq!(order_flow(window, std::slice::from_ref(&end))?, None);
    assert_eq!(
        order_flow(window, &[start.clone(), end.clone(), future])?,
        order_flow(window, &[start, end])?,
    );
    let crossed = quote(2000, level(120, 9), level(110, 3));
    assert_eq!(order_flow(window, &[crossed]), Err(FlowError::InvalidBook));
    Ok(())
}

#[test]
fn five_rank_changes_share_snapshot_mean_depth() -> Result<(), FlowError> {
    let window = Window::new(3000, 1000, 1000, 0)?;
    let snapshots = [1000, 1500, 2000].map(|receipt_ms| {
        let growth = i64::from(receipt_ms > 1000);
        Snapshot {
            receipt_ms,
            book: Book {
                bids: [
                    level(100, 1 + growth),
                    level(99, 1),
                    level(98, 1),
                    level(97, 1),
                    level(96, 1 + 2 * growth),
                ],
                asks: [
                    level(101, 1),
                    level(102, 1),
                    level(103, 1),
                    level(104, 1),
                    level(105, 1),
                ],
            },
        }
    });
    let result = order_flow(window, &snapshots)?.ok_or(FlowError::InvalidBook)?;
    assert_eq!(
        result.normalized_numerators,
        [20, 0, 0, 0, 40].map(Dec::from)
    );
    assert_eq!(result.depth_denominator, Dec::from(26));
    Ok(())
}

#[test]
fn trade_flow_counts_unknown_sides_and_ignores_outside_window() -> Result<(), FlowError> {
    let window = Window::new(3000, 1000, 1000, 0)?;
    let trade = |receipt_ms, side, size: i64| Trade {
        receipt_ms,
        side,
        size: size.into(),
    };
    let trades = [
        trade(1000, "B", 999),
        trade(2000, "A", 1),
        trade(2000, "B", 3),
        trade(2000, "buy", 100),
        trade(2001, "B", 999),
    ];
    let flow = trade_flow(window, &trades)?;
    assert_eq!(flow.unknown_side_count, 1);
    assert_eq!(flow.signed_volume(), Dec::from(2));
    assert_eq!(flow.classified_volume(), Dec::from(4));
    let mut reversed = trades;
    reversed.reverse();
    assert_eq!(trade_flow(window, &reversed)?, flow);
    let unknown_only = trade_flow(window, &[trade(2000, "?", 1)])?;
    assert_eq!(unknown_only.unknown_side_count, 1);
    assert_eq!(unknown_only.classified_volume(), Dec::from(0));
    assert_eq!(
        trade_flow(window, &[trade(2000, "B", 0)]),
        Err(FlowError::InvalidTrade)
    );
    Ok(())
}
