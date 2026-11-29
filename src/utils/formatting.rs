/// Format minor units (cents/halers/etc.) into a currency string.
pub fn format_money(minor_units: i64, currency: &str) -> String {
    let zero_decimal = matches!(
        currency.to_ascii_uppercase().as_str(),
        "JPY" | "ISK" | "HUF"
    );
    let sign = if minor_units < 0 { "-" } else { "" };
    let abs = minor_units.unsigned_abs();
    let upper = currency.to_ascii_uppercase();
    let symbol = match upper.as_str() {
        "EUR" => "€",
        "GBP" => "£",
        "USD" => "$",
        "CZK" => "Kč ",
        "PLN" => "zł ",
        "SEK" | "NOK" | "DKK" => "kr ",
        "ILS" => "₪",
        "JPY" => "¥",
        "HUF" => "Ft ",
        _ => "",
    };

    if zero_decimal {
        if symbol.is_empty() {
            format!("{sign}{abs} {upper}")
        } else if matches!(upper.as_str(), "HUF") {
            format!("{sign}{abs} Ft")
        } else {
            format!("{sign}{symbol}{abs}")
        }
    } else {
        let major = abs / 100;
        let minor = abs % 100;
        if symbol.is_empty() {
            format!("{sign}{major}.{minor:02} {upper}")
        } else if matches!(upper.as_str(), "CZK" | "PLN" | "SEK" | "NOK" | "DKK") {
            format!("{sign}{major}.{minor:02} {}", symbol.trim())
        } else {
            format!("{sign}{symbol}{major}.{minor:02}")
        }
    }
}

pub fn truncate(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    if max_chars == 1 {
        return "…".into();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

pub fn summary_line(label: &str, value: &str, width: usize) -> String {
    let l_len = label.chars().count();
    let v_len = value.chars().count();
    let pad = width.saturating_sub(l_len + v_len).max(1);
    format!("{label}{}{value}", " ".repeat(pad))
}
