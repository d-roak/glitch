use super::*;

#[test]
fn matches_published_swap_math_exact_input_vectors() {
    // Uniswap v3-core v1.0.0, test/SwapMath.spec.ts, exact-input one-for-zero vectors.
    let start = BigUint::from(1u128 << 96);
    let amount = BigUint::from(10u128.pow(18));
    for (price, input, output, fee) in [
        (
            79_623_317_895_830_914_510_639_640_423u128,
            9_975_124_224_178_055u128,
            9_925_619_580_021_728u128,
            5_988_667_735_148u128,
        ),
        (
            250_541_448_375_047_931_186_413_801_569,
            999_400_000_000_000_000,
            666_399_946_655_997_866,
            600_000_000_000_000,
        ),
    ] {
        let result = step(
            &start,
            &price.into(),
            2 * 10u128.pow(18),
            600,
            Direction::OneForZero,
            &amount,
        );
        assert_eq!(result.input, input.into());
        assert_eq!(result.output, output.into());
        assert_eq!(result.fee, fee.into());
    }
}

#[test]
fn crosses_liquidity_and_stops_at_the_window_in_both_directions() -> RpcResult<()> {
    // Independently calculated from rational amount deltas at Q96 multiples.
    let q96 = BigUint::from(1u128 << 96);
    for (direction, first, last, expected_input, expected_output) in [
        (Direction::ZeroForOne, 2u32, 1u32, "102", "360"),
        (Direction::OneForZero, 4, 5, "603", "38"),
    ] {
        let path = Path {
            start: &q96 * 3u32,
            liquidity: 240,
            fee_pips: 3000,
            direction,
            boundaries: vec![
                Boundary {
                    sqrt_price: &q96 * first,
                    liquidity_net: 120,
                },
                Boundary {
                    sqrt_price: &q96 * last,
                    liquidity_net: 0,
                },
            ],
        };
        let depth = path.walk(None)?;
        let boundary = depth.get(1).ok_or(Failure::InvalidResponse)?;
        assert_eq!(boundary["amount_in_atomic"], expected_input);
        assert_eq!(boundary["amount_out_atomic"], expected_output);
        assert_eq!(
            boundary["pool_fee_atomic"],
            if direction.zero_for_one() { "2" } else { "3" }
        );
        let size = expected_input
            .parse::<u128>()
            .map_err(|_| Failure::InvalidResponse)?;
        assert_eq!(path.walk(Some(size))?.get("quote"), Some(boundary));
        assert_eq!(
            path.walk(Some(size + 1))?
                .get("reason")
                .and_then(Value::as_str),
            Some("tick_window_exhausted")
        );
    }
    Ok(())
}

#[test]
fn rejects_invalid_path_even_if_input_would_stop_early() {
    let q96 = BigUint::from(1u128 << 96);
    let path = Path {
        start: &q96 * 2u32,
        liquidity: 100,
        fee_pips: 3000,
        direction: Direction::ZeroForOne,
        boundaries: vec![Boundary {
            sqrt_price: q96,
            liquidity_net: 101,
        }],
    };
    assert_eq!(path.walk(Some(1)), Err(Failure::InvalidConfiguration));
}

#[test]
fn empty_range_can_lead_to_liquidity_without_charging_input() -> RpcResult<()> {
    let q96 = BigUint::from(1u128 << 96);
    let path = Path {
        start: &q96 * 2u32,
        liquidity: 0,
        fee_pips: 0,
        direction: Direction::OneForZero,
        boundaries: vec![
            Boundary {
                sqrt_price: &q96 * 3u32,
                liquidity_net: 120,
            },
            Boundary {
                sqrt_price: &q96 * 4u32,
                liquidity_net: 0,
            },
        ],
    };
    let response = path.walk(Some(120))?;
    let quote = response.get("quote").ok_or(Failure::InvalidResponse)?;
    assert_eq!(
        quote.get("amount_in_atomic").and_then(Value::as_str),
        Some("120")
    );
    assert_eq!(
        quote.get("amount_out_atomic").and_then(Value::as_str),
        Some("10")
    );
    assert_eq!(
        quote.get("pool_fee_atomic").and_then(Value::as_str),
        Some("0")
    );
    Ok(())
}
