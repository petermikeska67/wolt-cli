use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use woltctl::api::models::{
    MenuOptionGroup, MenuOptionValue, OptionPrerequisite, SelectedOptionGroup, SelectedOptionValue,
};
use woltctl::api::session::{extract_wrtoken_from_cookie_header, jwt_expiry_epoch};
use woltctl::api::tracking::next_poll_interval;
use woltctl::commands::checkout::parse_tip_minor;
use woltctl::config::AppConfig;
use woltctl::logging::redact_secret;
use woltctl::utils::formatting::format_money;
use woltctl::utils::localization::{currency_for_country, resolve_currency};
use woltctl::utils::validation::{
    is_venue_object_id, validate_coordinates, validate_option_selections,
};

#[test]
fn currency_formatting_handles_minor_and_zero_decimal() {
    assert_eq!(format_money(1250, "EUR"), "€12.50");
    assert_eq!(format_money(24900, "CZK"), "249.00 Kč");
    assert_eq!(format_money(1500, "JPY"), "¥1500");
    assert_eq!(format_money(3200, "HUF"), "3200 Ft");
    assert_eq!(format_money(-500, "USD"), "-$5.00");
}

#[test]
fn localization_resolves_countries() {
    assert_eq!(currency_for_country("CZ"), Some("CZK"));
    assert_eq!(currency_for_country("FIN"), Some("EUR"));
    assert_eq!(currency_for_country("IL"), Some("ILS"));
    assert_eq!(currency_for_country("JP"), Some("JPY"));
    assert_eq!(
        resolve_currency(None, None, Some("CZ")),
        Some("CZK".to_string())
    );
}

#[test]
fn validation_checks_object_ids_and_coords() {
    assert!(is_venue_object_id("65bb6a3ef294e66bff749a0b"));
    assert!(!is_venue_object_id("nupoo-pizza-burger-vrsovice"));
    assert!(!is_venue_object_id("65bb6a3ef294e66bff749a0z"));

    assert!(validate_coordinates(50.0755, 14.4378).is_ok());
    assert!(validate_coordinates(95.0, 14.4).is_err());
    assert!(validate_coordinates(50.0, 200.0).is_err());
}

#[test]
fn option_validation_enforces_required_and_conditional_prerequisites() {
    let groups = vec![
        MenuOptionGroup {
            group_id: "g-base".into(),
            name: "Base".into(),
            option_type: Some("single-choice".into()),
            required: true,
            conditional: false,
            prerequisites: vec![],
            min: 1,
            max: Some(1),
            max_single_selections: Some(1),
            values: vec![
                MenuOptionValue {
                    id: "v-combo".into(),
                    name: "Combo".into(),
                    price_minor: 300,
                },
                MenuOptionValue {
                    id: "v-solo".into(),
                    name: "Solo".into(),
                    price_minor: 0,
                },
            ],
        },
        MenuOptionGroup {
            group_id: "g-drink".into(),
            name: "Drink".into(),
            option_type: Some("single-choice".into()),
            required: false,
            conditional: true,
            prerequisites: vec![OptionPrerequisite {
                group_id: Some("g-base".into()),
                group_name: Some("Base".into()),
                value_id: "v-combo".into(),
                value_name: Some("Combo".into()),
            }],
            min: 1,
            max: Some(1),
            max_single_selections: Some(1),
            values: vec![MenuOptionValue {
                id: "v-cola".into(),
                name: "Cola".into(),
                price_minor: 0,
            }],
        },
    ];

    // Solo does NOT activate conditional Drink group -> valid
    let solo_ok = vec![SelectedOptionGroup {
        group_id: "g-base".into(),
        values: vec![SelectedOptionValue {
            id: "v-solo".into(),
            name: "Solo".into(),
            count: 1,
            price_minor: 0,
        }],
    }];
    assert!(validate_option_selections(&groups, &solo_ok).is_ok());

    // Combo activates conditional Drink group -> missing Drink fails
    let combo_missing_drink = vec![SelectedOptionGroup {
        group_id: "g-base".into(),
        values: vec![SelectedOptionValue {
            id: "v-combo".into(),
            name: "Combo".into(),
            count: 1,
            price_minor: 300,
        }],
    }];
    assert!(validate_option_selections(&groups, &combo_missing_drink).is_err());

    // Combo + Drink -> valid
    let combo_ok = vec![
        combo_missing_drink[0].clone(),
        SelectedOptionGroup {
            group_id: "g-drink".into(),
            values: vec![SelectedOptionValue {
                id: "v-cola".into(),
                name: "Cola".into(),
                count: 1,
                price_minor: 0,
            }],
        },
    ];
    assert!(validate_option_selections(&groups, &combo_ok).is_ok());
}

#[test]
fn tip_parsing_handles_decimals_and_zero_decimal_currencies() {
    assert_eq!(parse_tip_minor("2.50", "EUR").unwrap(), 250);
    assert_eq!(parse_tip_minor("2.5", "EUR").unwrap(), 250);
    assert_eq!(parse_tip_minor("3", "CZK").unwrap(), 300);
    assert_eq!(parse_tip_minor("300", "JPY").unwrap(), 300);
    assert!(parse_tip_minor("1.5", "HUF").is_err());
    assert!(parse_tip_minor("-1.00", "EUR").is_err());
}

#[test]
fn session_cookie_and_jwt_parsing_and_redaction() {
    let cookie = "__wtoken=ignored; __wrtoken=rt-bootstrap-xyz; theme=dark";
    assert_eq!(
        extract_wrtoken_from_cookie_header(cookie).as_deref(),
        Some("rt-bootstrap-xyz")
    );

    let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256"}"#);
    let payload = URL_SAFE_NO_PAD.encode(r#"{"exp":1893456000}"#);
    let jwt = format!("{header}.{payload}.sig");
    assert_eq!(jwt_expiry_epoch(&jwt), Some(1_893_456_000));

    assert_eq!(redact_secret("supersecrettoken123"), "supe...[REDACTED]");
}

#[test]
fn network_config_rejects_non_loopback_plaintext_http() {
    let mut cfg = AppConfig::default();
    assert!(cfg.validate().is_ok());

    cfg.network.consumer_api_base = "http://127.0.0.1:8080".into();
    assert!(cfg.validate().is_ok());

    cfg.network.consumer_api_base = "http://consumer-api.wolt.com".into();
    assert!(cfg.validate().is_err());
}

#[test]
fn tracking_backoff_scales_and_caps() {
    assert_eq!(next_poll_interval(30, 120, 0).as_secs(), 30);
    assert_eq!(next_poll_interval(30, 120, 1).as_secs(), 60);
    assert_eq!(next_poll_interval(30, 120, 2).as_secs(), 120);
    assert_eq!(next_poll_interval(30, 120, 5).as_secs(), 120);
}
