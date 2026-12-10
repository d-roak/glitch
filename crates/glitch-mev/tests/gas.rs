use glitch_mev::*;
use proptest::prelude::*;

proptest! {
    #[test]
    fn billing_properties(price in any::<u64>(), first in any::<u64>(), second in any::<u64>(), used in any::<u64>()) {
        let lower = first.min(second);
        let higher = first.max(second);
        let price = u128::from(price);
        let checked = |billing, limit| {
            tx_cost(billing, limit, used, price).map_err(|error| TestCaseError::fail(error.to_string()))
        };
        let lower_limit_cost = checked(GasBilling::Limit, lower)?;
        let higher_limit_cost = checked(GasBilling::Limit, higher)?;
        prop_assert!(lower_limit_cost <= higher_limit_cost);
        prop_assert_eq!(
            checked(GasBilling::Used, lower)?,
            checked(GasBilling::Used, higher)?
        );
    }
}

#[test]
fn rejects_billing_overflow() {
    assert_eq!(
        tx_cost(GasBilling::Limit, 2, 1, u128::MAX),
        Err(Reject::Overflow)
    );
}

#[test]
fn forwarding_golden() -> Result<(), Reject> {
    assert_eq!(forwarded_gas(1_000, 0)?, 1_000);
    assert_eq!(forwarded_gas(1_000, 1)?, 1_016);
    assert_eq!(forwarded_gas(1_000, 4)?, 1_066);
    assert_eq!(forwarded_gas(u64::MAX, 1), Err(Reject::Overflow));
    Ok(())
}

const CHAIN: u64 = 900_002;
const BLOCK: u64 = 100;
const PROFILE: &str = include_str!("../../glitch-chain/tests/fixtures/page.toml");
const INTRINSIC: CallIntrinsic = CallIntrinsic {
    transaction: 21_000,
    zero_byte: 4,
    nonzero_byte: 16,
};
const FEES: Fees = Fees::Type2 {
    base: 100,
    blocks_ahead: 1,
    tip: 3,
    fee_cap: 130,
};

fn candidate(
    catalog: &glitch_chain::ChainCatalog,
) -> Result<Candidate<'static>, Box<dyn std::error::Error>> {
    let mut profile_hash = [0; 32];
    hex::decode_to_slice(catalog.at(CHAIN, BLOCK)?.hash().as_str(), &mut profile_hash)?;
    Ok(Candidate {
        key: ModelKey {
            chain_id: CHAIN,
            profile_hash,
            venue: [2; 20],
            code_hash: [3; 32],
            shape: PathShape {
                ticks_crossed: 4,
                bitmap_words_read: 1,
                resting_orders_matched: 0,
                hops: 2,
            },
            warmth: Warmth::Cold,
        },
        call_depth: 4,
        calldata: &[0, 1],
        access_list_storage_keys: &[1],
        simulated_profit: 100_000,
        simulated_billed_gas: 22_000,
    })
}

fn table(key: ModelKey) -> Result<GasTable, Reject> {
    let mut table = GasTable::default();
    let mut frames = vec![1_000; 999];
    frames.push(7_000);
    table.insert_capture(key, &frames)?;
    Ok(table)
}

#[test]
fn quote_rejects_and_records_missing_model_limit_and_fee_cap()
-> Result<(), Box<dyn std::error::Error>> {
    use glitch_chain::ChainCatalog;
    let document = PROFILE.replace(
        "tx_gas = 10000, block_gas = 20000",
        "tx_gas = 26386, block_gas = 30000",
    );
    let catalog = ChainCatalog::from_toml([document.as_str()])?;
    let low_limit = document.replace("tx_gas = 26386", "tx_gas = 26385");
    let low_catalog = ChainCatalog::from_toml([low_limit.as_str()])?;
    let mut original = candidate(&catalog)?;
    let table = table(original.key)?;
    let key = original.key;
    original.key.code_hash = [4; 32];
    let row = evaluate(&original, &catalog, BLOCK, INTRINSIC, FEES, &table);
    assert_eq!(row.key, original.key);
    assert_eq!(row.quote, Err(Reject::NoGasModel));
    original.key = key;
    original.key.warmth = Warmth::Preheated;
    assert_eq!(
        evaluate(&original, &catalog, BLOCK, INTRINSIC, FEES, &table).quote,
        Err(Reject::NoGasModel)
    );
    original.key = key;
    assert_eq!(
        evaluate(&original, &low_catalog, BLOCK, INTRINSIC, FEES, &table).quote,
        Err(Reject::ProfileMismatch)
    );
    assert_eq!(
        evaluate(&original, &catalog, BLOCK - 1, INTRINSIC, FEES, &table).quote,
        Err(Reject::UnknownProfile)
    );
    let low_candidate = candidate(&low_catalog)?;
    assert_eq!(
        evaluate(&low_candidate, &low_catalog, BLOCK, INTRINSIC, FEES, &table).quote,
        Err(Reject::NoGasModel)
    );
    let low_table = self::table(low_candidate.key)?;
    assert_eq!(
        evaluate(
            &low_candidate,
            &low_catalog,
            BLOCK,
            INTRINSIC,
            FEES,
            &low_table
        )
        .quote,
        Err(Reject::OverTxGasLimit)
    );
    let fees = Fees::Type2 {
        base: 100,
        blocks_ahead: 1,
        tip: 3,
        fee_cap: 125,
    };
    assert_eq!(
        evaluate(&original, &catalog, BLOCK, INTRINSIC, fees, &table).quote,
        Err(Reject::FeeCapBelowProjectedBase)
    );
    Ok(())
}

#[test]
fn prices_and_compares_shadow_metering() -> Result<(), Box<dyn std::error::Error>> {
    use glitch_chain::ChainCatalog;
    let document = PROFILE.replace(
        "tx_gas = 10000, block_gas = 20000",
        "tx_gas = 26386, block_gas = 30000",
    );
    let catalog = ChainCatalog::from_toml([document.as_str()])?;
    let limit_candidate = candidate(&catalog)?;
    let limit_table = table(limit_candidate.key)?;
    let quote = evaluate(
        &limit_candidate,
        &catalog,
        BLOCK,
        INTRINSIC,
        FEES,
        &limit_table,
    )
    .quote?;
    assert_eq!(
        quote.pricing,
        Pricing::Type2 {
            max_fee: 129,
            tip: 3
        }
    );
    assert_eq!(quote.pricing.price_per_gas(128)?, 129);
    assert_eq!(quote.gas_limit, 26_386);
    assert_eq!(quote.estimated_cost, 26_386 * 129);
    assert_eq!(quote.priority_cost, Some(26_386 * 3));
    assert_eq!(quote.profit_per_gas, 3);

    let observed = quote.observe(
        GasObservation::Landed {
            receipt_gas_used: quote.gas_limit,
            effective_price: 103,
        },
        23_000,
    )?;
    assert_eq!(observed.receipt_gas_used, Some(26_386));
    assert_eq!(observed.traced_gas, 23_000);
    assert_eq!(observed.traced_headroom, 3_386);
    assert_eq!(observed.billed_unused_gas, 3_386);
    assert_eq!(observed.cost, 26_386 * 103);

    let used_document =
        document.replace(r#"kind = "limit""#, r#"kind = "used", refunds = "enabled""#);
    let used_catalog = ChainCatalog::from_toml([used_document.as_str()])?;
    let used_candidate = candidate(&used_catalog)?;
    let used_table = table(used_candidate.key)?;
    let used = evaluate(
        &used_candidate,
        &used_catalog,
        BLOCK,
        INTRINSIC,
        FEES,
        &used_table,
    )
    .quote?;
    let simulated = used.observe(
        GasObservation::Simulated {
            billed_gas: 22_000,
            base_fee: 100,
        },
        23_000,
    )?;
    assert_eq!(simulated.receipt_gas_used, None);
    assert_eq!(simulated.billed_unused_gas, 0);
    assert_eq!(simulated.cost, 22_000 * 103);
    assert_eq!(
        quote.observe(
            GasObservation::Landed {
                receipt_gas_used: 23_000,
                effective_price: 103
            },
            23_000
        ),
        Err(Reject::InvalidMetering)
    );
    let overrun = quote.observe(
        GasObservation::Simulated {
            billed_gas: 27_000,
            base_fee: 100,
        },
        27_000,
    )?;
    assert_eq!(overrun.traced_headroom, -614);
    assert_eq!(overrun.billed_unused_gas, 0);
    Ok(())
}

#[test]
fn rejects_wrong_envelope_and_sparse_capture() -> Result<(), Box<dyn std::error::Error>> {
    let document = PROFILE.replace(
        "tx_gas = 10000, block_gas = 20000",
        "tx_gas = 26386, block_gas = 30000",
    );
    let catalog = glitch_chain::ChainCatalog::from_toml([document.as_str()])?;
    let candidate = candidate(&catalog)?;
    let mut table = table(candidate.key)?;
    assert_eq!(
        table.insert_capture(candidate.key, &[1_000; 999]),
        Err(Reject::InvalidTraceCapture)
    );
    assert_eq!(
        evaluate(
            &candidate,
            &catalog,
            BLOCK,
            INTRINSIC,
            Fees::Legacy { gas_price: 10 },
            &table
        )
        .quote,
        Err(Reject::InvalidFeeRules)
    );
    Ok(())
}

#[test]
fn ledger_retains_rejections_and_links_observations_after_reopen()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let document = PROFILE.replace(
        "tx_gas = 10000, block_gas = 20000",
        "tx_gas = 30000, block_gas = 30000",
    );
    let catalog = glitch_chain::ChainCatalog::from_toml([document.as_str()])?;
    let mut candidate = candidate(&catalog)?;
    candidate.simulated_profit = i128::MAX;
    let ledger = GasLedger::new(directory.path());
    let rejection = evaluate(
        &candidate,
        &catalog,
        BLOCK,
        INTRINSIC,
        FEES,
        &GasTable::default(),
    );
    let rejected = ledger.record_evaluation([1; 32], rejection)?;
    let table = table(candidate.key)?;
    let accepted = ledger.record_evaluation(
        [2; 32],
        evaluate(&candidate, &catalog, BLOCK, INTRINSIC, FEES, &table),
    )?;
    let retry = ledger.record_evaluation(
        [2; 32],
        evaluate(&candidate, &catalog, BLOCK, INTRINSIC, FEES, &table),
    )?;
    assert_eq!(accepted, retry);
    drop(ledger);

    let ledger = GasLedger::new(directory.path());
    let denied = ledger.read_evaluation(&rejected)?;
    assert_eq!(denied.candidate_id, [1; 32]);
    assert_eq!(denied.evaluation.quote, Err(Reject::NoGasModel));
    assert_eq!(denied.evaluation.simulated_profit, i128::MAX);
    let quote = ledger.read_evaluation(&accepted)?.evaluation.quote?;
    let input = GasObservation::Landed {
        receipt_gas_used: quote.gas_limit,
        effective_price: quote.pricing.price_per_gas(100)?,
    };
    assert!(matches!(
        ledger.observe([3; 32], &rejected, input, 23_000),
        Err(LedgerError::RejectedEvaluation(Reject::NoGasModel))
    ));
    let digest = ledger.observe([3; 32], &accepted, input, 23_000)?;
    let entry = ledger.read_observation(&digest)?;
    assert_eq!(entry.evaluation_digest, accepted);
    assert_eq!(entry.observation_id, [3; 32]);
    let shadow = entry.comparison?;
    assert_eq!(shadow.receipt_gas_used, Some(quote.gas_limit));
    assert_eq!(shadow.traced_gas, 23_000);
    assert_eq!(shadow.billed_unused_gas, quote.gas_limit - 23_000);

    let invalid = ledger.observe([4; 32], &accepted, input, quote.gas_limit + 1)?;
    assert_eq!(
        ledger.read_observation(&invalid)?.comparison,
        Err(Reject::InvalidMetering)
    );
    assert!(ledger.read_evaluation(&digest).is_err());
    Ok(())
}
