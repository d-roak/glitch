#![allow(clippy::unwrap_used)]

use glitch_journal::{Binding, Error, Intent, Journal, Market, Side, State};
use glitch_num::Dec;
use proptest::prelude::*;
use tempfile::tempdir;

#[derive(Debug, PartialEq, Eq)]
struct Identity {
    binding: Binding,
    client_id: String,
    instrument: String,
    side: Side,
    price: String,
    quantity: String,
    reduce_only: bool,
}

fn committed_identity(journal: &mut Journal, intent: &Intent) -> Result<Option<Identity>, Error> {
    let permit = journal.record_intent(intent)?;
    let intent = permit.intent();
    Ok(Some(Identity {
        binding: permit.binding().clone(),
        client_id: intent.client_id().to_owned(),
        instrument: intent.instrument().to_owned(),
        side: intent.side(),
        price: intent.price().to_canonical_string(),
        quantity: intent.quantity().to_canonical_string(),
        reduce_only: intent.reduce_only(),
    }))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn permit_binds_the_committed_intent_and_cannot_be_reissued(
        suffix in any::<u32>(),
        price in 1u32..1_000_000,
        quantity in 1u32..1_000,
        buy in any::<bool>(),
        reduce_only in any::<bool>(),
    ) {
        let binding = Binding::new(Market::Hyperliquid, "testnet", "synthetic account").unwrap();
        let root = tempdir().unwrap();
        let path = root.path().join("journal.sqlite3");
        let client_id = format!("client-{suffix}");
        let side = if buy { Side::Buy } else { Side::Sell };
        let price = price.to_string();
        let quantity = quantity.to_string();
        let intent = Intent::new(
            &client_id,
            "BTC",
            side,
            Dec::parse(&price).unwrap(),
            Dec::parse(&quantity).unwrap(),
            reduce_only,
        )
        .unwrap();

        let mut journal = Journal::open(&path, &binding).unwrap();
        let evidence = committed_identity(&mut journal, &intent).unwrap();
        let expected = Identity {
            binding: binding.clone(),
            client_id: client_id.clone(),
            instrument: "BTC".into(),
            side,
            price,
            quantity,
            reduce_only,
        };
        prop_assert_eq!(evidence, Some(expected));
        drop(journal);

        let mut journal = Journal::open(&path, &binding).unwrap();
        prop_assert_eq!(journal.history(&client_id).unwrap(), [State::Pending]);
        prop_assert!(matches!(committed_identity(&mut journal, &intent), Err(Error::Duplicate)));
        prop_assert_eq!(journal.history(&client_id).unwrap(), [State::Pending]);
    }
}
