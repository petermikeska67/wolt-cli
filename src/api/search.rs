use crate::api::client::WoltApiClient;
use crate::api::location::get_current_location;
use crate::api::models::SearchResults;
use crate::errors::Result;

pub async fn unified_search(client: &WoltApiClient, query: &str) -> Result<SearchResults> {
    let loc = get_current_location(client)?;
    client.backend().search(query, loc.lat, loc.lon).await
}
