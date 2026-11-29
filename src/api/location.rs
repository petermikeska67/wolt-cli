use crate::api::client::WoltApiClient;
use crate::api::models::{GeocodedCandidate, SavedLocation};
use crate::errors::{Result, WoltError};
use crate::utils::validation::validate_coordinates;
use uuid::Uuid;

pub fn list_locations(client: &WoltApiClient) -> Result<Vec<SavedLocation>> {
    client.db.list_locations()
}

pub fn get_current_location(client: &WoltApiClient) -> Result<SavedLocation> {
    if let Some(sel) = client.db.get_selected_location()? {
        return Ok(sel);
    }
    if !client.cfg.location.default_address_id.is_empty() {
        let all = client.db.list_locations()?;
        if let Some(found) = all
            .into_iter()
            .find(|l| l.id == client.cfg.location.default_address_id)
        {
            return Ok(found);
        }
    }
    Err(WoltError::Location(
        "No delivery location selected. Run `woltctl location add` or `woltctl location select` (or sync saved Wolt addresses with `woltctl location sync`).".into(),
    ))
}

#[allow(clippy::too_many_arguments)]
pub fn add_local_location(
    client: &WoltApiClient,
    id: Option<String>,
    label: String,
    city: String,
    street: String,
    building: String,
    apartment: String,
    postal_code: String,
    lat: f64,
    lon: f64,
    select_now: bool,
) -> Result<SavedLocation> {
    validate_coordinates(lat, lon)?;
    let loc = SavedLocation {
        id: id.unwrap_or_else(|| format!("loc-{}", &Uuid::new_v4().simple().to_string()[..8])),
        label,
        city,
        street,
        building,
        apartment,
        postal_code,
        lat,
        lon,
        source: "local".into(),
        is_selected: select_now,
    };
    client.db.upsert_location(&loc, select_now)?;
    let _ = client.cache.invalidate_all();
    Ok(loc)
}

pub fn select_location(client: &WoltApiClient, id: &str) -> Result<SavedLocation> {
    let loc = client.db.select_location(id)?;
    let _ = client.cache.invalidate_all();
    Ok(loc)
}

pub async fn geocode_candidates(
    client: &WoltApiClient,
    query: &str,
) -> Result<Vec<GeocodedCandidate>> {
    client.backend().geocode_address(query).await
}

pub async fn sync_wolt_addresses(client: &WoltApiClient) -> Result<Vec<SavedLocation>> {
    let addrs = client.backend().fetch_wolt_saved_addresses().await?;
    let has_current = client.db.get_selected_location()?.is_some();
    for (idx, a) in addrs.iter().enumerate() {
        let should_select = !has_current && (a.is_selected || idx == 0);
        client.db.upsert_location(a, should_select)?;
    }
    client.db.list_locations()
}
