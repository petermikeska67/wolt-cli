use crate::api::client::WoltApiClient;
use crate::api::location::get_current_location;
use crate::api::models::VenueSummary;
use crate::errors::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortField {
    Rating,
    DeliveryTime,
    Price,
}

#[derive(Debug, Clone, Default)]
pub struct DiscoveryFilter {
    pub open_only: bool,
    pub delivery_only: bool,
    pub pickup_only: bool,
    pub sort: Option<SortField>,
    pub query: Option<String>,
    pub limit: usize,
    pub offset: usize,
}

pub async fn discover_venues(
    client: &WoltApiClient,
    filter: &DiscoveryFilter,
) -> Result<Vec<VenueSummary>> {
    let loc = get_current_location(client)?;
    let cache_key = format!(
        "discover:{}:{:.4}:{:.4}",
        client.cfg.general.transport, loc.lat, loc.lon
    );

    let mut venues = if let Some(cached) = client.cache.get::<Vec<VenueSummary>>(&cache_key)? {
        cached
    } else {
        let fresh = client
            .backend()
            .discover_restaurants(loc.lat, loc.lon)
            .await?;
        let _ = client.cache.set(&cache_key, &fresh, 120);
        fresh
    };

    if filter.open_only {
        venues.retain(|v| v.is_open != Some(false));
    }
    if filter.delivery_only {
        venues.retain(|v| v.delivers);
    }
    if filter.pickup_only {
        venues.retain(|v| v.supports_pickup);
    }
    if let Some(ref q) = filter.query {
        let ql = q.trim().to_ascii_lowercase();
        if !ql.is_empty() {
            venues.retain(|v| {
                v.name.to_ascii_lowercase().contains(&ql)
                    || v.short_description
                        .as_deref()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .contains(&ql)
                    || v.tags.iter().any(|t| t.to_ascii_lowercase().contains(&ql))
            });
        }
    }

    if let Some(sort) = filter.sort {
        match sort {
            SortField::Rating => venues.sort_by(|a, b| {
                b.rating_score
                    .unwrap_or(-1.0)
                    .partial_cmp(&a.rating_score.unwrap_or(-1.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
            SortField::DeliveryTime => {
                venues.sort_by_key(|v| v.estimate_minutes.unwrap_or(u32::MAX))
            }
            SortField::Price => venues.sort_by_key(|v| v.delivery_fee_minor.unwrap_or(i64::MAX)),
        }
    }

    let limit = if filter.limit == 0 { 25 } else { filter.limit };
    Ok(venues.into_iter().skip(filter.offset).take(limit).collect())
}
