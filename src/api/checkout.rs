use crate::api::cart::get_primary_basket;
use crate::api::client::WoltApiClient;
use crate::api::location::get_current_location;
use crate::api::models::{CheckoutPreview, OrderSubmissionResult};
use crate::errors::{Result, WoltError};
use crate::utils::formatting::format_money;
use sha2::{Digest, Sha256};

pub async fn preview_checkout(
    client: &WoltApiClient,
    tip_minor: i64,
    promo_code: Option<&str>,
) -> Result<CheckoutPreview> {
    if tip_minor < 0 {
        return Err(WoltError::Validation("Tip cannot be negative".into()));
    }
    let loc = get_current_location(client)?;
    let basket = get_primary_basket(client).await?;
    if basket.items.is_empty() {
        return Err(WoltError::CartNotFound(" (basket is empty)".into()));
    }
    client
        .backend()
        .preview_checkout(
            &basket,
            loc.lat,
            loc.lon,
            &loc.display_address(),
            tip_minor,
            promo_code,
        )
        .await
}

/// Submit an order ONLY after explicit interactive user confirmation.
/// Re-checks authoritative server pricing, delivery address, and payment method for drift,
/// and enforces SQLite idempotency tracking.
pub async fn submit_confirmed_order(
    client: &WoltApiClient,
    confirmed: &CheckoutPreview,
    promo_code: Option<&str>,
    idempotency_key: &str,
) -> Result<OrderSubmissionResult> {
    let req_hash = compute_checkout_hash(confirmed);
    if let Some(existing) = client.db.get_idempotency(idempotency_key)? {
        if existing.request_hash != req_hash {
            return Err(WoltError::DuplicateOrderPrevented(format!(
                "Idempotency key `{idempotency_key}` already bound to a different order"
            )));
        }
        if existing.status == "completed" {
            if let Some(json) = existing.response_json {
                if let Ok(res) = serde_json::from_str::<OrderSubmissionResult>(&json) {
                    return Ok(res);
                }
            }
            return Err(WoltError::DuplicateOrderPrevented(
                "Order already submitted for this idempotency key".into(),
            ));
        }
        if existing.status == "in_flight" || existing.status == "ambiguous" {
            return Err(WoltError::OrderAmbiguous(
                "Previous submission with this idempotency key did not confirm completion".into(),
            ));
        }
    }

    // Re-fetch authoritative preview immediately before submission to detect changes.
    let latest = preview_checkout(client, confirmed.tip_minor, promo_code).await?;
    if latest.payable_amount_minor != confirmed.payable_amount_minor {
        return Err(WoltError::CheckoutChanged {
            field: "total".into(),
            expected: format_money(confirmed.payable_amount_minor, &confirmed.currency),
            actual: format_money(latest.payable_amount_minor, &latest.currency),
        });
    }
    if latest.delivery_address != confirmed.delivery_address {
        return Err(WoltError::CheckoutChanged {
            field: "delivery address".into(),
            expected: confirmed.delivery_address.clone(),
            actual: latest.delivery_address.clone(),
        });
    }
    if latest.payment_summary != confirmed.payment_summary {
        return Err(WoltError::CheckoutChanged {
            field: "payment method".into(),
            expected: confirmed.payment_summary.clone(),
            actual: latest.payment_summary.clone(),
        });
    }
    if latest.items.len() != confirmed.items.len() {
        return Err(WoltError::CheckoutChanged {
            field: "basket items".into(),
            expected: confirmed.items.len().to_string(),
            actual: latest.items.len().to_string(),
        });
    }

    client.db.reserve_idempotency(idempotency_key, &req_hash)?;

    match client
        .backend()
        .submit_order(&latest, idempotency_key)
        .await
    {
        Ok(res) => {
            let json = serde_json::to_string(&res).ok();
            let _ = client.db.complete_idempotency(
                idempotency_key,
                "completed",
                res.order_id.as_deref(),
                json.as_deref(),
            );
            Ok(res)
        }
        Err(WoltError::OrderAmbiguous(msg)) => {
            let _ = client
                .db
                .complete_idempotency(idempotency_key, "ambiguous", None, None);
            Err(WoltError::OrderAmbiguous(msg))
        }
        Err(e) => {
            let _ = client
                .db
                .complete_idempotency(idempotency_key, "failed", None, None);
            Err(e)
        }
    }
}

fn compute_checkout_hash(p: &CheckoutPreview) -> String {
    let mut h = Sha256::new();
    h.update(p.basket_id.as_bytes());
    h.update(p.venue_id.as_bytes());
    h.update(p.payable_amount_minor.to_le_bytes());
    h.update(p.tip_minor.to_le_bytes());
    h.update(p.delivery_address.as_bytes());
    format!("{:x}", h.finalize())
}
