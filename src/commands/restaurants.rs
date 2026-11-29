use crate::api::client::WoltApiClient;
use crate::api::discovery::{discover_venues, DiscoveryFilter, SortField};
use crate::api::restaurant::get_venue_info;
use crate::cli::{CliSortField, RestaurantsCommand};
use crate::commands::print_json;
use crate::errors::Result;
use crate::utils::formatting::{format_money, truncate};

pub async fn run(cmd: &RestaurantsCommand, client: &WoltApiClient, json: bool) -> Result<()> {
    match cmd {
        RestaurantsCommand::List {
            open,
            delivery,
            pickup,
            sort,
            query,
            limit,
            offset,
        } => {
            let filter = DiscoveryFilter {
                open_only: *open,
                delivery_only: *delivery,
                pickup_only: *pickup,
                sort: sort.map(|s| match s {
                    CliSortField::Rating => SortField::Rating,
                    CliSortField::DeliveryTime => SortField::DeliveryTime,
                    CliSortField::Price => SortField::Price,
                }),
                query: query.clone(),
                limit: *limit,
                offset: *offset,
            };
            let venues = discover_venues(client, &filter).await?;
            if json {
                return print_json(&venues);
            }
            if venues.is_empty() {
                println!("No venues matched the selected filters.");
                return Ok(());
            }
            println!(
                "{:<34} {:<30} {:<6} {:<10} {:<10} STATUS",
                "SLUG", "NAME", "RATING", "ETA", "DELIVERY"
            );
            for v in venues {
                let rating = v
                    .rating_score
                    .map(|r| format!("{r:.1}"))
                    .unwrap_or_else(|| "-".into());
                let eta = v
                    .estimate_range
                    .clone()
                    .or_else(|| v.estimate_minutes.map(|m| format!("{m} min")))
                    .unwrap_or_else(|| "-".into());
                let deliv = v
                    .delivery_fee_display
                    .clone()
                    .or_else(|| {
                        v.delivery_fee_minor
                            .map(|m| format_money(m, v.currency.as_deref().unwrap_or("EUR")))
                    })
                    .unwrap_or_else(|| "-".into());
                let status = match v.is_open {
                    Some(true) => "open",
                    Some(false) => "CLOSED",
                    None => "unknown",
                };
                println!(
                    "{:<34} {:<30} {:<6} {:<10} {:<10} {}",
                    truncate(&v.slug, 34),
                    truncate(&v.name, 30),
                    rating,
                    truncate(&eta, 10),
                    truncate(&deliv, 10),
                    status
                );
            }
        }
        RestaurantsCommand::Show { venue } => {
            let details = get_venue_info(client, venue).await?;
            if json {
                return print_json(&details);
            }
            let s = &details.summary;
            println!("{} ({})", s.name, s.slug);
            println!("  ObjectID: {}", s.id);
            if let Some(ref addr) = s.address {
                println!("  Address:  {addr}");
            }
            if let Some(ref desc) = details
                .description
                .as_ref()
                .or(s.short_description.as_ref())
            {
                println!("  About:    {desc}");
            }
            if let Some(rating) = s.rating_score {
                println!(
                    "  Rating:   {rating:.1}{}",
                    s.rating_volume
                        .map(|n| format!(" ({n} ratings)"))
                        .unwrap_or_default()
                );
            }
            if let Some(ref status) = details.open_status_text {
                println!("  Status:   {status}");
            }
            if !details.delivery_methods.is_empty() {
                println!("  Methods:  {}", details.delivery_methods.join(", "));
            }
            if let Some(min_minor) = s.min_order_minor {
                println!(
                    "  Minimum:  {}",
                    format_money(min_minor, s.currency.as_deref().unwrap_or("EUR"))
                );
            }
            if !s.tags.is_empty() {
                println!("  Tags:     {}", s.tags.join(", "));
            }
            if !s.promotions.is_empty() {
                println!("  Promotions:");
                for p in &s.promotions {
                    println!("    - [{}] {}", p.kind, p.title);
                }
            }
            if !details.opening_times.is_empty() {
                println!("  Hours:");
                for day in &details.opening_times {
                    println!("    {:<12} {}", day.day, day.times);
                }
            }
            if let Some(ref url) = details.share_url {
                println!("  Web URL:  {url}");
            }
        }
    }
    Ok(())
}
