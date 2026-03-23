use glitch_data_polymarket::rest::GammaClient;
use glitch_data_polymarket::types::EventQuery;

#[tokio::test]
async fn test_fetch_active_events_from_gamma_api() {
    let gamma = GammaClient::new();
    let events = gamma
        .get_events(&EventQuery {
            active: Some(true),
            closed: Some(false),
            order: Some("volume".into()),
            ascending: Some(false),
            limit: Some(3),
            ..Default::default()
        })
        .await
        .expect("failed to fetch events from Gamma API");

    assert!(!events.is_empty(), "should return at least one event");

    let first = &events[0];
    assert!(!first.title.is_empty(), "event should have a title");
    assert!(!first.markets.is_empty(), "event should have markets");

    let market = &first.markets[0];
    assert!(!market.id.is_empty(), "market should have an id");
    assert!(
        !market.clob_token_ids.is_empty(),
        "market should have clob_token_ids, got: {:?}",
        market.clob_token_ids
    );

    eprintln!("Event: {}", first.title);
    eprintln!("Market: {} ({})", market.question, market.id);
    eprintln!("Token IDs: {:?}", market.clob_token_ids);
    eprintln!("enableOrderBook: {}", market.enable_order_book);
}

#[tokio::test]
async fn test_fetch_crypto_events_by_tag() {
    let gamma = GammaClient::new();
    let events = gamma
        .get_events(&EventQuery {
            active: Some(true),
            closed: Some(false),
            order: Some("volume".into()),
            ascending: Some(false),
            limit: Some(5),
            tag_slug: Some("crypto".into()),
            ..Default::default()
        })
        .await
        .expect("failed to fetch crypto events");

    assert!(!events.is_empty(), "should return crypto events");

    for event in &events {
        eprintln!("Crypto event: {}", event.title);
    }
}
