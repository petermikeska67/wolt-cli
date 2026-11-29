pub mod auth;
pub mod cart;
pub mod checkout;
pub mod config;
pub mod location;
pub mod menu;
pub mod orders;
pub mod restaurants;
pub mod search;
pub mod tracking;

use crate::api::client::WoltApiClient;
use crate::api::promotions::list_available_promotions;
use crate::cli::{Cli, Commands};
use crate::config::{AppConfig, OutputFormat};
use crate::errors::Result;
use serde::Serialize;
use std::path::PathBuf;

pub fn print_json<T: Serialize>(value: &T) -> Result<()> {
    let text = serde_json::to_string_pretty(value)?;
    println!("{text}");
    Ok(())
}

pub fn want_json(cli: &Cli, cfg: &AppConfig) -> bool {
    cli.json || cfg.general.output == OutputFormat::Json
}

pub async fn dispatch(
    cli: &Cli,
    cfg: &mut AppConfig,
    cfg_path: &PathBuf,
    client: &WoltApiClient,
) -> Result<()> {
    let json = want_json(cli, cfg);
    let Some(ref cmd) = cli.command else {
        return Ok(());
    };

    match cmd {
        Commands::Auth { command } => auth::run(command, client, json).await,
        Commands::Location { command } => location::run(command, client, json).await,
        Commands::Restaurants { command } => restaurants::run(command, client, json).await,
        Commands::Search(args) => search::run(args, client, json).await,
        Commands::Menu(args) => menu::run(args, client, json).await,
        Commands::Cart { command } => cart::run(command, client, json).await,
        Commands::Checkout { command } => checkout::run(command, client, json).await,
        Commands::Orders { command } => orders::run(command, client, json).await,
        Commands::Reorder(args) => orders::run_reorder(args, client, json).await,
        Commands::Promotions => run_promotions(client, json).await,
        Commands::Config { command } => config::run(command, cfg, cfg_path, json),
        Commands::Ui => Ok(()), // Handled in main.rs before command dispatch
    }
}

async fn run_promotions(client: &WoltApiClient, json: bool) -> Result<()> {
    let promos = list_available_promotions(client).await?;
    if json {
        return print_json(&promos);
    }
    if promos.is_empty() {
        println!("No promotions reported for the current location.");
        return Ok(());
    }
    println!("Available Wolt Promotions & Offers:");
    for p in promos {
        print!("  - [{}] {}", p.kind, p.title);
        if let Some(desc) = p.description {
            print!(" — {desc}");
        }
        println!();
    }
    Ok(())
}
