use crate::api::client::WoltApiClient;
use crate::api::location::get_current_location;
use crate::api::models::PromotionBadge;
use crate::errors::Result;

pub async fn list_available_promotions(client: &WoltApiClient) -> Result<Vec<PromotionBadge>> {
    let loc = get_current_location(client)?;
    client.backend().list_promotions(loc.lat, loc.lon).await
}
