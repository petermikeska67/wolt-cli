use crate::api::client::WoltApiClient;
use crate::api::models::OrderTracking;
use crate::api::tracking::{get_tracking, next_poll_interval};
use crate::commands::print_json;
use crate::errors::Result;

pub async fn run(
    client: &WoltApiClient,
    purchase_id: &str,
    watch: bool,
    interval_override: Option<u64>,
    json: bool,
) -> Result<()> {
    let base_secs = interval_override
        .unwrap_or(client.cfg.tracking.poll_interval_seconds)
        .max(5);
    let max_secs = client.cfg.tracking.max_poll_interval_seconds.max(base_secs);

    let mut consecutive_errors = 0u32;
    loop {
        match get_tracking(client, purchase_id).await {
            Ok(t) => {
                consecutive_errors = 0;
                if json {
                    print_json(&t)?;
                } else {
                    print_tracking(&t);
                }

                if !watch || is_terminal_status(&t.status) {
                    break;
                }
            }
            Err(e) => {
                if !watch {
                    return Err(e);
                }
                consecutive_errors = consecutive_errors.saturating_add(1);
                eprintln!("Tracking poll warning: {e}");
            }
        }

        let wait = next_poll_interval(base_secs, max_secs, consecutive_errors);
        if !json {
            println!("Next update in {}s (Ctrl+C to stop)...", wait.as_secs());
        }
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = tokio::signal::ctrl_c() => {
                if !json {
                    println!("Stopped tracking watch.");
                }
                break;
            }
        }
    }
    Ok(())
}

fn is_terminal_status(status: &str) -> bool {
    matches!(
        status.trim().to_ascii_lowercase().as_str(),
        "delivered" | "cancelled" | "canceled" | "rejected" | "failed"
    )
}

pub fn print_tracking(t: &OrderTracking) {
    println!("Order Tracking — {} ({})", t.purchase_id, t.venue_name);
    println!("  Status:   {}", t.status);
    println!("  Stage:    {}", t.preparation_stage);
    if let Some(ref eta) = t.eta_display {
        println!("  ETA:      {eta}");
    }
    if let Some(ref iso) = t.delivery_eta_iso {
        println!("  ETA ISO:  {iso}");
    }
    if let Some(delivering) = t.courier_delivering {
        println!(
            "  Courier:  {}",
            if delivering {
                "delivering your order"
            } else {
                "assigned / handling another stop"
            }
        );
    }
    if let (Some(lat), Some(lon)) = (t.courier_lat, t.courier_lon) {
        println!("  Position: {lat:.5}, {lon:.5}");
    }
    println!("  Web URL:  {}", t.tracking_url);
    println!("  Cancel:   {}", t.cancellation_info);
}
