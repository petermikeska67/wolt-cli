use crate::api::client::WoltApiClient;
use crate::api::menu::{get_filtered_menu, get_item_details};
use crate::cli::MenuArgs;
use crate::commands::print_json;
use crate::errors::Result;
use crate::utils::formatting::{format_money, truncate};

pub async fn run(args: &MenuArgs, client: &WoltApiClient, json: bool) -> Result<()> {
    if let Some(ref item_id) = args.item {
        let (_menu, item) = get_item_details(client, &args.venue, item_id).await?;
        if json {
            return print_json(&item);
        }
        println!(
            "{} [{}] — {}",
            item.name,
            item.id,
            format_money(item.price_minor, &item.currency)
        );
        println!("Available: {}", if item.available { "yes" } else { "NO" });
        if !item.description.is_empty() {
            println!("Description: {}", item.description);
        }
        if item.option_groups.is_empty() {
            println!("No customization option groups.");
        } else {
            println!("Option Groups (pass with `--option GROUP_ID:VALUE_ID[:COUNT]`):");
            for g in &item.option_groups {
                println!(
                    "  * {} [group_id={}] (required={}, conditional={}, min={}, max={:?})",
                    g.name, g.group_id, g.required, g.conditional, g.min, g.max
                );
                if !g.prerequisites.is_empty() {
                    let reqs: Vec<String> = g
                        .prerequisites
                        .iter()
                        .map(|p| {
                            format!(
                                "{}={}",
                                p.group_name.as_deref().unwrap_or("group"),
                                p.value_name.as_deref().unwrap_or(&p.value_id)
                            )
                        })
                        .collect();
                    println!("    Requires prerequisite(s): {}", reqs.join(", "));
                }
                for v in &g.values {
                    println!(
                        "      - {} [value_id={}] (+{})",
                        v.name,
                        v.id,
                        format_money(v.price_minor, &item.currency)
                    );
                }
            }
        }
        return Ok(());
    }

    let (menu, items) = get_filtered_menu(
        client,
        &args.venue,
        args.category.as_deref(),
        args.search.as_deref(),
    )
    .await?;

    if json {
        return print_json(&serde_json::json!({
            "venue": menu.venue,
            "loading_strategy": menu.loading_strategy,
            "categories": menu.categories,
            "items": items,
        }));
    }

    println!(
        "{} ({}) — strategy: {}",
        menu.venue.summary.name, menu.venue.summary.slug, menu.loading_strategy
    );
    if !menu.categories.is_empty() {
        println!("Categories:");
        for c in &menu.categories {
            println!("  - {} (slug: {})", c.name, c.slug);
        }
    }

    if items.is_empty() {
        println!("\nNo items returned. Use `--category <slug>` or `--search <query>` if loading_strategy=partial.");
        return Ok(());
    }

    println!("\nItems ({}):", items.len());
    println!(
        "  {:<26} {:<32} {:<10} {:<6} OPTIONS",
        "ID", "NAME", "PRICE", "AVAIL"
    );
    for it in items {
        println!(
            "  {:<26} {:<32} {:<10} {:<6} {}",
            truncate(&it.id, 26),
            truncate(&it.name, 32),
            format_money(it.price_minor, &it.currency),
            if it.available { "yes" } else { "NO" },
            it.option_groups.len()
        );
    }

    Ok(())
}
