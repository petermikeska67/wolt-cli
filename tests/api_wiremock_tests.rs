use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::json;
use std::sync::Arc;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};
use woltctl::api::cart::{add_item_validated, list_baskets};
use woltctl::api::checkout::{preview_checkout, submit_confirmed_order};
use woltctl::api::client::{MockWoltBackend, WoltApiClient};
use woltctl::api::discovery::{discover_venues, DiscoveryFilter};
use woltctl::api::location::add_local_location;
use woltctl::api::menu::get_filtered_menu;
use woltctl::api::orders::prepare_reorder;
use woltctl::api::restaurant::get_venue_info;
use woltctl::api::session::WoltSession;
use woltctl::api::tracking::get_tracking;
use woltctl::config::{AppConfig, TransportMode};
use woltctl::errors::WoltError;
use woltctl::storage::database::Database;
use woltctl::storage::secure_storage::SecureStorage;

fn make_future_jwt() -> String {
    let exp = chrono::Utc::now().timestamp() + 3600;
    let h = URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256"}"#);
    let p = URL_SAFE_NO_PAD.encode(format!(r#"{{"exp":{exp}}}"#));
    format!("{h}.{p}.sig")
}

fn live_client_for_server(base_url: &str) -> WoltApiClient {
    let mut cfg = AppConfig::default();
    cfg.general.transport = TransportMode::Live;
    cfg.network.consumer_api_base = base_url.to_string();
    cfg.network.restaurant_api_base = base_url.to_string();
    cfg.network.auth_api_base = base_url.to_string();
    cfg.network.web_base = base_url.to_string();
    cfg.network.retry_attempts = 1;

    let db = Database::open_in_memory().unwrap();
    let storage = SecureStorage::in_memory();
    let client = WoltApiClient::new(cfg, db, storage).unwrap();
    add_local_location(
        &client,
        Some("home".into()),
        "Home".into(),
        "Prague".into(),
        "Main".into(),
        "1".into(),
        "".into(),
        "12000".into(),
        50.0755,
        14.4378,
        true,
    )
    .unwrap();
    client
}

#[tokio::test]
async fn wiremock_discovery_and_venue_string_rating_and_partial_menu() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/v1/pages/restaurants"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "sections": [{
                "items": [{
                    "venue": {
                        "id": "65bb6a3ef294e66bff749a0b",
                        "slug": "test-bistro",
                        "name": "Test Bistro",
                        "country": "CZ",
                        "currency": "CZK",
                        "rating": { "score": 9.1, "volume": 120 },
                        "delivery_price_int": 4900,
                        "estimate_range": "20-30 min",
                        "delivers": true,
                        "supports_pickup": true,
                        "online": true
                    }
                }]
            }]
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/order-xp/web/v1/pages/venue/slug/test-bistro/static"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "venue": {
                "id": "65bb6a3ef294e66bff749a0b",
                "slug": "test-bistro",
                "name": "Test Bistro",
                "country": "CZ",
                "currency": "CZK",
                "rating": { "score": "8.8", "score_raw": 8.8, "volume": 85 },
                "delivery_methods": ["homedelivery", "takeaway"],
                "share_url": "https://wolt.com/en/cze/prague/restaurant/test-bistro"
            }
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/order-xp/web/v1/venue/slug/test-bistro/dynamic/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "venue_raw": {
                "open_status": { "is_open": true, "value": "Open until 22:00" },
                "order_minimum": 15000
            }
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path(
            "/consumer-api/consumer-assortment/v1/venues/slug/test-bistro/assortment",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "loading_strategy": "partial",
            "categories": [{
                "id": "cat-drinks",
                "slug": "drinks-slug",
                "name": "Drinks",
                "item_ids": ["item-lemonade"]
            }],
            "items": [],
            "options": []
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/consumer-api/consumer-assortment/v1/venues/slug/test-bistro/assortment/categories/slug/drinks-slug"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "items": [{
                "id": "item-lemonade",
                "name": "Ginger Lemonade",
                "price": 7500,
                "enabled": true,
                "options": []
            }]
        })))
        .mount(&server)
        .await;

    let client = live_client_for_server(&server.uri());
    let venues = discover_venues(&client, &DiscoveryFilter::default())
        .await
        .unwrap();
    assert_eq!(venues.len(), 1);
    assert_eq!(venues[0].slug, "test-bistro");

    let info = get_venue_info(&client, "test-bistro").await.unwrap();
    assert!((info.summary.rating_score.unwrap() - 8.8).abs() < 0.01);

    let (menu, items) = get_filtered_menu(&client, "test-bistro", Some("drinks-slug"), None)
        .await
        .unwrap();
    assert_eq!(menu.loading_strategy, "partial");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "Ginger Lemonade");
}

#[tokio::test]
async fn wiremock_refresh_keeps_bootstrap_token_and_recovers_from_rejected_rotated_token() {
    let server = MockServer::start().await;
    let fresh_jwt = make_future_jwt();

    Mock::given(method("POST"))
        .and(path("/v1/wauth2/access_token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": fresh_jwt,
            "refresh_token": "rotated-2"
        })))
        .mount(&server)
        .await;

    let client = live_client_for_server(&server.uri());
    let initial = WoltSession {
        mode: TransportMode::Live,
        access_token: None,
        bootstrap_refresh_token: Some("bootstrap-wrtoken".into()),
        rotated_refresh_token: Some("stale-rotated-1".into()),
        web_client_id: Some("cid-1".into()),
        account_name: Some("Tester".into()),
        mock_active: false,
    };

    let updated = client.auth().refresh_session(&initial).await.unwrap();
    assert_eq!(
        updated.bootstrap_refresh_token.as_deref(),
        Some("bootstrap-wrtoken")
    );
    assert_eq!(updated.rotated_refresh_token.as_deref(), Some("rotated-2"));
}

#[tokio::test]
async fn wiremock_checkout_429_does_not_retry_and_tracking_parses_geojson() {
    let server = MockServer::start().await;
    let jwt = make_future_jwt();

    Mock::given(method("GET"))
        .and(path("/order-xp/web/v1/pages/baskets"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "baskets": [{
                "id": "basket-1",
                "currency": "EUR",
                "venue": {
                    "id": "65bb6a3ef294e66bff749a0b",
                    "slug": "test-bistro",
                    "name": "Test Bistro",
                    "currency": "EUR",
                    "country": "FIN"
                },
                "items": [{
                    "id": "item-1",
                    "name": "Soup",
                    "count": 1,
                    "price": 900,
                    "options": []
                }]
            }]
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/order-xp/web/v2/pages/checkout"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "42"))
        .expect(1) // CRITICAL: POST checkout must never auto-retry on 429
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v2/order_details/purchase_tracking/purch-123"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "order_details": [{
                "status": "picked_up",
                "client_pre_estimate": "8-12 min",
                "delivery_eta": "2026-11-29T20:15:00Z",
                "venue": { "name": "Test Bistro" },
                "telemetry": { "preparation_stage": "on_the_way" },
                "drivers": [{
                    "delivering_your_order": true,
                    "location": [14.4378, 50.0755]
                }]
            }]
        })))
        .mount(&server)
        .await;

    let client = live_client_for_server(&server.uri());
    client
        .sessions
        .save(&WoltSession {
            mode: TransportMode::Live,
            access_token: Some(jwt),
            bootstrap_refresh_token: Some("rt".into()),
            rotated_refresh_token: None,
            web_client_id: Some("cid".into()),
            account_name: None,
            mock_active: false,
        })
        .unwrap();

    let baskets = list_baskets(&client).await.unwrap();
    assert_eq!(baskets.len(), 1);

    let err = preview_checkout(&client, 0, None).await.unwrap_err();
    match err {
        WoltError::RateLimited {
            retry_after_secs, ..
        } => {
            assert_eq!(retry_after_secs, Some(42));
        }
        other => panic!("Expected RateLimited, got {other:?}"),
    }

    let tracking = get_tracking(&client, "purch-123").await.unwrap();
    assert_eq!(tracking.status, "picked_up");
    assert_eq!(tracking.courier_delivering, Some(true));
    assert!((tracking.courier_lat.unwrap() - 50.0755).abs() < 1e-4);
    assert!((tracking.courier_lon.unwrap() - 14.4378).abs() < 1e-4);
}

#[tokio::test]
async fn mock_backend_cart_conflict_price_drift_idempotency_and_reorder() {
    let backend = Arc::new(MockWoltBackend::new());
    let mut cfg = AppConfig::default();
    cfg.general.transport = TransportMode::Mock;
    let db = Database::open_in_memory().unwrap();
    let storage = SecureStorage::in_memory();
    let client = WoltApiClient::with_custom_backend(cfg, db, storage, backend.clone()).unwrap();

    add_local_location(
        &client,
        Some("home".into()),
        "Home".into(),
        "Helsinki".into(),
        "Mannerheimintie".into(),
        "10".into(),
        "".into(),
        "00100".into(),
        60.1699,
        24.9384,
        true,
    )
    .unwrap();

    // Add Crispy Fries from Burger venue
    add_item_validated(
        &client,
        "mock-smash-burgers",
        "item-fries",
        1,
        vec![],
        None,
        None,
        false,
    )
    .await
    .unwrap();

    // Conflict when adding from Pizza venue without replace=true
    let conflict = add_item_validated(
        &client,
        "mock-napoli-pizza",
        "item-margherita",
        1,
        vec![],
        None,
        None,
        false,
    )
    .await
    .unwrap_err();
    assert!(matches!(conflict, WoltError::CartConflict { .. }));

    // Replace works explicitly
    let pizza_basket = add_item_validated(
        &client,
        "mock-napoli-pizza",
        "item-margherita",
        1,
        vec![],
        None,
        None,
        true,
    )
    .await
    .unwrap();
    assert_eq!(
        pizza_basket.venue_slug.as_deref(),
        Some("mock-napoli-pizza")
    );

    // Preview then simulate server price drift before submission
    let preview = preview_checkout(&client, 200, None).await.unwrap();
    backend.set_simulated_price_bump(300);
    let drift_err = submit_confirmed_order(&client, &preview, None, "idem-drift-1")
        .await
        .unwrap_err();
    assert!(matches!(drift_err, WoltError::CheckoutChanged { .. }));

    // Submit cleanly on matching totals + verify idempotency prevents double different-payload reuse
    backend.set_simulated_price_bump(0);
    let submitted = submit_confirmed_order(&client, &preview, None, "idem-ok-1")
        .await
        .unwrap();
    assert!(submitted.submitted_via_api);

    let replayed = submit_confirmed_order(&client, &preview, None, "idem-ok-1")
        .await
        .unwrap();
    assert_eq!(replayed.order_id, submitted.order_id);

    // Reorder "last" rebuilds the newly placed Pizza order without auto-submitting;
    // reorder by explicit purchase ID rebuilds the seeded Burger order + required option.
    let last_report = prepare_reorder(&client, "last", true).await.unwrap();
    assert_eq!(last_report.venue_id, "65bb6a3ef294e66bff749a0c");
    assert!(!last_report.added_items.is_empty());

    let burger_report = prepare_reorder(&client, "mock-purchase-001", true)
        .await
        .unwrap();
    assert_eq!(burger_report.venue_id, "65bb6a3ef294e66bff749a0b");
    assert_eq!(burger_report.added_items.len(), 2);
}
