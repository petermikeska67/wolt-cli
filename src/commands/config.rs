use crate::cli::{CliOutputFormat, CliTransportMode, ConfigCommand};
use crate::commands::print_json;
use crate::config::{AppConfig, OutputFormat, TransportMode};
use crate::errors::{Result, WoltError};
use std::path::PathBuf;

pub fn run(cmd: &ConfigCommand, cfg: &mut AppConfig, cfg_path: &PathBuf, json: bool) -> Result<()> {
    match cmd {
        ConfigCommand::Show => {
            if json {
                return print_json(cfg);
            }
            println!(
                "{}",
                toml::to_string_pretty(cfg)
                    .map_err(|e| WoltError::Config(format!("Serialize failed: {e}")))?
            );
        }
        ConfigCommand::Path => {
            let data_dir = AppConfig::default_data_dir()?;
            if json {
                return print_json(&serde_json::json!({
                    "config_path": cfg_path,
                    "data_dir": data_dir,
                }));
            }
            println!("Config file : {}", cfg_path.display());
            println!("Data dir    : {}", data_dir.display());
        }
        ConfigCommand::SetOutput { format } => {
            cfg.general.output = match format {
                CliOutputFormat::Table => OutputFormat::Table,
                CliOutputFormat::Json => OutputFormat::Json,
            };
            cfg.save(cfg_path)?;
            if json {
                return print_json(cfg);
            }
            println!(
                "Updated default output format and saved {}",
                cfg_path.display()
            );
        }
        ConfigCommand::SetLanguage { language } => {
            let trimmed = language.trim();
            if trimmed.is_empty() {
                return Err(WoltError::Validation("Language cannot be empty".into()));
            }
            cfg.general.language = trimmed.to_string();
            cfg.save(cfg_path)?;
            if json {
                return print_json(cfg);
            }
            println!("Updated app-language to `{}`.", cfg.general.language);
        }
        ConfigCommand::SetTransport { transport } => {
            cfg.general.transport = match transport {
                CliTransportMode::Live => TransportMode::Live,
                CliTransportMode::Mock => TransportMode::Mock,
            };
            cfg.save(cfg_path)?;
            if json {
                return print_json(cfg);
            }
            println!(
                "Updated default transport mode to `{}`.",
                cfg.general.transport
            );
        }
        ConfigCommand::SetPollInterval { seconds } => {
            if *seconds < 5 {
                return Err(WoltError::Validation(
                    "Poll interval must be at least 5 seconds".into(),
                ));
            }
            cfg.tracking.poll_interval_seconds = *seconds;
            cfg.save(cfg_path)?;
            if json {
                return print_json(cfg);
            }
            println!("Updated tracking poll interval to {}s.", *seconds);
        }
    }
    Ok(())
}
