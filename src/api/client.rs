use crate::api::auth::AuthService;
use crate::api::models::*;
use crate::api::session::SessionManager;
use crate::api::transport::{HttpTransport, WOLT_CLIENT_VERSION, WOLT_SESSION_SENTINEL};
use crate::config::{AppConfig, TransportMode};
use crate::errors::{Result, WoltError};
use crate::storage::cache::ResponseCache;
use crate::storage::database::Database;
use crate::storage::secure_storage::SecureStorage;
use crate::utils::formatting::format_money;
use crate::utils::localization::resolve_currency;
use crate::utils::validation::is_venue_object_id;
use async_trait::async_trait;
use chrono::Utc;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

#[async_trait]
pub trait WoltBackend: Send + Sync {
    fn mode(&self) -> TransportMode;

    async fn fetch_wolt_saved_addresses(&self) -> Result<Vec<SavedLocation>>;
    async fn geocode_address(&self, query: &str) -> Result<Vec<GeocodedCandidate>>;

    async fn discover_restaurants(&self, lat: f64, lon: f64) -> Result<Vec<VenueSummary>>;
    async fn search(&self, query: &str, lat: f64, lon: f64) -> Result<SearchResults>;
    async fn get_venue_details(&self, slug_or_id: &str) -> Result<VenueDetails>;
    async fn get_menu(&self, slug: &str) -> Result<MenuData>;
    async fn get_category_items(&self, slug: &str, category_slug: &str) -> Result<Vec<MenuItem>>;
    async fn search_venue_items(&self, slug: &str, query: &str) -> Result<Vec<MenuItem>>;

    async fn list_baskets(&self, lat: f64, lon: f64) -> Result<Vec<Basket>>;
    async fn write_basket(
        &self,
        venue_id: &str,
        currency: &str,
        items: &[BasketItem],
    ) -> Result<()>;
    async fn delete_basket(&self, basket_id: &str) -> Result<()>;

    async fn list_payment_methods(&self) -> Result<Vec<PaymentMethod>>;
    async fn preview_checkout(
        &self,
        basket: &Basket,
        lat: f64,
        lon: f64,
        delivery_address_label: &str,
        tip_minor: i64,
        promo_code: Option<&str>,
    ) -> Result<CheckoutPreview>;

    async fn submit_order(
        &self,
        preview: &CheckoutPreview,
        idempotency_key: &str,
    ) -> Result<OrderSubmissionResult>;

    async fn list_active_orders(&self, limit: usize) -> Result<Vec<OrderSummary>>;
    async fn list_order_history(&self, limit: usize, skip: usize) -> Result<Vec<OrderSummary>>;
    async fn get_order_details(&self, purchase_id: &str) -> Result<OrderSummary>;
    async fn get_order_tracking(&self, purchase_id: &str) -> Result<OrderTracking>;
    async fn cancel_order(&self, purchase_id: &str) -> Result<String>;
    async fn list_promotions(&self, lat: f64, lon: f64) -> Result<Vec<PromotionBadge>>;
}

pub struct WoltApiClient {
    pub cfg: AppConfig,
    pub db: Database,
    pub cache: ResponseCache,
    pub sessions: Arc<SessionManager>,
    pub transport: HttpTransport,
    backend: Arc<dyn WoltBackend>,
}

impl WoltApiClient {
    pub fn new(cfg: AppConfig, db: Database, storage: SecureStorage) -> Result<Self> {
        let transport = HttpTransport::new(&cfg.network)?;
        let sessions = Arc::new(SessionManager::new(storage));
        let cache = ResponseCache::new(db.clone());
        let backend: Arc<dyn WoltBackend> = match cfg.general.transport {
            TransportMode::Live => Arc::new(LiveWoltBackend::new(
                cfg.clone(),
                transport.clone(),
                sessions.clone(),
            )),
            TransportMode::Mock => Arc::new(MockWoltBackend::with_db(db.clone())),
        };

        Ok(Self {
            cfg,
            db,
            cache,
            sessions,
            transport,
            backend,
        })
    }

    pub fn with_custom_backend(
        cfg: AppConfig,
        db: Database,
        storage: SecureStorage,
        backend: Arc<dyn WoltBackend>,
    ) -> Result<Self> {
        let transport = HttpTransport::new(&cfg.network)?;
        let sessions = Arc::new(SessionManager::new(storage));
        let cache = ResponseCache::new(db.clone());
        Ok(Self {
            cfg,
            db,
            cache,
            sessions,
            transport,
            backend,
        })
    }

    pub fn auth(&self) -> AuthService<'_> {
        AuthService::new(&self.cfg, &self.transport, &self.sessions)
    }

    pub fn backend(&self) -> &dyn WoltBackend {
        self.backend.as_ref()
    }
}

// ============================================================================
// Live Wolt Backend (verified consumer-api.wolt.com / restaurant-api.wolt.com)
// ============================================================================

pub struct LiveWoltBackend {
    cfg: AppConfig,
    transport: HttpTransport,
    sessions: Arc<SessionManager>,
    anonymous_client_id: String,
}

impl LiveWoltBackend {
    pub fn new(cfg: AppConfig, transport: HttpTransport, sessions: Arc<SessionManager>) -> Self {
        Self {
            cfg,
            transport,
            sessions,
            anonymous_client_id: Uuid::new_v4().to_string(),
        }
    }

    async fn public_get(&self, url: &str) -> Result<Value> {
        let resp = self
            .transport
            .get(
                url,
                &[
                    ("app-language", self.cfg.general.language.as_str()),
                    ("platform", "Web"),
                    ("client-version", WOLT_CLIENT_VERSION),
                    ("clientversionnumber", WOLT_CLIENT_VERSION),
                    ("w-wolt-session-id", WOLT_SESSION_SENTINEL),
                    ("x-wolt-web-clientid", self.anonymous_client_id.as_str()),
                    ("accept", "application/json"),
                ],
            )
            .await?;
        parse_json_response(url, resp.status, &resp.body)
    }

    async fn public_post(&self, url: &str, body: &Value) -> Result<Value> {
        let resp = self
            .transport
            .post_json_idempotent(
                url,
                &[
                    ("app-language", self.cfg.general.language.as_str()),
                    ("platform", "Web"),
                    ("client-version", WOLT_CLIENT_VERSION),
                    ("clientversionnumber", WOLT_CLIENT_VERSION),
                    ("w-wolt-session-id", WOLT_SESSION_SENTINEL),
                    ("x-wolt-web-clientid", self.anonymous_client_id.as_str()),
                    ("accept", "application/json"),
                ],
                body,
            )
            .await?;
        parse_json_response(url, resp.status, &resp.body)
    }

    async fn authed_get(&self, url: &str) -> Result<Value> {
        let auth = AuthService::new(&self.cfg, &self.transport, &self.sessions);
        let (token, cid) = auth.get_valid_access_token().await?;
        let resp = self.send_authed_get(url, &token, &cid).await?;
        if resp.status == 401 {
            let sess = self.sessions.load()?.ok_or(WoltError::SessionExpired)?;
            let refreshed = auth.refresh_session(&sess).await?;
            let new_tok = refreshed.access_token.ok_or(WoltError::SessionExpired)?;
            let resp2 = self.send_authed_get(url, &new_tok, &cid).await?;
            return parse_json_response(url, resp2.status, &resp2.body);
        }
        parse_json_response(url, resp.status, &resp.body)
    }

    async fn send_authed_get(
        &self,
        url: &str,
        token: &str,
        client_id: &str,
    ) -> Result<crate::api::transport::HttpResponse> {
        let bearer = format!("Bearer {token}");
        self.transport
            .get(
                url,
                &[
                    ("authorization", bearer.as_str()),
                    ("app-language", self.cfg.general.language.as_str()),
                    ("platform", "Web"),
                    ("client-version", WOLT_CLIENT_VERSION),
                    ("clientversionnumber", WOLT_CLIENT_VERSION),
                    ("w-wolt-session-id", WOLT_SESSION_SENTINEL),
                    ("x-wolt-web-clientid", client_id),
                    ("accept", "application/json"),
                ],
            )
            .await
    }

    async fn authed_post_once(&self, url: &str, body: &Value) -> Result<Value> {
        let auth = AuthService::new(&self.cfg, &self.transport, &self.sessions);
        let (token, cid) = auth.get_valid_access_token().await?;
        let resp = self.send_authed_post(url, &token, &cid, body).await?;
        if resp.status == 401 {
            let sess = self.sessions.load()?.ok_or(WoltError::SessionExpired)?;
            let refreshed = auth.refresh_session(&sess).await?;
            let new_tok = refreshed.access_token.ok_or(WoltError::SessionExpired)?;
            let resp2 = self.send_authed_post(url, &new_tok, &cid, body).await?;
            return parse_json_response(url, resp2.status, &resp2.body);
        }
        parse_json_response(url, resp.status, &resp.body)
    }

    async fn send_authed_post(
        &self,
        url: &str,
        token: &str,
        client_id: &str,
        body: &Value,
    ) -> Result<crate::api::transport::HttpResponse> {
        let bearer = format!("Bearer {token}");
        self.transport
            .post_json_once(
                url,
                &[
                    ("authorization", bearer.as_str()),
                    ("app-language", self.cfg.general.language.as_str()),
                    ("platform", "Web"),
                    ("client-version", WOLT_CLIENT_VERSION),
                    ("clientversionnumber", WOLT_CLIENT_VERSION),
                    ("w-wolt-session-id", WOLT_SESSION_SENTINEL),
                    ("x-wolt-web-clientid", client_id),
                    ("accept", "application/json"),
                ],
                body,
            )
            .await
    }
}

#[async_trait]
impl WoltBackend for LiveWoltBackend {
    fn mode(&self) -> TransportMode {
        TransportMode::Live
    }

    async fn fetch_wolt_saved_addresses(&self) -> Result<Vec<SavedLocation>> {
        let url = format!(
            "{}/v2/delivery/info",
            self.cfg.network.restaurant_api_base.trim_end_matches('/')
        );
        let v = self.authed_get(&url).await?;
        let rows = v
            .get("results")
            .or_else(|| v.get("addresses"))
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();

        let mut out = Vec::new();
        for row in rows {
            let coords = row
                .pointer("/location/user_coordinates/coordinates")
                .or_else(|| row.pointer("/location/google_place_coordinates/coordinates"))
                .and_then(|x| x.as_array());
            let (Some(lon), Some(lat)) = (
                coords.and_then(|c| c.first()).and_then(|n| n.as_f64()),
                coords.and_then(|c| c.get(1)).and_then(|n| n.as_f64()),
            ) else {
                continue;
            };
            let id = val_str(row.get("id").or_else(|| row.get("address_id")));
            let street = row
                .pointer("/location/street")
                .or_else(|| row.pointer("/location/address"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let building = row
                .pointer("/location/building_number")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let apartment = row
                .pointer("/location/apartment")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let postal_code = row
                .pointer("/location/post_code")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let city = row
                .pointer("/location/city")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let alias = row
                .get("alias")
                .or_else(|| row.get("label_type"))
                .and_then(|x| x.as_str())
                .unwrap_or("Wolt Address")
                .to_string();

            out.push(SavedLocation {
                id: if id.is_empty() {
                    format!("wolt-{lat:.4}-{lon:.4}")
                } else {
                    id
                },
                label: alias,
                city,
                street,
                building,
                apartment,
                postal_code,
                lat,
                lon,
                source: "wolt-account".into(),
                is_selected: false,
            });
        }
        Ok(out)
    }

    async fn geocode_address(&self, query: &str) -> Result<Vec<GeocodedCandidate>> {
        let mut url = url::Url::parse(&format!(
            "{}/search",
            self.cfg.network.nominatim_base.trim_end_matches('/')
        ))
        .map_err(|e| WoltError::Config(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("format", "json")
            .append_pair("addressdetails", "1")
            .append_pair("limit", "5")
            .append_pair("q", query);

        let resp = self
            .transport
            .get(url.as_str(), &[("accept", "application/json")])
            .await?;
        let arr: Vec<Value> =
            serde_json::from_str(&resp.body).map_err(|e| WoltError::SchemaMismatch {
                endpoint: "nominatim/search".into(),
                detail: e.to_string(),
            })?;

        let mut out = Vec::new();
        for row in arr {
            let lat = row
                .get("lat")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<f64>().ok());
            let lon = row
                .get("lon")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<f64>().ok());
            if let (Some(lat), Some(lon)) = (lat, lon) {
                let addr = row.get("address").unwrap_or(&Value::Null);
                let city = addr
                    .get("city")
                    .or_else(|| addr.get("town"))
                    .or_else(|| addr.get("village"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let street = addr
                    .get("road")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let house_number = addr
                    .get("house_number")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let postal_code = addr
                    .get("postcode")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                out.push(GeocodedCandidate {
                    label: row
                        .get("display_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or(query)
                        .to_string(),
                    lat,
                    lon,
                    city,
                    street,
                    house_number,
                    postal_code,
                });
            }
        }
        Ok(out)
    }

    async fn discover_restaurants(&self, lat: f64, lon: f64) -> Result<Vec<VenueSummary>> {
        let url = format!(
            "{}/v1/pages/restaurants?lat={lat}&lon={lon}",
            self.cfg.network.consumer_api_base.trim_end_matches('/')
        );
        let v = self.public_get(&url).await?;
        Ok(extract_venues_from_sections(&v))
    }

    async fn search(&self, query: &str, lat: f64, lon: f64) -> Result<SearchResults> {
        let url = format!(
            "{}/v1/pages/search",
            self.cfg.network.restaurant_api_base.trim_end_matches('/')
        );
        let item_resp = self
            .public_post(
                &url,
                &json!({ "q": query, "target": "items", "lat": lat, "lon": lon }),
            )
            .await?;

        let items = extract_item_search_hits(&item_resp);
        let mut venues = extract_venues_from_sections(&item_resp);

        // Also query global mixed search (`target: null`) to capture venue-only matches.
        if let Ok(venue_resp) = self
            .public_post(
                &url,
                &json!({ "q": query, "target": Value::Null, "lat": lat, "lon": lon }),
            )
            .await
        {
            let mut seen: HashSet<String> = venues.iter().map(|v| v.id.clone()).collect();
            for v in extract_venues_from_sections(&venue_resp) {
                if seen.insert(v.id.clone()) {
                    venues.push(v);
                }
            }
        }

        Ok(SearchResults {
            query: query.to_string(),
            venues,
            items,
        })
    }

    async fn get_venue_details(&self, slug_or_id: &str) -> Result<VenueDetails> {
        let base = self.cfg.network.consumer_api_base.trim_end_matches('/');
        let static_url = format!("{base}/order-xp/web/v1/pages/venue/slug/{slug_or_id}/static");
        let st_json = self.public_get(&static_url).await?;
        let st_venue = st_json
            .get("venue")
            .ok_or_else(|| WoltError::VenueUnavailable {
                venue: slug_or_id.into(),
                reason: " (venue static metadata missing)".into(),
            })?;

        let mut summary = parse_venue_summary(st_venue);

        let dyn_url = format!(
            "{base}/order-xp/web/v1/venue/slug/{slug_or_id}/dynamic/?selected_delivery_method=homedelivery"
        );
        let mut open_status_text = None;
        if let Ok(dy_json) = self.public_get(&dyn_url).await {
            if let Some(min_ord) = dy_json.get("order_minimum").and_then(|v| v.as_i64()) {
                summary.min_order_minor = Some(min_ord);
            }
            if let Some(dy_venue) = dy_json.get("venue") {
                if let Some(open) = dy_venue
                    .pointer("/open_status/is_open")
                    .and_then(|v| v.as_bool())
                {
                    summary.is_open = Some(open);
                } else if let Some(online) = dy_venue.get("online").and_then(|v| v.as_bool()) {
                    summary.is_open = Some(online);
                }
                open_status_text = dy_venue
                    .pointer("/open_status/value")
                    .and_then(|v| v.as_str())
                    .map(String::from);
                if let Some(promos) = dy_venue.get("promotions").and_then(|v| v.as_array()) {
                    summary.promotions = parse_promotions_array(promos);
                }
            }
            if let Some(discounts) = dy_json
                .pointer("/venue_raw/discounts")
                .and_then(|v| v.as_array())
            {
                for d in discounts {
                    if let Some(title) = d
                        .get("title")
                        .or_else(|| d.get("description"))
                        .and_then(|v| v.as_str())
                    {
                        summary.promotions.push(PromotionBadge {
                            title: title.to_string(),
                            kind: "auto-applied".into(),
                            promo_id: d.get("id").and_then(|v| v.as_str()).map(String::from),
                            description: d
                                .get("description")
                                .and_then(|v| v.as_str())
                                .map(String::from),
                        });
                    }
                }
            }
        }

        let opening_times = st_venue
            .get("opening_times_schedule")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .map(|d| OpeningHoursDay {
                        day: d.get("day").and_then(|v| v.as_str()).unwrap_or("").into(),
                        times: d
                            .get("formatted_times")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .into(),
                    })
                    .collect()
            })
            .unwrap_or_default();

        let delivery_methods = st_venue
            .get("delivery_methods")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();

        Ok(VenueDetails {
            summary,
            description: st_venue
                .get("description")
                .and_then(|v| v.as_str())
                .map(String::from),
            open_status_text,
            opening_times,
            delivery_methods,
            share_url: st_venue
                .get("share_url")
                .and_then(|v| v.as_str())
                .map(String::from),
            phone: st_venue
                .get("phone")
                .and_then(|v| v.as_str())
                .map(String::from),
            website: st_venue
                .get("website")
                .and_then(|v| v.as_str())
                .map(String::from),
            timezone: st_venue
                .get("timezone")
                .and_then(|v| v.as_str())
                .map(String::from),
        })
    }

    async fn get_menu(&self, slug: &str) -> Result<MenuData> {
        let venue = self.get_venue_details(slug).await?;
        let currency = venue
            .summary
            .currency
            .clone()
            .unwrap_or_else(|| "EUR".into());

        let url = format!(
            "{}/consumer-api/consumer-assortment/v1/venues/slug/{slug}/assortment",
            self.cfg.network.consumer_api_base.trim_end_matches('/')
        );
        let a = self.public_get(&url).await?;
        Ok(parse_assortment_menu(venue, &a, &currency))
    }

    async fn get_category_items(&self, slug: &str, category_slug: &str) -> Result<Vec<MenuItem>> {
        let venue = self.get_venue_details(slug).await?;
        let currency = venue.summary.currency.unwrap_or_else(|| "EUR".into());
        let url = format!(
            "{}/consumer-api/consumer-assortment/v1/venues/slug/{slug}/assortment/categories/slug/{category_slug}",
            self.cfg.network.consumer_api_base.trim_end_matches('/')
        );
        let v = self.public_get(&url).await?;
        let defs = build_option_def_map(&v);
        Ok(v.get("items")
            .and_then(|x| x.as_array())
            .map(|arr| {
                arr.iter()
                    .map(|it| parse_assortment_item(it, &defs, &currency, Some(category_slug)))
                    .collect()
            })
            .unwrap_or_default())
    }

    async fn search_venue_items(&self, slug: &str, query: &str) -> Result<Vec<MenuItem>> {
        let venue = self.get_venue_details(slug).await?;
        let currency = venue.summary.currency.unwrap_or_else(|| "EUR".into());
        let url = format!(
            "{}/consumer-api/consumer-assortment/v1/venues/slug/{slug}/assortment/items/search",
            self.cfg.network.consumer_api_base.trim_end_matches('/')
        );
        let v = self.public_post(&url, &json!({ "q": query })).await?;
        let defs = build_option_def_map(&v);
        Ok(v.get("items")
            .and_then(|x| x.as_array())
            .map(|arr| {
                arr.iter()
                    .map(|it| parse_assortment_item(it, &defs, &currency, None))
                    .collect()
            })
            .unwrap_or_default())
    }

    async fn list_baskets(&self, lat: f64, lon: f64) -> Result<Vec<Basket>> {
        let url = format!(
            "{}/order-xp/web/v1/pages/baskets?lat={lat}&lon={lon}",
            self.cfg.network.consumer_api_base.trim_end_matches('/')
        );
        let v = self.authed_get(&url).await?;
        let arr = v
            .get("baskets")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr.into_iter().map(parse_wolt_basket).collect())
    }

    async fn write_basket(
        &self,
        venue_id: &str,
        currency: &str,
        items: &[BasketItem],
    ) -> Result<()> {
        if !is_venue_object_id(venue_id) {
            return Err(WoltError::Validation(format!(
                "Venue ID `{venue_id}` is not a 24-hex Wolt ObjectID (slugs create phantom baskets)"
            )));
        }
        let url = format!(
            "{}/order-xp/v1/baskets",
            self.cfg.network.consumer_api_base.trim_end_matches('/')
        );
        let payload_items: Vec<Value> = items
            .iter()
            .map(|it| {
                let mut obj = json!({
                    "id": it.item_id,
                    "count": it.count,
                    "name": it.name,
                    "price": it.unit_price_minor,
                    "options": it.options.iter().map(|g| json!({
                        "id": g.group_id,
                        "values": g.values.iter().map(|val| json!({
                            "id": val.id,
                            "count": val.count.max(1),
                            "price": val.price_minor
                        })).collect::<Vec<_>>()
                    })).collect::<Vec<_>>(),
                    "substitution_settings": { "is_allowed": true }
                });
                if let Some(g) = it.grams {
                    obj["weighted_item_info"] = json!({
                        "count": it.count,
                        "purchased_weight_in_grams": g,
                        "weighted_item_input_type": "grams"
                    });
                }
                obj
            })
            .collect();

        let body = json!({
            "items": payload_items,
            "venue_id": venue_id,
            "currency": currency,
        });
        self.authed_post_once(&url, &body).await?;
        Ok(())
    }

    async fn delete_basket(&self, basket_id: &str) -> Result<()> {
        let url = format!(
            "{}/order-xp/v1/baskets/bulk/delete",
            self.cfg.network.consumer_api_base.trim_end_matches('/')
        );
        self.authed_post_once(&url, &json!({ "ids": [basket_id] }))
            .await?;
        Ok(())
    }

    async fn list_payment_methods(&self) -> Result<Vec<PaymentMethod>> {
        let url = format!(
            "{}/v3/user/me/payment_methods",
            self.cfg.network.restaurant_api_base.trim_end_matches('/')
        );
        let v = self.authed_get(&url).await?;
        let arr = v
            .get("results")
            .or_else(|| v.as_array().map(|_| &v))
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .into_iter()
            .map(|p| PaymentMethod {
                id: val_str(p.get("id")),
                label: p
                    .get("summary")
                    .or_else(|| p.get("name"))
                    .or_else(|| p.get("type"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("Saved payment method")
                    .to_string(),
                method_type: p
                    .get("type")
                    .and_then(|x| x.as_str())
                    .unwrap_or("card")
                    .to_string(),
                is_default: p.get("default").and_then(|x| x.as_bool()).unwrap_or(false),
            })
            .collect())
    }

    async fn preview_checkout(
        &self,
        basket: &Basket,
        lat: f64,
        lon: f64,
        delivery_address_label: &str,
        tip_minor: i64,
        promo_code: Option<&str>,
    ) -> Result<CheckoutPreview> {
        let country = basket
            .country
            .clone()
            .unwrap_or_else(|| "FIN".into())
            .to_ascii_uppercase();
        let currency = resolve_currency(Some(&basket.currency), None, Some(&country))
            .ok_or_else(|| WoltError::CheckoutFailed("Cannot resolve basket currency".into()))?;

        let menu_items: Vec<Value> = basket
            .items
            .iter()
            .map(|it| {
                let cat_id = it.category_id.clone().unwrap_or_else(|| it.item_id.clone());
                json!({
                    "id": it.item_id,
                    "venue_id": basket.venue_id,
                    "count": it.count,
                    "base_price": it.unit_price_minor,
                    "end_amount": it.total_price_minor,
                    "is_weighted_item": it.grams.is_some(),
                    "category_id": cat_id,
                    "category_ids": [cat_id],
                    "alcohol_permille": 0,
                    "exclude_from_credits": false,
                    "exclude_from_discounts": false,
                    "exclude_from_discounts_min_basket": false,
                    "restrictions": [],
                    "age_limit": Value::Null,
                    "options": it.options.iter().map(|g| json!({
                        "id": g.group_id,
                        "values": g.values.iter().map(|v| json!({
                            "id": v.id,
                            "count": v.count.max(1),
                            "price": v.price_minor
                        })).collect::<Vec<_>>()
                    })).collect::<Vec<_>>()
                })
            })
            .collect();

        let promo_ids: Vec<&str> = promo_code.into_iter().collect();
        let payload = json!({
            "purchase_plan": {
                "venue": {
                    "id": basket.venue_id,
                    "currency": currency,
                    "country": country
                },
                "delivery_method": "homedelivery",
                "menu_items": menu_items,
                "use_promo_discount_ids": promo_ids,
                "courier_tip": tip_minor,
                "use_cash": false,
                "use_credits_and_tokens": false,
                "use_loyalty_points_amount": 0,
                "use_promo_surcharge_ids": [],
                "payment_methods": [],
                "is_priority_delivery": false,
                "delivery": {
                    "delivery_coordinates": { "latitude": lat, "longitude": lon }
                }
            }
        });

        let url = format!(
            "{}/order-xp/web/v2/pages/checkout",
            self.cfg.network.consumer_api_base.trim_end_matches('/')
        );
        let j = self.authed_post_once(&url, &payload).await?;

        let mut extra_rows = Vec::new();
        let mut delivery_fee_minor = 0;
        let mut service_fee_minor = 0;
        let mut tax_minor = 0;
        let mut discount_minor = 0;
        let mut credits_minor = 0;

        if let Some(rows) = j.get("checkout_rows").and_then(|v| v.as_array()) {
            for r in rows {
                let label = r
                    .get("label")
                    .or_else(|| r.get("title"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("Fee")
                    .to_string();
                let amount_obj = r
                    .pointer("/amount_row/amount")
                    .or_else(|| r.pointer("/price_total_amount_row/amount"))
                    .or_else(|| r.get("amount"));
                let amount_minor = amount_obj
                    .and_then(|a| {
                        a.as_i64()
                            .or_else(|| a.get("amount").and_then(|x| x.as_i64()))
                    })
                    .unwrap_or(0);
                let formatted = amount_obj
                    .and_then(|a| a.get("formatted_amount"))
                    .and_then(|v| v.as_str())
                    .map(String::from);
                let lower = label.to_ascii_lowercase();
                if lower.contains("delivery") {
                    delivery_fee_minor += amount_minor;
                } else if lower.contains("service") {
                    service_fee_minor += amount_minor;
                } else if lower.contains("tax") || lower.contains("vat") {
                    tax_minor += amount_minor;
                } else if lower.contains("credit") || lower.contains("token") {
                    credits_minor += amount_minor.abs();
                } else if lower.contains("discount") || lower.contains("promo") {
                    discount_minor += amount_minor.abs();
                }
                extra_rows.push(CheckoutRow {
                    label,
                    amount_minor,
                    formatted,
                });
            }
        }

        let payable = j
            .get("payable_amount")
            .and_then(|v| v.as_i64())
            .unwrap_or(basket.subtotal_minor + delivery_fee_minor + service_fee_minor + tip_minor);

        let offers = j
            .get("offers")
            .and_then(|v| v.as_array())
            .map(|arr| parse_promotions_array(arr))
            .unwrap_or_default();

        let pms = self.list_payment_methods().await.unwrap_or_default();
        let payment_summary = pms
            .iter()
            .find(|p| p.is_default)
            .or(pms.first())
            .map(|p| p.label.clone())
            .unwrap_or_else(|| "Wolt saved payment method (authorized on wolt.com)".into());

        let web_checkout_url = match &basket.venue_slug {
            Some(slug) => format!(
                "{}/{}/venue/{slug}/checkout",
                self.cfg.network.web_base.trim_end_matches('/'),
                self.cfg.general.language
            ),
            None => format!(
                "{}/{}/checkout",
                self.cfg.network.web_base.trim_end_matches('/'),
                self.cfg.general.language
            ),
        };

        Ok(CheckoutPreview {
            checkout_id: j.get("id").and_then(|v| v.as_str()).map(String::from),
            basket_id: basket.id.clone(),
            venue_id: basket.venue_id.clone(),
            venue_slug: basket.venue_slug.clone(),
            venue_name: basket.venue_name.clone(),
            delivery_address: delivery_address_label.to_string(),
            items: basket.items.clone(),
            subtotal_minor: basket.subtotal_minor,
            delivery_fee_minor,
            service_fee_minor,
            tax_minor,
            discount_minor,
            credits_minor,
            tip_minor,
            payable_amount_minor: payable,
            currency,
            eta_display: j
                .pointer("/delivery_configs/0/estimate_range")
                .and_then(|v| v.as_str())
                .unwrap_or("30-45 min")
                .to_string(),
            payment_summary,
            available_offers: offers,
            extra_rows,
            web_checkout_url,
        })
    }

    async fn submit_order(
        &self,
        preview: &CheckoutPreview,
        _idempotency_key: &str,
    ) -> Result<OrderSubmissionResult> {
        // Honest limitation documented in `docs/api-research.md`:
        // Wolt's consumer payment authorization endpoint (Adyen / 3DS / Apple Pay / Google Pay)
        // is not publicly verified or safe for raw headless HTTP execution. Rather than inventing
        // an endpoint, return a structured handoff pointing to the synced basket's web checkout URL.
        Err(WoltError::UnsupportedOperation(format!(
            "Wolt's final consumer payment execution (3DS / Adyen / Apple Pay) is not exposed via a verified headless API.\nYour basket ({}) is synced on Wolt servers with authoritative total {}.\nComplete payment safely in your browser at:\n    {}",
            preview.basket_id,
            format_money(preview.payable_amount_minor, &preview.currency),
            preview.web_checkout_url
        )))
    }

    async fn list_active_orders(&self, limit: usize) -> Result<Vec<OrderSummary>> {
        let url = format!(
            "{}/order-xp/web/v1/pages/orders?limit={limit}",
            self.cfg.network.consumer_api_base.trim_end_matches('/')
        );
        let v = self.authed_get(&url).await?;
        let mut raw_orders = Vec::new();
        if let Some(arr) = v.get("orders").and_then(|x| x.as_array()) {
            raw_orders.extend(arr.iter().cloned());
        } else if let Some(secs) = v.get("sections").and_then(|x| x.as_array()) {
            for s in secs {
                if let Some(items) = s.get("items").and_then(|x| x.as_array()) {
                    raw_orders.extend(items.iter().cloned());
                }
            }
        }
        Ok(raw_orders
            .into_iter()
            .take(limit)
            .map(|o| parse_order_summary(&o, true))
            .filter(|o| o.is_active)
            .collect())
    }

    async fn list_order_history(&self, limit: usize, skip: usize) -> Result<Vec<OrderSummary>> {
        let url = format!(
            "{}/order-tracking-api/v1/order_history/?limit={limit}&skip={skip}",
            self.cfg.network.consumer_api_base.trim_end_matches('/')
        );
        let v = self.authed_get(&url).await?;
        let arr = v
            .get("orders")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .into_iter()
            .map(|o| parse_order_summary(&o, false))
            .collect())
    }

    async fn get_order_details(&self, purchase_id: &str) -> Result<OrderSummary> {
        let url = format!(
            "{}/order-tracking-api/v1/order_history/purchase/{}?tips_use_percentage=true",
            self.cfg.network.consumer_api_base.trim_end_matches('/'),
            purchase_id
        );
        let v = self.authed_get(&url).await?;
        Ok(parse_order_summary(&v, false))
    }

    async fn get_order_tracking(&self, purchase_id: &str) -> Result<OrderTracking> {
        let url = format!(
            "{}/v2/order_details/purchase_tracking/{}",
            self.cfg.network.restaurant_api_base.trim_end_matches('/'),
            purchase_id
        );
        let v = self.authed_get(&url).await?;
        let detail = v
            .get("order_details")
            .and_then(|x| x.as_array())
            .and_then(|a| a.first())
            .unwrap_or(&v);

        let status = detail
            .get("status")
            .and_then(|x| x.as_str())
            .unwrap_or("unknown")
            .to_string();
        let eta_display = detail
            .get("client_pre_estimate")
            .and_then(|x| x.as_str())
            .map(String::from);
        let delivery_eta_iso = detail
            .get("delivery_eta")
            .or_else(|| detail.get("delivery_eta_max"))
            .and_then(|x| x.as_str())
            .map(String::from);

        let mut courier_delivering = None;
        let mut courier_lat = None;
        let mut courier_lon = None;
        if let Some(drivers) = detail.get("drivers").and_then(|x| x.as_array()) {
            for d in drivers {
                if d.get("delivering_your_order").and_then(|x| x.as_bool()) == Some(true) {
                    courier_delivering = Some(true);
                    if let Some(coords) = d.get("location").and_then(|x| x.as_array()) {
                        courier_lon = coords.first().and_then(|n| n.as_f64());
                        courier_lat = coords.get(1).and_then(|n| n.as_f64());
                    }
                    break;
                }
            }
        }

        Ok(OrderTracking {
            purchase_id: purchase_id.to_string(),
            venue_name: detail
                .get("venue_name")
                .and_then(|x| x.as_str())
                .unwrap_or("Wolt Venue")
                .to_string(),
            status: status.clone(),
            preparation_stage: status,
            eta_display,
            delivery_eta_iso,
            courier_delivering,
            courier_lat,
            courier_lon,
            tracking_url: format!(
                "{}/{}/me/orders/{}",
                self.cfg.network.web_base.trim_end_matches('/'),
                self.cfg.general.language,
                purchase_id
            ),
            cancellation_info: "Wolt consumer API does not expose an unverified self-cancellation endpoint; check cancellation eligibility on the Wolt tracking page or Wolt Support.".into(),
            cancellable_via_api: false,
        })
    }

    async fn cancel_order(&self, purchase_id: &str) -> Result<String> {
        Err(WoltError::UnsupportedOperation(format!(
            "Wolt does not expose a documented consumer self-cancellation API endpoint. Open {}/{}/me/orders/{} or contact Wolt Support.",
            self.cfg.network.web_base.trim_end_matches('/'),
            self.cfg.general.language,
            purchase_id
        )))
    }

    async fn list_promotions(&self, lat: f64, lon: f64) -> Result<Vec<PromotionBadge>> {
        let venues = self.discover_restaurants(lat, lon).await?;
        let mut promos = Vec::new();
        for v in venues {
            for p in v.promotions {
                promos.push(PromotionBadge {
                    title: format!("{}: {}", v.name, p.title),
                    kind: p.kind,
                    promo_id: p.promo_id,
                    description: p.description,
                });
            }
            if v.wolt_plus {
                promos.push(PromotionBadge {
                    title: format!("{}: Wolt+ eligible", v.name),
                    kind: "wolt-plus".into(),
                    promo_id: None,
                    description: Some("Zero delivery fee with active Wolt+ subscription".into()),
                });
            }
        }

        // Also check Wolt+ subscription if authenticated (best-effort)
        let sub_url = format!(
            "{}/subscriptions-api/v1/subscriptions",
            self.cfg.network.consumer_api_base.trim_end_matches('/')
        );
        if let Ok(sub) = self.authed_get(&sub_url).await {
            if let Some(arr) = sub.as_array() {
                for s in arr {
                    if let Some(title) = s
                        .get("title")
                        .or_else(|| s.get("status"))
                        .and_then(|x| x.as_str())
                    {
                        promos.push(PromotionBadge {
                            title: format!("Wolt+ Subscription: {title}"),
                            kind: "wolt-plus".into(),
                            promo_id: None,
                            description: None,
                        });
                    }
                }
            }
        }
        Ok(promos)
    }
}

// ============================================================================
// Explicit Mock Backend (ONLY used when `--mock` or tests explicitly select it)
// ============================================================================

pub struct MockWoltBackend {
    state: Mutex<MockState>,
    db: Option<Database>,
}

struct MockState {
    venues: Vec<MenuData>,
    baskets: Vec<Basket>,
    orders: Vec<OrderSummary>,
    simulated_price_bump_minor: i64,
}

impl MockWoltBackend {
    pub fn with_db(db: Database) -> Self {
        let mut backend = Self::new();
        let cache = ResponseCache::new(db.clone());
        {
            let mut st = backend.state.lock().unwrap();
            if let Ok(Some(saved_baskets)) = cache.get::<Vec<Basket>>("mock_state:baskets:v1") {
                st.baskets = saved_baskets;
            }
            if let Ok(Some(saved_orders)) = cache.get::<Vec<OrderSummary>>("mock_state:orders:v1") {
                st.orders = saved_orders;
            }
        }
        backend.db = Some(db);
        backend
    }

    fn persist(&self, st: &MockState) {
        if let Some(ref db) = self.db {
            let cache = ResponseCache::new(db.clone());
            let _ = cache.set("mock_state:baskets:v1", &st.baskets, 30 * 86_400);
            let _ = cache.set("mock_state:orders:v1", &st.orders, 30 * 86_400);
        }
    }

    pub fn new() -> Self {
        let burger_venue = VenueDetails {
            summary: VenueSummary {
                id: "65bb6a3ef294e66bff749a0b".into(),
                slug: "mock-smash-burgers".into(),
                name: "Mock Smash Burgers".into(),
                short_description: Some("Craft smashburgers & fries".into()),
                address: Some("10 Market Square".into()),
                city: Some("Helsinki".into()),
                country: Some("FIN".into()),
                currency: Some("EUR".into()),
                product_line: Some("restaurant".into()),
                tags: vec!["burger".into(), "american".into(), "fries".into()],
                rating_score: Some(9.2),
                rating_volume: Some(640),
                delivery_fee_minor: Some(249),
                delivery_fee_display: Some("€2.49".into()),
                min_order_minor: Some(1000),
                estimate_minutes: Some(30),
                estimate_range: Some("25-35 min".into()),
                price_range: Some(2),
                is_open: Some(true),
                delivers: true,
                supports_pickup: true,
                wolt_plus: true,
                promotions: vec![PromotionBadge {
                    title: "20% off Smash Combos".into(),
                    kind: "auto-applied".into(),
                    promo_id: Some("promo-smash-20".into()),
                    description: Some("Automatically applied at checkout".into()),
                }],
            },
            description: Some("Dry-aged beef smashburgers".into()),
            open_status_text: Some("Open until 23:00".into()),
            opening_times: vec![OpeningHoursDay {
                day: "Monday".into(),
                times: "10:00–23:00".into(),
            }],
            delivery_methods: vec!["homedelivery".into(), "takeaway".into()],
            share_url: Some(
                "https://wolt.com/en/fin/helsinki/restaurant/mock-smash-burgers".into(),
            ),
            phone: None,
            website: None,
            timezone: Some("Europe/Helsinki".into()),
        };

        let burger_menu = MenuData {
            venue: burger_venue,
            loading_strategy: "full".into(),
            primary_language: Some("en".into()),
            categories: vec![
                MenuCategory {
                    id: "cat-burgers".into(),
                    slug: "burgers".into(),
                    name: "Burgers".into(),
                    depth: 0,
                    parent_slug: None,
                    subcategories: vec![],
                    item_ids: vec!["item-double-smash".into()],
                },
                MenuCategory {
                    id: "cat-sides".into(),
                    slug: "sides".into(),
                    name: "Sides".into(),
                    depth: 0,
                    parent_slug: None,
                    subcategories: vec![],
                    item_ids: vec!["item-fries".into()],
                },
            ],
            items: vec![
                MenuItem {
                    id: "item-double-smash".into(),
                    name: "Double Smash Burger".into(),
                    description: "Two seared beef patties, cheddar, house sauce".into(),
                    price_minor: 1250,
                    currency: "EUR".into(),
                    category_id: Some("cat-burgers".into()),
                    available: true,
                    image_url: Some("https://imageproxy.wolt.com/mock-burger.jpg".into()),
                    is_weighted: false,
                    grams_per_step: None,
                    max_quantity: Some(10),
                    option_groups: vec![
                        MenuOptionGroup {
                            group_id: "grp-doneness".into(),
                            name: "Patty Style".into(),
                            option_type: Some("single-choice".into()),
                            required: true,
                            conditional: false,
                            prerequisites: vec![],
                            min: 1,
                            max: Some(1),
                            max_single_selections: Some(1),
                            values: vec![
                                MenuOptionValue {
                                    id: "val-crispy".into(),
                                    name: "Crispy Lace Edge".into(),
                                    price_minor: 0,
                                },
                                MenuOptionValue {
                                    id: "val-classic".into(),
                                    name: "Classic Juicy".into(),
                                    price_minor: 100,
                                },
                            ],
                        },
                        MenuOptionGroup {
                            group_id: "grp-extras".into(),
                            name: "Extras".into(),
                            option_type: Some("multi-choice".into()),
                            required: false,
                            conditional: false,
                            prerequisites: vec![],
                            min: 0,
                            max: Some(2),
                            max_single_selections: Some(1),
                            values: vec![MenuOptionValue {
                                id: "val-bacon".into(),
                                name: "Smoked Bacon".into(),
                                price_minor: 200,
                            }],
                        },
                    ],
                },
                MenuItem {
                    id: "item-fries".into(),
                    name: "Crispy Fries".into(),
                    description: "Salted shoestring fries".into(),
                    price_minor: 400,
                    currency: "EUR".into(),
                    category_id: Some("cat-sides".into()),
                    available: true,
                    image_url: None,
                    is_weighted: false,
                    grams_per_step: None,
                    max_quantity: Some(10),
                    option_groups: vec![],
                },
            ],
        };

        let pizza_venue = VenueDetails {
            summary: VenueSummary {
                id: "65bb6a3ef294e66bff749a0c".into(),
                slug: "mock-napoli-pizza".into(),
                name: "Mock Napoli Pizza".into(),
                short_description: Some("Wood-fired Neapolitan pizza".into()),
                address: Some("22 Harbor Rd".into()),
                city: Some("Helsinki".into()),
                country: Some("FIN".into()),
                currency: Some("EUR".into()),
                product_line: Some("restaurant".into()),
                tags: vec!["pizza".into(), "italian".into()],
                rating_score: Some(8.9),
                rating_volume: Some(410),
                delivery_fee_minor: Some(199),
                delivery_fee_display: Some("€1.99".into()),
                min_order_minor: Some(1200),
                estimate_minutes: Some(35),
                estimate_range: Some("30-40 min".into()),
                price_range: Some(2),
                is_open: Some(true),
                delivers: true,
                supports_pickup: false,
                wolt_plus: false,
                promotions: vec![],
            },
            description: Some("Authentic sourdough pizzas".into()),
            open_status_text: Some("Open until 22:30".into()),
            opening_times: vec![],
            delivery_methods: vec!["homedelivery".into()],
            share_url: None,
            phone: None,
            website: None,
            timezone: Some("Europe/Helsinki".into()),
        };

        let pizza_menu = MenuData {
            venue: pizza_venue,
            loading_strategy: "full".into(),
            primary_language: Some("en".into()),
            categories: vec![MenuCategory {
                id: "cat-pizza".into(),
                slug: "pizzas".into(),
                name: "Pizzas".into(),
                depth: 0,
                parent_slug: None,
                subcategories: vec![],
                item_ids: vec!["item-margherita".into()],
            }],
            items: vec![MenuItem {
                id: "item-margherita".into(),
                name: "Pizza Margherita".into(),
                description: "San Marzano tomato, fior di latte, basil".into(),
                price_minor: 1450,
                currency: "EUR".into(),
                category_id: Some("cat-pizza".into()),
                available: true,
                image_url: None,
                is_weighted: false,
                grams_per_step: None,
                max_quantity: Some(10),
                option_groups: vec![],
            }],
        };

        let past_order = OrderSummary {
            purchase_id: "mock-purchase-001".into(),
            venue_id: Some("65bb6a3ef294e66bff749a0b".into()),
            venue_slug: Some("mock-smash-burgers".into()),
            venue_name: "Mock Smash Burgers".into(),
            status: "delivered".into(),
            is_active: false,
            total_minor: 1899,
            total_display: "€18.99".into(),
            currency: "EUR".into(),
            received_at: "2026-11-28T19:15:00Z".into(),
            items: vec![
                OrderLineSummary {
                    item_id: Some("item-double-smash".into()),
                    name: "Double Smash Burger".into(),
                    count: 1,
                    price_minor: Some(1250),
                    options: vec![SelectedOptionGroup {
                        group_id: "grp-doneness".into(),
                        values: vec![SelectedOptionValue {
                            id: "val-crispy".into(),
                            name: "Crispy Lace Edge".into(),
                            count: 1,
                            price_minor: 0,
                        }],
                    }],
                },
                OrderLineSummary {
                    item_id: Some("item-fries".into()),
                    name: "Crispy Fries".into(),
                    count: 1,
                    price_minor: Some(400),
                    options: vec![],
                },
            ],
        };

        Self {
            state: Mutex::new(MockState {
                venues: vec![burger_menu, pizza_menu],
                baskets: vec![],
                orders: vec![past_order],
                simulated_price_bump_minor: 0,
            }),
            db: None,
        }
    }

    pub fn set_simulated_price_bump(&self, delta_minor: i64) {
        self.state.lock().unwrap().simulated_price_bump_minor = delta_minor;
    }
}

impl Default for MockWoltBackend {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl WoltBackend for MockWoltBackend {
    fn mode(&self) -> TransportMode {
        TransportMode::Mock
    }

    async fn fetch_wolt_saved_addresses(&self) -> Result<Vec<SavedLocation>> {
        Ok(vec![SavedLocation {
            id: "mock-addr-home".into(),
            label: "Home (Mock)".into(),
            city: "Helsinki".into(),
            street: "Aleksanterinkatu".into(),
            building: "1".into(),
            apartment: "4B".into(),
            postal_code: "00100".into(),
            lat: 60.1699,
            lon: 24.9384,
            source: "wolt-account".into(),
            is_selected: true,
        }])
    }

    async fn geocode_address(&self, query: &str) -> Result<Vec<GeocodedCandidate>> {
        Ok(vec![GeocodedCandidate {
            label: format!("{query}, Helsinki, Finland"),
            lat: 60.1699,
            lon: 24.9384,
            city: "Helsinki".into(),
            street: query.to_string(),
            house_number: "1".into(),
            postal_code: "00100".into(),
        }])
    }

    async fn discover_restaurants(&self, _lat: f64, _lon: f64) -> Result<Vec<VenueSummary>> {
        Ok(self
            .state
            .lock()
            .unwrap()
            .venues
            .iter()
            .map(|m| m.venue.summary.clone())
            .collect())
    }

    async fn search(&self, query: &str, _lat: f64, _lon: f64) -> Result<SearchResults> {
        let q = query.trim().to_ascii_lowercase();
        let st = self.state.lock().unwrap();
        let mut venues = Vec::new();
        let mut items = Vec::new();
        for m in &st.venues {
            let v_match = q.is_empty()
                || m.venue.summary.name.to_ascii_lowercase().contains(&q)
                || m.venue
                    .summary
                    .tags
                    .iter()
                    .any(|t| t.to_ascii_lowercase().contains(&q));
            if v_match {
                venues.push(m.venue.summary.clone());
            }
            for it in &m.items {
                if q.is_empty() || it.name.to_ascii_lowercase().contains(&q) {
                    items.push(ItemSearchHit {
                        item_id: it.id.clone(),
                        name: it.name.clone(),
                        price_minor: it.price_minor,
                        currency: it.currency.clone(),
                        venue_id: m.venue.summary.id.clone(),
                        venue_slug: Some(m.venue.summary.slug.clone()),
                        venue_name: m.venue.summary.name.clone(),
                        product_line: m.venue.summary.product_line.clone(),
                        is_weighted: it.is_weighted,
                        unit_size: None,
                        image_url: it.image_url.clone(),
                    });
                }
            }
        }
        Ok(SearchResults {
            query: query.to_string(),
            venues,
            items,
        })
    }

    async fn get_venue_details(&self, slug_or_id: &str) -> Result<VenueDetails> {
        self.state
            .lock()
            .unwrap()
            .venues
            .iter()
            .find(|m| m.venue.summary.slug == slug_or_id || m.venue.summary.id == slug_or_id)
            .map(|m| m.venue.clone())
            .ok_or_else(|| WoltError::VenueUnavailable {
                venue: slug_or_id.into(),
                reason: " (unknown venue)".into(),
            })
    }

    async fn get_menu(&self, slug: &str) -> Result<MenuData> {
        self.state
            .lock()
            .unwrap()
            .venues
            .iter()
            .find(|m| m.venue.summary.slug == slug || m.venue.summary.id == slug)
            .cloned()
            .ok_or_else(|| WoltError::VenueUnavailable {
                venue: slug.into(),
                reason: " (unknown venue)".into(),
            })
    }

    async fn get_category_items(&self, slug: &str, category_slug: &str) -> Result<Vec<MenuItem>> {
        let menu = self.get_menu(slug).await?;
        let cat = menu
            .categories
            .iter()
            .find(|c| c.slug == category_slug || c.id == category_slug);
        let Some(c) = cat else {
            return Ok(vec![]);
        };
        Ok(menu
            .items
            .into_iter()
            .filter(|it| c.item_ids.contains(&it.id))
            .collect())
    }

    async fn search_venue_items(&self, slug: &str, query: &str) -> Result<Vec<MenuItem>> {
        let q = query.trim().to_ascii_lowercase();
        let menu = self.get_menu(slug).await?;
        Ok(menu
            .items
            .into_iter()
            .filter(|it| it.name.to_ascii_lowercase().contains(&q))
            .collect())
    }

    async fn list_baskets(&self, _lat: f64, _lon: f64) -> Result<Vec<Basket>> {
        Ok(self.state.lock().unwrap().baskets.clone())
    }

    async fn write_basket(
        &self,
        venue_id: &str,
        currency: &str,
        items: &[BasketItem],
    ) -> Result<()> {
        if !is_venue_object_id(venue_id) {
            return Err(WoltError::Validation("Invalid venue ObjectID".into()));
        }
        let mut st = self.state.lock().unwrap();
        let venue = st
            .venues
            .iter()
            .find(|v| v.venue.summary.id == venue_id)
            .map(|v| v.venue.summary.clone())
            .ok_or_else(|| WoltError::VenueUnavailable {
                venue: venue_id.into(),
                reason: "".into(),
            })?;
        let subtotal: i64 = items.iter().map(|i| i.total_price_minor).sum();
        if let Some(existing) = st.baskets.iter_mut().find(|b| b.venue_id == venue_id) {
            existing.items = items.to_vec();
            existing.subtotal_minor = subtotal;
        } else {
            st.baskets.push(Basket {
                id: format!("mock-basket-{}", &Uuid::new_v4().simple().to_string()[..8]),
                venue_id: venue_id.to_string(),
                venue_slug: Some(venue.slug),
                venue_name: venue.name,
                currency: currency.to_string(),
                country: venue.country,
                subtotal_minor: subtotal,
                items: items.to_vec(),
            });
        }
        self.persist(&st);
        Ok(())
    }

    async fn delete_basket(&self, basket_id: &str) -> Result<()> {
        let mut st = self.state.lock().unwrap();
        st.baskets.retain(|b| b.id != basket_id);
        self.persist(&st);
        Ok(())
    }

    async fn list_payment_methods(&self) -> Result<Vec<PaymentMethod>> {
        Ok(vec![PaymentMethod {
            id: "mock-pm-visa".into(),
            label: "Visa •••• 4242 (Mock)".into(),
            method_type: "card".into(),
            is_default: true,
        }])
    }

    async fn preview_checkout(
        &self,
        basket: &Basket,
        _lat: f64,
        _lon: f64,
        delivery_address_label: &str,
        tip_minor: i64,
        promo_code: Option<&str>,
    ) -> Result<CheckoutPreview> {
        let st = self.state.lock().unwrap();
        let venue = st
            .venues
            .iter()
            .find(|v| v.venue.summary.id == basket.venue_id)
            .map(|v| &v.venue.summary);
        let delivery_fee_minor = venue.and_then(|v| v.delivery_fee_minor).unwrap_or(249);
        let service_fee_minor = ((basket.subtotal_minor as f64) * 0.06).round() as i64;
        let tax_minor = ((basket.subtotal_minor as f64) * 0.14).round() as i64;
        let discount_minor = if promo_code.is_some() { 200 } else { 0 };
        let bump = st.simulated_price_bump_minor;
        let payable = (basket.subtotal_minor + delivery_fee_minor + service_fee_minor + tax_minor
            - discount_minor
            + tip_minor
            + bump)
            .max(0);

        Ok(CheckoutPreview {
            checkout_id: Some("mock-checkout-001".into()),
            basket_id: basket.id.clone(),
            venue_id: basket.venue_id.clone(),
            venue_slug: basket.venue_slug.clone(),
            venue_name: basket.venue_name.clone(),
            delivery_address: delivery_address_label.to_string(),
            items: basket.items.clone(),
            subtotal_minor: basket.subtotal_minor,
            delivery_fee_minor,
            service_fee_minor,
            tax_minor,
            discount_minor,
            credits_minor: 0,
            tip_minor,
            payable_amount_minor: payable,
            currency: basket.currency.clone(),
            eta_display: "30-45 min".into(),
            payment_summary: "Visa •••• 4242 (Mock)".into(),
            available_offers: venue.map(|v| v.promotions.clone()).unwrap_or_default(),
            extra_rows: vec![],
            web_checkout_url:
                "https://wolt.com/en/fin/helsinki/restaurant/mock-smash-burgers/checkout".into(),
        })
    }

    async fn submit_order(
        &self,
        preview: &CheckoutPreview,
        _idempotency_key: &str,
    ) -> Result<OrderSubmissionResult> {
        let mut st = self.state.lock().unwrap();
        st.baskets.retain(|b| b.id != preview.basket_id);
        let purchase_id = format!(
            "mock-purchase-{}",
            &Uuid::new_v4().simple().to_string()[..6]
        );
        let ord = OrderSummary {
            purchase_id: purchase_id.clone(),
            venue_id: Some(preview.venue_id.clone()),
            venue_slug: preview.venue_slug.clone(),
            venue_name: preview.venue_name.clone(),
            status: "preparing".into(),
            is_active: true,
            total_minor: preview.payable_amount_minor,
            total_display: format_money(preview.payable_amount_minor, &preview.currency),
            currency: preview.currency.clone(),
            received_at: Utc::now().to_rfc3339(),
            items: preview
                .items
                .iter()
                .map(|i| OrderLineSummary {
                    item_id: Some(i.item_id.clone()),
                    name: i.name.clone(),
                    count: i.count,
                    price_minor: Some(i.unit_price_minor),
                    options: i.options.clone(),
                })
                .collect(),
        };
        st.orders.insert(0, ord);
        self.persist(&st);
        Ok(OrderSubmissionResult {
            submitted_via_api: true,
            order_id: Some(purchase_id.clone()),
            status: "preparing".into(),
            payable_amount_minor: preview.payable_amount_minor,
            currency: preview.currency.clone(),
            tracking_url: format!("https://wolt.com/en/me/orders/{purchase_id}"),
            note: "Mock order placed (explicit --mock mode).".into(),
        })
    }

    async fn list_active_orders(&self, limit: usize) -> Result<Vec<OrderSummary>> {
        Ok(self
            .state
            .lock()
            .unwrap()
            .orders
            .iter()
            .filter(|o| o.is_active)
            .take(limit)
            .cloned()
            .collect())
    }

    async fn list_order_history(&self, limit: usize, skip: usize) -> Result<Vec<OrderSummary>> {
        Ok(self
            .state
            .lock()
            .unwrap()
            .orders
            .iter()
            .skip(skip)
            .take(limit)
            .cloned()
            .collect())
    }

    async fn get_order_details(&self, purchase_id: &str) -> Result<OrderSummary> {
        self.state
            .lock()
            .unwrap()
            .orders
            .iter()
            .find(|o| o.purchase_id == purchase_id)
            .cloned()
            .ok_or_else(|| WoltError::Api {
                status: 404,
                message: format!("Order `{purchase_id}` not found"),
            })
    }

    async fn get_order_tracking(&self, purchase_id: &str) -> Result<OrderTracking> {
        let ord = self.get_order_details(purchase_id).await?;
        Ok(OrderTracking {
            purchase_id: ord.purchase_id.clone(),
            venue_name: ord.venue_name,
            status: ord.status.clone(),
            preparation_stage: if ord.is_active {
                "Kitchen preparing your order".into()
            } else {
                ord.status
            },
            eta_display: if ord.is_active {
                Some("25-35 min".into())
            } else {
                None
            },
            delivery_eta_iso: None,
            courier_delivering: Some(ord.is_active),
            courier_lat: if ord.is_active { Some(60.171) } else { None },
            courier_lon: if ord.is_active { Some(24.940) } else { None },
            tracking_url: format!("https://wolt.com/en/me/orders/{purchase_id}"),
            cancellation_info: "Mock orders can be cancelled while active.".into(),
            cancellable_via_api: ord.is_active,
        })
    }

    async fn cancel_order(&self, purchase_id: &str) -> Result<String> {
        let mut st = self.state.lock().unwrap();
        let ord = st
            .orders
            .iter_mut()
            .find(|o| o.purchase_id == purchase_id)
            .ok_or_else(|| WoltError::Api {
                status: 404,
                message: format!("Order `{purchase_id}` not found"),
            })?;
        if !ord.is_active {
            return Err(WoltError::Validation(
                "Order is already completed or cancelled".into(),
            ));
        }
        ord.is_active = false;
        ord.status = "cancelled".into();
        self.persist(&st);
        Ok("Mock order cancelled.".into())
    }

    async fn list_promotions(&self, lat: f64, lon: f64) -> Result<Vec<PromotionBadge>> {
        let venues = self.discover_restaurants(lat, lon).await?;
        let mut out = Vec::new();
        for v in venues {
            for p in v.promotions {
                out.push(p);
            }
        }
        Ok(out)
    }
}

// ============================================================================
// JSON Parsing Helpers for Live Wolt Responses
// ============================================================================

fn parse_json_response(endpoint: &str, status: u16, body: &str) -> Result<Value> {
    if status == 401 || status == 403 {
        return Err(WoltError::SessionExpired);
    }
    if status >= 400 {
        return Err(WoltError::Api {
            status,
            message: body.chars().take(250).collect(),
        });
    }
    serde_json::from_str::<Value>(body).map_err(|e| WoltError::SchemaMismatch {
        endpoint: endpoint.into(),
        detail: e.to_string(),
    })
}

fn val_str(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn parse_rating_score(rating: Option<&Value>) -> Option<f64> {
    let r = rating?;
    if let Some(raw) = r.get("score_raw").and_then(|v| v.as_f64()) {
        return Some(raw);
    }
    if let Some(s) = r.get("score") {
        if let Some(f) = s.as_f64() {
            return Some(f);
        }
        if let Some(str_val) = s.as_str() {
            if let Ok(f) = str_val.parse::<f64>() {
                return Some(f);
            }
        }
    }
    r.get("rating").and_then(|v| v.as_f64())
}

fn parse_promotions_array(arr: &[Value]) -> Vec<PromotionBadge> {
    arr.iter()
        .filter_map(|p| {
            let title = p
                .get("title")
                .or_else(|| p.get("text"))
                .or_else(|| p.get("name"))
                .and_then(|v| v.as_str())?
                .to_string();
            Some(PromotionBadge {
                title,
                kind: if p
                    .get("code_required")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                {
                    "promo-code".into()
                } else {
                    "available".into()
                },
                promo_id: p.get("id").and_then(|v| v.as_str()).map(String::from),
                description: p
                    .get("description")
                    .and_then(|v| v.as_str())
                    .map(String::from),
            })
        })
        .collect()
}

pub fn parse_venue_summary(v: &Value) -> VenueSummary {
    let delivery_methods: Vec<String> = v
        .get("delivery_methods")
        .and_then(|m| m.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let supports_pickup = delivery_methods
        .iter()
        .any(|m| m == "takeaway" || m == "pickup");
    let delivers = v
        .get("delivers")
        .and_then(|x| x.as_bool())
        .unwrap_or_else(|| {
            delivery_methods.is_empty() || delivery_methods.iter().any(|m| m == "homedelivery")
        });

    let delivery_fee_minor = v
        .get("delivery_price_int")
        .or_else(|| v.get("delivery_base_price"))
        .and_then(|x| x.as_i64());
    let delivery_fee_display = v
        .get("delivery_price")
        .and_then(|x| x.as_str().map(String::from))
        .or_else(|| {
            let cur = v.get("currency").and_then(|c| c.as_str())?;
            delivery_fee_minor.map(|m| format_money(m, cur))
        });

    let estimate_minutes = v
        .get("estimate")
        .and_then(|e| {
            e.as_u64()
                .or_else(|| e.get("mean").and_then(|m| m.as_u64()))
                .or_else(|| e.get("min").and_then(|m| m.as_u64()))
        })
        .map(|n| n as u32);

    VenueSummary {
        id: val_str(v.get("id")),
        slug: val_str(v.get("slug")),
        name: v
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or("Venue")
            .to_string(),
        short_description: v
            .get("short_description")
            .and_then(|x| x.as_str())
            .map(String::from),
        address: v.get("address").and_then(|x| x.as_str()).map(String::from),
        city: v.get("city").and_then(|x| x.as_str()).map(String::from),
        country: v.get("country").and_then(|x| x.as_str()).map(String::from),
        currency: v.get("currency").and_then(|x| x.as_str()).map(String::from),
        product_line: v
            .get("product_line")
            .and_then(|x| x.as_str())
            .map(String::from),
        tags: v
            .get("tags")
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|t| t.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default(),
        rating_score: parse_rating_score(v.get("rating")),
        rating_volume: v
            .pointer("/rating/volume")
            .and_then(|x| x.as_u64())
            .map(|n| n as u32),
        delivery_fee_minor,
        delivery_fee_display,
        min_order_minor: v.get("min_order_no_surcharge").and_then(|x| x.as_i64()),
        estimate_minutes,
        estimate_range: v
            .get("estimate_range")
            .and_then(|x| x.as_str())
            .map(String::from),
        price_range: v
            .get("price_range")
            .and_then(|x| x.as_u64())
            .map(|n| n as u32),
        is_open: v.get("online").and_then(|x| x.as_bool()),
        delivers,
        supports_pickup,
        wolt_plus: v
            .get("show_wolt_plus")
            .and_then(|x| x.as_bool())
            .unwrap_or(false),
        promotions: v
            .get("promotions")
            .and_then(|x| x.as_array())
            .map(|a| parse_promotions_array(a))
            .unwrap_or_default(),
    }
}

pub fn extract_venues_from_sections(root: &Value) -> Vec<VenueSummary> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    if let Some(secs) = root.get("sections").and_then(|x| x.as_array()) {
        for s in secs {
            if let Some(items) = s.get("items").and_then(|x| x.as_array()) {
                for it in items {
                    if let Some(v) = it.get("venue") {
                        let parsed = parse_venue_summary(v);
                        if !parsed.id.is_empty() && seen.insert(parsed.id.clone()) {
                            out.push(parsed);
                        }
                    }
                }
            }
        }
    }
    out
}

pub fn extract_item_search_hits(root: &Value) -> Vec<ItemSearchHit> {
    let mut out = Vec::new();
    if let Some(secs) = root.get("sections").and_then(|x| x.as_array()) {
        for s in secs {
            if let Some(items) = s.get("items").and_then(|x| x.as_array()) {
                for entry in items {
                    let Some(mi) = entry.get("menu_item") else {
                        continue;
                    };
                    if mi.get("is_available").and_then(|x| x.as_bool()) == Some(false) {
                        continue;
                    }
                    let details = entry
                        .pointer("/link/menu_item_details")
                        .unwrap_or(&Value::Null);
                    let country = mi
                        .get("country")
                        .or_else(|| details.get("country"))
                        .and_then(|v| v.as_str());
                    let currency = resolve_currency(
                        None,
                        mi.get("currency").and_then(|v| v.as_str()),
                        country,
                    )
                    .unwrap_or_else(|| "EUR".into());

                    out.push(ItemSearchHit {
                        item_id: val_str(mi.get("id")),
                        name: mi
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Item")
                            .to_string(),
                        price_minor: mi.get("price").and_then(|v| v.as_i64()).unwrap_or(0),
                        currency,
                        venue_id: val_str(mi.get("venue_id")),
                        venue_slug: details
                            .get("venue_slug")
                            .and_then(|v| v.as_str())
                            .map(String::from),
                        venue_name: mi
                            .get("venue_name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Venue")
                            .to_string(),
                        product_line: details
                            .get("product_line")
                            .and_then(|v| v.as_str())
                            .map(String::from),
                        is_weighted: details
                            .get("is_sold_by_weight")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false),
                        unit_size: mi
                            .get("unit_size_v2")
                            .and_then(|v| v.as_str())
                            .map(String::from),
                        image_url: mi
                            .pointer("/image/url")
                            .and_then(|v| v.as_str())
                            .map(String::from),
                    });
                }
            }
        }
    }
    out
}

fn build_option_def_map(assortment: &Value) -> HashMap<String, Value> {
    let mut map = HashMap::new();
    if let Some(opts) = assortment.get("options").and_then(|x| x.as_array()) {
        for o in opts {
            let id = val_str(o.get("id"));
            if !id.is_empty() {
                map.insert(id, o.clone());
            }
        }
    }
    map
}

fn flatten_categories(
    cats: &[Value],
    depth: usize,
    parent: Option<&str>,
    out: &mut Vec<MenuCategory>,
    item_to_cat: &mut HashMap<String, String>,
) {
    for c in cats {
        let id = val_str(c.get("id"));
        let slug = val_str(c.get("slug"));
        let name = c
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(&slug)
            .to_string();
        let item_ids: Vec<String> = c
            .get("item_ids")
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        for iid in &item_ids {
            item_to_cat.entry(iid.clone()).or_insert_with(|| id.clone());
        }
        let subs = c.get("subcategories").and_then(|x| x.as_array());
        let sub_slugs: Vec<String> = subs
            .map(|a| {
                a.iter()
                    .filter_map(|s| {
                        s.as_str()
                            .map(String::from)
                            .or_else(|| s.get("slug").and_then(|x| x.as_str()).map(String::from))
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.push(MenuCategory {
            id,
            slug: slug.clone(),
            name,
            depth,
            parent_slug: parent.map(String::from),
            subcategories: sub_slugs,
            item_ids,
        });
        if let Some(sub_arr) = subs {
            let obj_subs: Vec<Value> = sub_arr.iter().filter(|s| s.is_object()).cloned().collect();
            if !obj_subs.is_empty() {
                flatten_categories(&obj_subs, depth + 1, Some(&slug), out, item_to_cat);
            }
        }
    }
}

fn parse_assortment_menu(venue: VenueDetails, a: &Value, currency: &str) -> MenuData {
    let mut categories = Vec::new();
    let mut item_to_cat = HashMap::new();
    if let Some(raw_cats) = a.get("categories").and_then(|x| x.as_array()) {
        flatten_categories(raw_cats, 0, None, &mut categories, &mut item_to_cat);
    }

    let defs = build_option_def_map(a);
    let items = a
        .get("items")
        .and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .map(|it| {
                    let id = val_str(it.get("id"));
                    let cat_hint = item_to_cat.get(&id).map(|s| s.as_str());
                    parse_assortment_item(it, &defs, currency, cat_hint)
                })
                .collect()
        })
        .unwrap_or_default();

    MenuData {
        venue,
        loading_strategy: a
            .get("loading_strategy")
            .and_then(|v| v.as_str())
            .unwrap_or("full")
            .to_string(),
        primary_language: a
            .get("primary_language")
            .and_then(|v| v.as_str())
            .map(String::from),
        categories,
        items,
    }
}

fn parse_assortment_item(
    it: &Value,
    defs: &HashMap<String, Value>,
    currency: &str,
    cat_hint: Option<&str>,
) -> MenuItem {
    let mut value_names: HashMap<String, String> = HashMap::new();
    for def in defs.values() {
        if let Some(vals) = def.get("values").and_then(|x| x.as_array()) {
            for val in vals {
                let vid = val_str(val.get("id"));
                let vname = val
                    .get("name")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                if !vid.is_empty() {
                    value_names.insert(vid, vname);
                }
            }
        }
    }

    let option_groups = it
        .get("options")
        .and_then(|x| x.as_array())
        .map(|bindings| {
            bindings
                .iter()
                .map(|b| {
                    let group_id = val_str(b.get("id"));
                    let option_id = val_str(b.get("option_id"));
                    let def = defs.get(&option_id);
                    let range = b.pointer("/multi_choice_config/total_range");
                    let min = range
                        .and_then(|r| r.get("min"))
                        .and_then(|x| x.as_u64())
                        .unwrap_or(0) as u32;
                    let max = range
                        .and_then(|r| r.get("max"))
                        .and_then(|x| x.as_u64())
                        .map(|n| n as u32);
                    let max_single = b
                        .pointer("/multi_choice_config/max_single_selections")
                        .and_then(|x| x.as_u64())
                        .map(|n| n as u32);

                    let prerequisites: Vec<OptionPrerequisite> = b
                        .get("prerequisite_values")
                        .and_then(|x| x.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|p| {
                                    let val_id = p.as_str().map(String::from).or_else(|| {
                                        p.get("value_id")
                                            .or_else(|| p.get("id"))
                                            .and_then(|x| x.as_str())
                                            .map(String::from)
                                    })?;
                                    let grp_id = p
                                        .get("option_id")
                                        .or_else(|| p.get("group_id"))
                                        .and_then(|x| x.as_str())
                                        .map(String::from);
                                    Some(OptionPrerequisite {
                                        group_id: grp_id,
                                        group_name: None,
                                        value_name: value_names.get(&val_id).cloned(),
                                        value_id: val_id,
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default();

                    let values = def
                        .and_then(|d| d.get("values"))
                        .and_then(|x| x.as_array())
                        .map(|arr| {
                            arr.iter()
                                .map(|v| MenuOptionValue {
                                    id: val_str(v.get("id")),
                                    name: v
                                        .get("name")
                                        .and_then(|x| x.as_str())
                                        .unwrap_or("Option")
                                        .to_string(),
                                    price_minor: v
                                        .get("price")
                                        .and_then(|x| x.as_i64())
                                        .unwrap_or(0),
                                })
                                .collect()
                        })
                        .unwrap_or_default();

                    MenuOptionGroup {
                        group_id,
                        name: b
                            .get("name")
                            .or_else(|| def.and_then(|d| d.get("name")))
                            .and_then(|x| x.as_str())
                            .unwrap_or("Options")
                            .to_string(),
                        option_type: def
                            .and_then(|d| d.get("type"))
                            .and_then(|x| x.as_str())
                            .map(String::from),
                        required: min > 0 && prerequisites.is_empty(),
                        conditional: !prerequisites.is_empty(),
                        prerequisites,
                        min,
                        max,
                        max_single_selections: max_single,
                        values,
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let weight_cfg = it.get("sell_by_weight_config");
    MenuItem {
        id: val_str(it.get("id")),
        name: it
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("Item")
            .to_string(),
        description: it
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        price_minor: it
            .get("price")
            .or_else(|| it.get("baseprice"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0),
        currency: currency.to_string(),
        category_id: it
            .get("category_id")
            .and_then(|v| v.as_str())
            .map(String::from)
            .or_else(|| cat_hint.map(String::from)),
        available: it.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true),
        image_url: it
            .pointer("/images/0/url")
            .or_else(|| it.get("image").and_then(|i| i.get("url").or(Some(i))))
            .and_then(|v| v.as_str())
            .map(String::from),
        is_weighted: weight_cfg.is_some(),
        grams_per_step: weight_cfg
            .and_then(|w| w.get("grams_per_step"))
            .and_then(|v| v.as_u64())
            .map(|n| n as u32),
        max_quantity: it
            .get("max_quantity_per_purchase")
            .and_then(|v| v.as_u64())
            .map(|n| n as u32),
        option_groups,
    }
}

fn parse_wolt_basket(b: Value) -> Basket {
    let venue = b.get("venue").unwrap_or(&Value::Null);
    let currency = resolve_currency(
        b.get("currency").and_then(|v| v.as_str()),
        venue.get("currency").and_then(|v| v.as_str()),
        venue.get("country").and_then(|v| v.as_str()),
    )
    .unwrap_or_else(|| "EUR".into());

    let items: Vec<BasketItem> = b
        .get("items")
        .and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .map(|line| {
                    let count = line.get("count").and_then(|v| v.as_u64()).unwrap_or(1) as u32;
                    let unit = line.get("price").and_then(|v| v.as_i64()).unwrap_or(0);
                    let options: Vec<SelectedOptionGroup> = line
                        .get("options")
                        .and_then(|x| x.as_array())
                        .map(|groups| {
                            groups
                                .iter()
                                .map(|g| SelectedOptionGroup {
                                    group_id: val_str(g.get("id")),
                                    values: g
                                        .get("values")
                                        .and_then(|x| x.as_array())
                                        .map(|vals| {
                                            vals.iter()
                                                .map(|v| SelectedOptionValue {
                                                    id: val_str(v.get("id")),
                                                    name: v
                                                        .get("name")
                                                        .and_then(|x| x.as_str())
                                                        .unwrap_or("")
                                                        .to_string(),
                                                    count: v
                                                        .get("count")
                                                        .and_then(|x| x.as_u64())
                                                        .unwrap_or(1)
                                                        as u32,
                                                    price_minor: v
                                                        .get("price")
                                                        .and_then(|x| x.as_i64())
                                                        .unwrap_or(0),
                                                })
                                                .collect()
                                        })
                                        .unwrap_or_default(),
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let opt_extra: i64 = options
                        .iter()
                        .flat_map(|g| g.values.iter())
                        .map(|v| v.price_minor * (v.count as i64))
                        .sum();
                    BasketItem {
                        item_id: val_str(line.get("id")),
                        name: line
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Item")
                            .to_string(),
                        count,
                        unit_price_minor: unit,
                        total_price_minor: (unit + opt_extra) * (count as i64),
                        category_id: line
                            .get("category_id")
                            .and_then(|v| v.as_str())
                            .map(String::from),
                        options,
                        special_instructions: None,
                        grams: line
                            .pointer("/weighted_item_info/purchased_weight_in_grams")
                            .and_then(|v| v.as_u64())
                            .map(|n| n as u32),
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let subtotal_minor = items.iter().map(|i| i.total_price_minor).sum();
    Basket {
        id: val_str(b.get("id")),
        venue_id: val_str(venue.get("id")),
        venue_slug: venue
            .get("slug")
            .or_else(|| venue.get("venue_slug"))
            .and_then(|v| v.as_str())
            .map(String::from),
        venue_name: venue
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("Venue")
            .to_string(),
        currency,
        country: venue
            .get("country")
            .and_then(|v| v.as_str())
            .map(String::from),
        subtotal_minor,
        items,
    }
}

pub fn parse_order_summary(o: &Value, active_hint: bool) -> OrderSummary {
    let status = o
        .get("status")
        .and_then(|s| {
            s.as_str()
                .map(String::from)
                .or_else(|| s.get("value").and_then(|v| v.as_str()).map(String::from))
        })
        .unwrap_or_else(|| "unknown".into());

    let is_active = if let Some(st) = o
        .pointer("/telemetry/order_status_type")
        .and_then(|v| v.as_str())
    {
        st.eq_ignore_ascii_case("IN_PROGRESS")
    } else if let Some(b) = o.get("is_active").and_then(|v| v.as_bool()) {
        b
    } else if active_hint {
        !matches!(
            status.to_ascii_lowercase().as_str(),
            "delivered" | "cancelled" | "canceled" | "failed" | "refunded" | "rejected"
        )
    } else {
        false
    };

    let currency = o
        .get("currency")
        .and_then(|v| v.as_str())
        .unwrap_or("EUR")
        .to_string();
    let total_minor = o
        .get("total_price")
        .or_else(|| o.get("total_amount"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let total_display = o
        .get("total_amount")
        .and_then(|v| v.as_str())
        .map(String::from)
        .unwrap_or_else(|| format_money(total_minor, &currency));

    let items = o
        .get("items")
        .and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .map(|it| OrderLineSummary {
                    item_id: it.get("id").and_then(|v| v.as_str()).map(String::from),
                    name: it
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Item")
                        .to_string(),
                    count: it
                        .get("count")
                        .or_else(|| it.get("quantity"))
                        .and_then(|v| v.as_u64())
                        .unwrap_or(1) as u32,
                    price_minor: it.get("price").and_then(|v| v.as_i64()),
                    options: vec![],
                })
                .collect()
        })
        .unwrap_or_default();

    OrderSummary {
        purchase_id: val_str(o.get("purchase_id").or_else(|| o.get("id"))),
        venue_id: o
            .get("venue_id")
            .or_else(|| o.pointer("/venue/id"))
            .and_then(|v| v.as_str())
            .map(String::from),
        venue_slug: o
            .get("venue_slug")
            .or_else(|| o.pointer("/venue/slug"))
            .and_then(|v| v.as_str())
            .map(String::from),
        venue_name: o
            .get("venue_name")
            .or_else(|| o.pointer("/venue/name"))
            .and_then(|v| v.as_str())
            .unwrap_or("Wolt Venue")
            .to_string(),
        status,
        is_active,
        total_minor,
        total_display,
        currency,
        received_at: o
            .get("received_at")
            .or_else(|| o.get("creation_time"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        items,
    }
}
