use crate::api::cart::get_primary_basket;
use crate::api::checkout::{preview_checkout, submit_confirmed_order};
use crate::api::client::WoltApiClient;
use crate::api::models::CheckoutPreview;
use crate::cli::CheckoutCommand;
use crate::commands::print_json;
use crate::errors::{Result, WoltError};
use crate::utils::formatting::{format_money, summary_line};
use std::io::{self, BufRead, Write};
use uuid::Uuid;

pub async fn run(cmd: &CheckoutCommand, client: &WoltApiClient, json: bool) -> Result<()> {
    match cmd {
        CheckoutCommand::Preview { tip, promo } => {
            let basket = get_primary_basket(client).await?;
            let tip_minor = parse_tip_minor(tip, &basket.currency)?;
            let preview = preview_checkout(client, tip_minor, promo.as_deref()).await?;
            if json {
                return print_json(&preview);
            }
            print_checkout_summary(&preview);
            Ok(())
        }
        CheckoutCommand::Confirm {
            tip,
            promo,
            idempotency_key,
        } => {
            let basket = get_primary_basket(client).await?;
            let tip_minor = parse_tip_minor(tip, &basket.currency)?;
            let preview = preview_checkout(client, tip_minor, promo.as_deref()).await?;

            // Always show the exact final order summary BEFORE asking for confirmation.
            print_checkout_summary(&preview);
            eprintln!();
            eprintln!("FINAL CONFIRMATION REQUIRED");
            eprintln!(
                "You are about to place an order at `{}` for {}.",
                preview.venue_name,
                format_money(preview.payable_amount_minor, &preview.currency)
            );
            eprint!("Confirm order placement? [y/N]: ");
            io::stderr().flush().ok();

            let mut answer = String::new();
            io::stdin()
                .lock()
                .read_line(&mut answer)
                .map_err(|e| WoltError::Validation(format!("Failed reading confirmation: {e}")))?;

            let accepted = matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes");
            if !accepted {
                return Err(WoltError::UserCancelled);
            }

            let key = idempotency_key
                .clone()
                .unwrap_or_else(|| format!("woltctl-{}", Uuid::new_v4()));

            let result = submit_confirmed_order(client, &preview, promo.as_deref(), &key).await?;

            if json {
                return print_json(&result);
            }
            println!();
            println!(
                "Order submission status: {} (api={})",
                result.status, result.submitted_via_api
            );
            if let Some(ref oid) = result.order_id {
                println!("Order ID: {oid}");
            }
            println!(
                "Total:    {}",
                format_money(result.payable_amount_minor, &result.currency)
            );
            println!("Tracking: {}", result.tracking_url);
            println!("Note:     {}", result.note);
            Ok(())
        }
    }
}

pub fn print_checkout_summary(p: &CheckoutPreview) {
    let w = 54;
    println!("======================================================");
    println!("Wolt Checkout Review — {}", p.venue_name);
    println!("======================================================");
    println!("Delivery address : {}", p.delivery_address);
    println!("Estimated ETA    : {}", p.eta_display);
    println!("Payment method   : {}", p.payment_summary);
    println!("------------------------------------------------------");
    println!("Items:");
    for it in &p.items {
        let label = format!("  {}x {}", it.count, it.name);
        let val = format_money(it.total_price_minor, &p.currency);
        println!("{}", summary_line(&label, &val, w));
        for og in &it.options {
            for ov in &og.values {
                println!("      + {}x {}", ov.count, ov.name);
            }
        }
    }
    println!("------------------------------------------------------");
    println!(
        "{}",
        summary_line("Subtotal", &format_money(p.subtotal_minor, &p.currency), w)
    );
    println!(
        "{}",
        summary_line(
            "Delivery fee",
            &format_money(p.delivery_fee_minor, &p.currency),
            w
        )
    );
    println!(
        "{}",
        summary_line(
            "Service fee",
            &format_money(p.service_fee_minor, &p.currency),
            w
        )
    );
    if p.tax_minor != 0 {
        println!(
            "{}",
            summary_line("Tax", &format_money(p.tax_minor, &p.currency), w)
        );
    }
    if p.discount_minor > 0 {
        println!(
            "{}",
            summary_line(
                "Discount",
                &format!("-{}", format_money(p.discount_minor, &p.currency)),
                w
            )
        );
    }
    if p.credits_minor > 0 {
        println!(
            "{}",
            summary_line(
                "Credits applied",
                &format!("-{}", format_money(p.credits_minor, &p.currency)),
                w
            )
        );
    }
    if p.tip_minor > 0 {
        println!(
            "{}",
            summary_line("Courier tip", &format_money(p.tip_minor, &p.currency), w)
        );
    }
    println!("------------------------------------------------------");
    println!(
        "{}",
        summary_line(
            "TOTAL PAYABLE",
            &format_money(p.payable_amount_minor, &p.currency),
            w
        )
    );
    println!("Web checkout URL : {}", p.web_checkout_url);
    if !p.available_offers.is_empty() {
        println!("Offers:");
        for o in &p.available_offers {
            println!("  - [{}] {}", o.kind, o.title);
        }
    }
}

pub fn parse_tip_minor(input: &str, currency: &str) -> Result<i64> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed == "0" {
        return Ok(0);
    }
    if trimmed.starts_with('-') {
        return Err(WoltError::Validation("Tip cannot be negative".into()));
    }
    let zero_decimal = matches!(
        currency.to_ascii_uppercase().as_str(),
        "JPY" | "ISK" | "HUF"
    );
    if zero_decimal {
        if trimmed.contains('.') {
            return Err(WoltError::Validation(format!(
                "Currency `{currency}` does not support fractional tip units"
            )));
        }
        return trimmed
            .parse::<i64>()
            .map_err(|_| WoltError::Validation(format!("Invalid tip amount `{trimmed}`")));
    }

    let mut parts = trimmed.split('.');
    let whole_str = parts.next().unwrap_or("0");
    let frac_str = parts.next();
    if parts.next().is_some() {
        return Err(WoltError::Validation(format!(
            "Invalid decimal tip `{trimmed}`"
        )));
    }
    let whole: i64 = if whole_str.is_empty() {
        0
    } else {
        whole_str
            .parse()
            .map_err(|_| WoltError::Validation(format!("Invalid tip `{trimmed}`")))?
    };
    let frac: i64 = match frac_str {
        None => 0,
        Some("") => 0,
        Some(f) if f.len() == 1 => f
            .parse::<i64>()
            .map(|d| d * 10)
            .map_err(|_| WoltError::Validation(format!("Invalid tip `{trimmed}`")))?,
        Some(f) if f.len() == 2 => f
            .parse::<i64>()
            .map_err(|_| WoltError::Validation(format!("Invalid tip `{trimmed}`")))?,
        Some(_) => {
            return Err(WoltError::Validation(format!(
                "Tip `{trimmed}` has more than 2 decimal places"
            )));
        }
    };
    Ok(whole.saturating_mul(100).saturating_add(frac))
}
