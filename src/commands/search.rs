use crate::api::client::WoltApiClient;
use crate::api::search::unified_search;
use crate::cli::SearchArgs;
use crate::commands::print_json;
use crate::errors::Result;
use crate::utils::formatting::{format_money, truncate};

pub async fn run(args: &SearchArgs, client: &WoltApiClient, json: bool) -> Result<()> {
    let mut results = unified_search(client, &args.query).await?;
    if args.restaurants_only && !args.items_only {
        results.items.clear();
    } else if args.items_only && !args.restaurants_only {
        results.venues.clear();
    }
    results.venues.truncate(args.limit);
    results.items.truncate(args.limit);

    if json {
        return print_json(&results);
    }

    println!("Search results for `{}`:", results.query);
    if !results.venues.is_empty() {
        println!("\nRestaurants ({}):", results.venues.len());
        println!("  {:<34} {:<30} {:<6} ETA", "SLUG", "NAME", "RATING");
        for v in &results.venues {
            let rating = v
                .rating_score
                .map(|r| format!("{r:.1}"))
                .unwrap_or_else(|| "-".into());
            let eta = v
                .estimate_range
                .clone()
                .or_else(|| v.estimate_minutes.map(|m| format!("{m} min")))
                .unwrap_or_else(|| "-".into());
            println!(
                "  {:<34} {:<30} {:<6} {}",
                truncate(&v.slug, 34),
                truncate(&v.name, 30),
                rating,
                eta
            );
        }
    }

    if !results.items.is_empty() {
        println!("\nMenu Items ({}):", results.items.len());
        println!("  {:<26} {:<30} {:<10} VENUE", "ITEM ID", "ITEM", "PRICE");
        for it in &results.items {
            println!(
                "  {:<26} {:<30} {:<10} {} ({})",
                truncate(&it.item_id, 26),
                truncate(&it.name, 30),
                format_money(it.price_minor, &it.currency),
                it.venue_name,
                it.venue_slug.as_deref().unwrap_or(&it.venue_id)
            );
        }
    }

    if results.venues.is_empty() && results.items.is_empty() {
        println!("No matching restaurants or items found.");
    }

    Ok(())
}
