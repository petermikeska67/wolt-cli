use crate::api::client::WoltApiClient;
use crate::cli::AuthCommand;
use crate::commands::print_json;
use crate::config::TransportMode;
use crate::errors::{Result, WoltError};

pub async fn run(cmd: &AuthCommand, client: &WoltApiClient, json: bool) -> Result<()> {
    let auth = client.auth();
    match cmd {
        AuthCommand::Login { token, no_browser } => {
            let status = auth.login(token.clone(), *no_browser).await?;
            if json {
                return print_json(&status);
            }
            println!("Authentication status: authenticated ({})", status.mode);
            if let Some(name) = status.account_name {
                println!("Account: {name}");
            }
            println!("Storage: {}", status.storage_kind);
            if let Some(mins) = status.access_token_minutes_left {
                println!("Access token TTL: ~{mins} min");
            }
            println!("Refresh token present: {}", status.has_refresh_token);
            println!("{}", status.detail);
        }
        AuthCommand::Logout => {
            auth.logout()?;
            if json {
                return print_json(&serde_json::json!({ "logged_out": true }));
            }
            println!("Cleared stored Wolt session tokens.");
        }
        AuthCommand::Status => {
            let status = auth.status()?;
            if json {
                return print_json(&status);
            }
            println!(
                "Authenticated: {}",
                if status.authenticated { "yes" } else { "no" }
            );
            println!("Transport:     {}", status.mode);
            println!("Storage:       {}", status.storage_kind);
            if let Some(name) = status.account_name {
                println!("Account:       {name}");
            }
            if let Some(mins) = status.access_token_minutes_left {
                println!("Token TTL:     ~{mins} min");
            }
            println!("Refresh token: {}", status.has_refresh_token);
            println!("Detail:        {}", status.detail);
        }
        AuthCommand::Refresh => {
            if client.cfg.general.transport == TransportMode::Mock {
                let status = auth.status()?;
                if !status.authenticated {
                    return Err(WoltError::NotAuthenticated);
                }
                if json {
                    return print_json(&status);
                }
                println!("Mock session refreshed/verified: {}", status.detail);
                return Ok(());
            }

            let sess = client.sessions.load()?.ok_or(WoltError::NotAuthenticated)?;
            auth.refresh_session(&sess).await?;
            let status = auth.status()?;
            if json {
                return print_json(&status);
            }
            println!("Refreshed Wolt access token successfully.");
            if let Some(mins) = status.access_token_minutes_left {
                println!("New token TTL: ~{mins} min");
            }
        }
    }
    Ok(())
}
