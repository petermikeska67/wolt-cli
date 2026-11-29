use crate::api::cart::add_item_validated;
use crate::api::checkout::preview_checkout;
use crate::api::client::WoltApiClient;
use crate::api::menu::get_menu;
use crate::api::models::{OrderSummary, ReorderReport};
use crate::errors::{Result, WoltError};
use crate::utils::validation::validate_option_selections;

pub async fn list_active_orders(client: &WoltApiClient, limit: usize) -> Result<Vec<OrderSummary>> {
    client.backend().list_active_orders(limit).await
}

pub async fn list_order_history(
    client: &WoltApiClient,
    limit: usize,
    skip: usize,
) -> Result<Vec<OrderSummary>> {
    client.backend().list_order_history(limit, skip).await
}

pub async fn get_order(client: &WoltApiClient, purchase_id: &str) -> Result<OrderSummary> {
    client.backend().get_order_details(purchase_id).await
}

pub async fn cancel_order(client: &WoltApiClient, purchase_id: &str) -> Result<String> {
    client.backend().cancel_order(purchase_id).await
}

/// Prepare a reorder WITHOUT automatically submitting it or silently substituting unavailable items.
pub async fn prepare_reorder(
    client: &WoltApiClient,
    order_id_or_last: &str,
    replace_existing_cart: bool,
) -> Result<ReorderReport> {
    let source = if order_id_or_last.eq_ignore_ascii_case("last") {
        let hist = list_order_history(client, 1, 0).await?;
        let first = hist.into_iter().next().ok_or_else(|| WoltError::Api {
            status: 404,
            message: "No previous Wolt orders found".into(),
        })?;
        get_order(client, &first.purchase_id).await.unwrap_or(first)
    } else {
        get_order(client, order_id_or_last).await?
    };

    let slug_or_id = source
        .venue_slug
        .clone()
        .or_else(|| source.venue_id.clone())
        .ok_or_else(|| WoltError::SchemaMismatch {
            endpoint: "order_history".into(),
            detail: "Order lacks venue_slug and venue_id".into(),
        })?;

    let menu = get_menu(client, &slug_or_id).await?;
    if menu.venue.summary.is_open == Some(false) {
        return Err(WoltError::VenueUnavailable {
            venue: menu.venue.summary.name,
            reason: " (venue is currently closed)".into(),
        });
    }

    let mut added_items = Vec::new();
    let mut unavailable_items = Vec::new();
    let mut customization_warnings = Vec::new();
    let mut latest_basket = None;

    for (idx, line) in source.items.iter().enumerate() {
        let matched = menu.items.iter().find(|mi| {
            line.item_id
                .as_deref()
                .map(|id| id == mi.id)
                .unwrap_or(false)
                || mi.name.eq_ignore_ascii_case(&line.name)
        });

        let Some(mi) = matched else {
            unavailable_items.push(line.name.clone());
            continue;
        };
        if !mi.available {
            unavailable_items.push(mi.name.clone());
            continue;
        }
        if let Err(e) = validate_option_selections(&mi.option_groups, &line.options) {
            customization_warnings.push(format!("{}: {e}", mi.name));
            unavailable_items.push(format!("{} (customization changed)", mi.name));
            continue;
        }

        let should_replace = idx == 0 && replace_existing_cart;
        match add_item_validated(
            client,
            &menu.venue.summary.slug,
            &mi.id,
            line.count,
            line.options.clone(),
            None,
            None,
            should_replace,
        )
        .await
        {
            Ok(basket) => {
                added_items.push(format!("{}x {}", line.count, mi.name));
                latest_basket = Some(basket);
            }
            Err(e) => {
                customization_warnings.push(format!("{}: {e}", mi.name));
                unavailable_items.push(mi.name.clone());
            }
        }
    }

    let basket = latest_basket.ok_or_else(|| WoltError::ItemUnavailable {
        item: "No items from the previous order were available to re-add".into(),
    })?;
    let preview = preview_checkout(client, 0, None).await?;

    Ok(ReorderReport {
        source_purchase_id: source.purchase_id,
        venue_id: menu.venue.summary.id,
        venue_name: menu.venue.summary.name,
        added_items,
        unavailable_items,
        customization_warnings,
        basket,
        preview,
    })
}
