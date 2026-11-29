use crate::api::client::WoltApiClient;
use crate::api::models::OrderTracking;
use crate::errors::Result;
use std::time::Duration;

pub async fn get_tracking(client: &WoltApiClient, purchase_id: &str) -> Result<OrderTracking> {
    client.backend().get_order_tracking(purchase_id).await
}

pub fn next_poll_interval(base_secs: u64, max_secs: u64, consecutive_errors: u32) -> Duration {
    let mult = 2u64.saturating_pow(consecutive_errors.min(4));
    let secs = base_secs
        .saturating_mul(mult)
        .clamp(5, max_secs.max(base_secs));
    Duration::from_secs(secs)
}
