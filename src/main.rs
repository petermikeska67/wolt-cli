use clap::{CommandFactory, Parser};
use std::io::{self, IsTerminal};
use std::process::ExitCode;
use woltctl::api::client::WoltApiClient;
use woltctl::cli::{Cli, Commands};
use woltctl::commands;
use woltctl::config::{AppConfig, TransportMode};
use woltctl::errors::{Result, WoltExitCode};
use woltctl::logging::init_logging;
use woltctl::storage::database::Database;
use woltctl::storage::secure_storage::SecureStorage;
use woltctl::tui;

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    init_logging(cli.verbose, cli.quiet);

    match run(cli).await {
        Ok(()) => ExitCode::from(WoltExitCode::Success),
        Err(err) => {
            let code = err.exit_code();
            eprintln!("Error: {err}");
            ExitCode::from(code)
        }
    }
}

async fn run(cli: Cli) -> Result<()> {
    let (mut cfg, cfg_path) = AppConfig::load(cli.config.as_deref())?;
    if cli.mock {
        cfg.general.transport = TransportMode::Mock;
    }

    let db = Database::open_default()?;
    let storage = SecureStorage::open_default()?;
    let client = WoltApiClient::new(cfg.clone(), db, storage)?;

    match cli.command {
        Some(Commands::Ui) => tui::run_tui(&client).await,
        None => {
            if cfg.general.use_tui || (io::stdin().is_terminal() && io::stdout().is_terminal()) {
                tui::run_tui(&client).await
            } else {
                let mut cmd = Cli::command();
                cmd.print_help()?;
                println!();
                Ok(())
            }
        }
        Some(_) => commands::dispatch(&cli, &mut cfg, &cfg_path, &client).await,
    }
}
