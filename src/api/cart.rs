use crate::api::client::WoltApiClient;
use crate::api::location::get_current_location;
use crate::api::menu::get_item_details;
use crate::api::models::{Basket, BasketItem, SelectedOptionGroup};
use crate::errors::{Result, WoltError};
use crate::utils::localization::resolve_currency;
use crate::utils::validation::{is_venue_object_id, validate_option_selections, validate_quantity};

pub async fn list_baskets(client: &WoltApiClient) -> Result<Vec<Basket>> {
    let loc = get_current_location(client)?;
    client.backend().list_baskets(loc.lat, loc.lon).await
}

pub async fn get_primary_basket(client: &WoltApiClient) -> Result<Basket> {
    list_baskets(client)
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| WoltError::CartNotFound(String::new()))
}

#[allow(clippy::too_many_arguments)]
pub async fn add_item_validated(
    client: &WoltApiClient,
    venue_slug_or_id: &str,
    item_id: &str,
    count: u32,
    options: Vec<SelectedOptionGroup>,
    special_instructions: Option<String>,
    grams: Option<u32>,
    replace_existing_cart: bool,
) -> Result<Basket> {
    let loc = get_current_location(client)?;
    let (menu, item) = get_item_details(client, venue_slug_or_id, item_id).await?;
    let venue = &menu.venue.summary;

    if venue.is_open == Some(false) {
        return Err(WoltError::VenueUnavailable {
            venue: venue.name.clone(),
            reason: " (venue is currently closed)".into(),
        });
    }
    if !item.available {
        return Err(WoltError::ItemUnavailable { item: item.name });
    }
    if !is_venue_object_id(&venue.id) {
        return Err(WoltError::Validation(format!(
            "Venue `{}` returned non-ObjectID `{}`; refusing phantom basket write",
            venue.name, venue.id
        )));
    }

    let valid_qty = validate_quantity(count, item.max_quantity)?;
    validate_option_selections(&item.option_groups, &options)?;

    let currency = resolve_currency(
        Some(&item.currency),
        venue.currency.as_deref(),
        venue.country.as_deref(),
    )
    .ok_or_else(|| {
        WoltError::Validation(format!(
            "Cannot determine currency for venue `{}`; refusing basket write",
            venue.name
        ))
    })?;

    let existing_baskets = client.backend().list_baskets(loc.lat, loc.lon).await?;
    if let Some(other) = existing_baskets
        .iter()
        .find(|b| b.venue_id != venue.id && !b.items.is_empty())
    {
        if !replace_existing_cart {
            return Err(WoltError::CartConflict {
                existing_venue: other.venue_name.clone(),
                existing_venue_id: other.venue_id.clone(),
                requested_venue: venue.name.clone(),
                requested_venue_id: venue.id.clone(),
            });
        }
        client.backend().delete_basket(&other.id).await?;
    }

    let mut lines = existing_baskets
        .iter()
        .find(|b| b.venue_id == venue.id)
        .map(|b| b.items.clone())
        .unwrap_or_default();

    let opt_extra: i64 = options
        .iter()
        .flat_map(|g| g.values.iter())
        .map(|v| v.price_minor * (v.count as i64))
        .sum();

    let snapped_grams = if item.is_weighted {
        let g = grams.unwrap_or(item.grams_per_step.unwrap_or(1000));
        if let Some(step) = item.grams_per_step {
            let s = step.max(1);
            Some(g.div_ceil(s) * s)
        } else {
            Some(g)
        }
    } else {
        None
    };

    if let Some(existing_line) = lines
        .iter_mut()
        .find(|l| l.item_id == item.id && l.options == options)
    {
        existing_line.count += valid_qty;
        existing_line.total_price_minor =
            (existing_line.unit_price_minor + opt_extra) * (existing_line.count as i64);
    } else {
        lines.push(BasketItem {
            item_id: item.id,
            name: item.name,
            count: valid_qty,
            unit_price_minor: item.price_minor,
            total_price_minor: (item.price_minor + opt_extra) * (valid_qty as i64),
            category_id: item.category_id,
            options,
            special_instructions,
            grams: snapped_grams,
        });
    }

    client
        .backend()
        .write_basket(&venue.id, &currency, &lines)
        .await?;

    client
        .backend()
        .list_baskets(loc.lat, loc.lon)
        .await?
        .into_iter()
        .find(|b| b.venue_id == venue.id)
        .ok_or_else(|| WoltError::CartNotFound(" after adding item".into()))
}

pub async fn update_item_quantity(
    client: &WoltApiClient,
    item_id: &str,
    quantity: u32,
) -> Result<Basket> {
    let valid_qty = validate_quantity(quantity, None)?;
    let loc = get_current_location(client)?;
    let mut basket = get_primary_basket(client).await?;
    let line = basket
        .items
        .iter_mut()
        .find(|i| i.item_id == item_id)
        .ok_or_else(|| WoltError::ItemUnavailable {
            item: item_id.into(),
        })?;

    let opt_extra: i64 = line
        .options
        .iter()
        .flat_map(|g| g.values.iter())
        .map(|v| v.price_minor * (v.count as i64))
        .sum();
    line.count = valid_qty;
    line.total_price_minor = (line.unit_price_minor + opt_extra) * (valid_qty as i64);

    client
        .backend()
        .write_basket(&basket.venue_id, &basket.currency, &basket.items)
        .await?;

    client
        .backend()
        .list_baskets(loc.lat, loc.lon)
        .await?
        .into_iter()
        .find(|b| b.venue_id == basket.venue_id)
        .ok_or_else(|| WoltError::CartNotFound(" after update".into()))
}

pub async fn remove_item(client: &WoltApiClient, item_id: &str) -> Result<()> {
    let mut basket = get_primary_basket(client).await?;
    let before = basket.items.len();
    basket.items.retain(|i| i.item_id != item_id);
    if basket.items.len() == before {
        return Err(WoltError::ItemUnavailable {
            item: item_id.into(),
        });
    }
    if basket.items.is_empty() {
        // Wolt has no empty-basket state: delete basket when last line is removed.
        client.backend().delete_basket(&basket.id).await
    } else {
        client
            .backend()
            .write_basket(&basket.venue_id, &basket.currency, &basket.items)
            .await
    }
}

pub async fn clear_all_baskets(client: &WoltApiClient) -> Result<()> {
    let baskets = list_baskets(client).await?;
    for b in baskets {
        client.backend().delete_basket(&b.id).await?;
    }
    Ok(())
}
