use crate::api::client::WoltApiClient;
use crate::api::location::{
    add_local_location, geocode_candidates, get_current_location, list_locations, select_location,
    sync_wolt_addresses,
};
use crate::cli::{LocationAddArgs, LocationCommand};
use crate::commands::print_json;
use crate::errors::{Result, WoltError};

pub async fn run(cmd: &LocationCommand, client: &WoltApiClient, json: bool) -> Result<()> {
    match cmd {
        LocationCommand::List => {
            let locs = list_locations(client)?;
            if json {
                return print_json(&locs);
            }
            if locs.is_empty() {
                println!(
                    "No saved delivery locations. Run `woltctl location add --geocode \"...\" --select`."
                );
                return Ok(());
            }
            println!(
                "{:<2} {:<16} {:<16} {:<36} {:<19} SOURCE",
                "*", "ID", "LABEL", "ADDRESS", "COORDS"
            );
            for l in locs {
                let marker = if l.is_selected { "*" } else { " " };
                println!(
                    "{:<2} {:<16} {:<16} {:<36} {:>8.5},{:<9.5} {}",
                    marker,
                    crate::utils::formatting::truncate(&l.id, 16),
                    crate::utils::formatting::truncate(&l.label, 16),
                    crate::utils::formatting::truncate(&l.display_address(), 36),
                    l.lat,
                    l.lon,
                    l.source
                );
            }
        }
        LocationCommand::Current => {
            let loc = get_current_location(client)?;
            if json {
                return print_json(&loc);
            }
            println!("Active Delivery Location:");
            println!("  ID:      {}", loc.id);
            println!("  Label:   {}", loc.label);
            println!("  Address: {}", loc.display_address());
            println!("  Coords:  {:.6}, {:.6}", loc.lat, loc.lon);
            println!("  Source:  {}", loc.source);
        }
        LocationCommand::Add(args) => handle_add(args, client, json).await?,
        LocationCommand::Select { id } => {
            let loc = select_location(client, id)?;
            if json {
                return print_json(&loc);
            }
            println!(
                "Selected location `{}` ({}) — {:.5}, {:.5}",
                loc.id,
                loc.display_address(),
                loc.lat,
                loc.lon
            );
        }
        LocationCommand::Sync => {
            let locs = sync_wolt_addresses(client).await?;
            if json {
                return print_json(&locs);
            }
            println!(
                "Synced {} saved address(es) from your Wolt account.",
                locs.len()
            );
            for l in locs {
                println!(
                    "  {} [{}] {} ({:.5}, {:.5})",
                    if l.is_selected { "*" } else { "-" },
                    l.id,
                    l.display_address(),
                    l.lat,
                    l.lon
                );
            }
        }
    }
    Ok(())
}

async fn handle_add(args: &LocationAddArgs, client: &WoltApiClient, json: bool) -> Result<()> {
    let (lat, lon, city, street, building, postal_code, default_label) = if let Some(ref query) =
        args.geocode
    {
        let candidates = geocode_candidates(client, query).await?;
        let first = candidates.into_iter().next().ok_or_else(|| {
            WoltError::Location(format!("No geocoding results found for `{query}`"))
        })?;
        (
            first.lat,
            first.lon,
            if args.city.is_empty() {
                first.city
            } else {
                args.city.clone()
            },
            if args.street.is_empty() {
                first.street
            } else {
                args.street.clone()
            },
            if args.building.is_empty() {
                first.house_number
            } else {
                args.building.clone()
            },
            if args.postal_code.is_empty() {
                first.postal_code
            } else {
                args.postal_code.clone()
            },
            first.label,
        )
    } else if let (Some(lat), Some(lon)) = (args.lat, args.lon) {
        (
            lat,
            lon,
            args.city.clone(),
            args.street.clone(),
            args.building.clone(),
            args.postal_code.clone(),
            format!("{lat:.4}, {lon:.4}"),
        )
    } else {
        return Err(WoltError::Validation(
            "Provide either `--geocode <QUERY>` or both `--lat <LAT>` and `--lon <LON>`.".into(),
        ));
    };

    let label = args.label.clone().unwrap_or(default_label);
    let saved = add_local_location(
        client,
        None,
        label,
        city,
        street,
        building,
        args.apartment.clone(),
        postal_code,
        lat,
        lon,
        args.select,
    )?;

    if json {
        return print_json(&saved);
    }
    println!(
        "Saved location `{}` ({}) at {:.5}, {:.5}{}",
        saved.id,
        saved.display_address(),
        saved.lat,
        saved.lon,
        if saved.is_selected { " [ACTIVE]" } else { "" }
    );
    Ok(())
}
