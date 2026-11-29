use crate::api::cart::{
    add_item_validated, clear_all_baskets, list_baskets, remove_item, update_item_quantity,
};
use crate::api::client::WoltApiClient;
use crate::api::menu::get_item_details;
use crate::api::models::{Basket, SelectedOptionGroup, SelectedOptionValue};
use crate::cli::{CartAddArgs, CartCommand};
use crate::commands::print_json;
use crate::errors::{Result, WoltError};
use crate::utils::formatting::format_money;

pub async fn run(cmd: &CartCommand, client: &WoltApiClient, json: bool) -> Result<()> {
    match cmd {
        CartCommand::Show => {
            let baskets = list_baskets(client).await?;
            if json {
                return print_json(&baskets);
            }
            if baskets.is_empty() {
                println!("No active Wolt baskets.");
                return Ok(());
            }
            for b in baskets {
                print_basket(&b);
            }
        }
        CartCommand::Add(args) => handle_add(args, client, json).await?,
        CartCommand::Update { item_id, count } => {
            if *count == 0 {
                remove_item(client, item_id).await?;
                if json {
                    return print_json(&serde_json::json!({ "removed": item_id }));
                }
                println!("Removed item `{item_id}` from basket.");
            } else {
                let basket = update_item_quantity(client, item_id, *count).await?;
                if json {
                    return print_json(&basket);
                }
                println!("Updated basket for {}:", basket.venue_name);
                print_basket(&basket);
            }
        }
        CartCommand::Remove { item_id } => {
            remove_item(client, item_id).await?;
            let remaining = list_baskets(client).await.unwrap_or_default();
            if json {
                return print_json(&serde_json::json!({
                    "removed": item_id,
                    "baskets": remaining,
                }));
            }
            if let Some(first) = remaining.first() {
                println!("Updated basket for {}:", first.venue_name);
                print_basket(first);
            } else {
                println!("Removed `{item_id}`; basket is now empty.");
            }
        }
        CartCommand::Clear { yes: _ } => {
            clear_all_baskets(client).await?;
            if json {
                return print_json(&serde_json::json!({ "cleared": true }));
            }
            println!("Cleared all active baskets.");
        }
    }
    Ok(())
}

async fn handle_add(args: &CartAddArgs, client: &WoltApiClient, json: bool) -> Result<()> {
    let (_menu, item) = get_item_details(client, &args.venue, &args.item_id).await?;
    let mut grouped: Vec<SelectedOptionGroup> = Vec::new();

    for spec in &args.options {
        let parts: Vec<&str> = spec.split(':').collect();
        if parts.len() < 2 || parts.len() > 3 {
            return Err(WoltError::InvalidCustomization(format!(
                "Invalid `--option` format `{spec}`; expected GROUP_ID:VALUE_ID[:COUNT]"
            )));
        }
        let group_id = parts[0].trim();
        let value_id = parts[1].trim();
        let count: u32 = if parts.len() == 3 {
            parts[2].trim().parse().map_err(|_| {
                WoltError::InvalidCustomization(format!("Invalid option count in `{spec}`"))
            })?
        } else {
            1
        };

        let group = item
            .option_groups
            .iter()
            .find(|g| g.group_id == group_id)
            .ok_or_else(|| {
                WoltError::InvalidCustomization(format!(
                    "Option group `{group_id}` does not exist on `{}`",
                    item.name
                ))
            })?;
        let val = group
            .values
            .iter()
            .find(|v| v.id == value_id)
            .ok_or_else(|| {
                WoltError::InvalidCustomization(format!(
                    "Option value `{value_id}` does not exist in group `{}`",
                    group.name
                ))
            })?;

        let selected_val = SelectedOptionValue {
            id: val.id.clone(),
            name: val.name.clone(),
            count,
            price_minor: val.price_minor,
        };

        if let Some(existing_group) = grouped.iter_mut().find(|g| g.group_id == group.group_id) {
            existing_group.values.push(selected_val);
        } else {
            grouped.push(SelectedOptionGroup {
                group_id: group.group_id.clone(),
                values: vec![selected_val],
            });
        }
    }

    let basket = add_item_validated(
        client,
        &args.venue,
        &args.item_id,
        args.count,
        grouped,
        args.instructions.clone(),
        args.grams,
        args.replace,
    )
    .await?;

    if json {
        return print_json(&basket);
    }
    println!("Added to basket:");
    print_basket(&basket);
    Ok(())
}

pub fn print_basket(b: &Basket) {
    println!(
        "Basket [{}] — {} ({})",
        b.id,
        b.venue_name,
        b.venue_slug.as_deref().unwrap_or(&b.venue_id)
    );
    if b.items.is_empty() {
        println!("  (empty)");
    } else {
        for it in &b.items {
            println!(
                "  {}x {} [{}] — {}",
                it.count,
                it.name,
                it.item_id,
                format_money(it.total_price_minor, &b.currency)
            );
            for og in &it.options {
                for ov in &og.values {
                    let price_note = if ov.price_minor > 0 {
                        format!(" (+{})", format_money(ov.price_minor, &b.currency))
                    } else {
                        String::new()
                    };
                    println!("      + {}x {}{}", ov.count, ov.name, price_note);
                }
            }
            if let Some(ref note) = it.special_instructions {
                println!("      Note: {note}");
            }
        }
    }
    println!(
        "  Subtotal: {}",
        format_money(b.subtotal_minor, &b.currency)
    );
}
