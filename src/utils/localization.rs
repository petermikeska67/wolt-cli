/// Map Wolt ISO-3166 alpha-3 (and alpha-2) country codes to ISO-4217 currency codes.
/// Returns `None` when unknown so callers refuse to write baskets in a guessed currency.
pub fn currency_for_country(country: &str) -> Option<&'static str> {
    match country.trim().to_ascii_uppercase().as_str() {
        "FIN" | "FI" | "EST" | "EE" | "LVA" | "LV" | "LTU" | "LT" | "DEU" | "DE" | "AUT" | "AT"
        | "GRC" | "GR" | "CYP" | "CY" | "MLT" | "MT" | "HRV" | "HR" | "SVN" | "SI" | "SVK"
        | "SK" | "LUX" | "LU" | "MNE" | "ME" | "NLD" | "NL" | "IRL" | "IE" | "ITA" | "IT"
        | "FRA" | "FR" | "BEL" | "BE" | "ESP" | "ES" | "PRT" | "PT" => Some("EUR"),
        "SWE" | "SE" => Some("SEK"),
        "NOR" | "NO" => Some("NOK"),
        "DNK" | "DK" => Some("DKK"),
        "ISL" | "IS" => Some("ISK"),
        "POL" | "PL" => Some("PLN"),
        "CZE" | "CZ" => Some("CZK"),
        "HUN" | "HU" => Some("HUF"),
        "SRB" | "RS" => Some("RSD"),
        "ALB" | "AL" => Some("ALL"),
        "ISR" | "IL" => Some("ILS"),
        "GEO" | "GE" => Some("GEL"),
        "AZE" | "AZ" => Some("AZN"),
        "KAZ" | "KZ" => Some("KZT"),
        "UZB" | "UZ" => Some("UZS"),
        "KGZ" | "KG" => Some("KGS"),
        "JPN" | "JP" => Some("JPY"),
        _ => None,
    }
}

pub fn resolve_currency(
    explicit: Option<&str>,
    venue_currency: Option<&str>,
    country: Option<&str>,
) -> Option<String> {
    if let Some(c) = explicit.filter(|s| !s.trim().is_empty()) {
        return Some(c.trim().to_ascii_uppercase());
    }
    if let Some(c) = venue_currency.filter(|s| !s.trim().is_empty()) {
        return Some(c.trim().to_ascii_uppercase());
    }
    country.and_then(currency_for_country).map(String::from)
}
