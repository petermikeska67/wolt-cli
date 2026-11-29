use crate::api::client::WoltApiClient;
use crate::api::models::VenueDetails;
use crate::errors::Result;

pub async fn get_venue_info(client: &WoltApiClient, slug_or_id: &str) -> Result<VenueDetails> {
    let key = format!("venue:{}:{slug_or_id}", client.cfg.general.transport);
    if let Some(cached) = client.cache.get::<VenueDetails>(&key)? {
        return Ok(cached);
    }
    let details = client.backend().get_venue_details(slug_or_id).await?;
    let _ = client.cache.set(&key, &details, 300);
    Ok(details)
}
