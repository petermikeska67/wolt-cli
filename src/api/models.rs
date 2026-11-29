use crate::config::TransportMode;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthStatus {
    pub authenticated: bool,
    pub mode: TransportMode,
    pub storage_kind: String,
    pub account_name: Option<String>,
    pub access_token_minutes_left: Option<i64>,
    pub has_refresh_token: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedLocation {
    pub id: String,
    pub label: String,
    pub city: String,
    pub street: String,
    pub building: String,
    pub apartment: String,
    pub postal_code: String,
    pub lat: f64,
    pub lon: f64,
    /// `"local"`, `"nominatim"`, or `"wolt-account"`
    pub source: String,
    pub is_selected: bool,
}

impl SavedLocation {
    pub fn display_address(&self) -> String {
        let mut parts = Vec::new();
        let street_line = format!("{} {}", self.street, self.building)
            .trim()
            .to_string();
        if !street_line.is_empty() {
            parts.push(street_line);
        }
        if !self.apartment.is_empty() {
            parts.push(format!("Apt {}", self.apartment));
        }
        let city_line = format!("{} {}", self.postal_code, self.city)
            .trim()
            .to_string();
        if !city_line.is_empty() {
            parts.push(city_line);
        }
        if parts.is_empty() {
            self.label.clone()
        } else {
            parts.join(", ")
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeocodedCandidate {
    pub label: String,
    pub lat: f64,
    pub lon: f64,
    pub city: String,
    pub street: String,
    pub house_number: String,
    pub postal_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromotionBadge {
    pub title: String,
    pub kind: String, // "auto-applied", "promo-code", "available", "wolt-plus"
    pub promo_id: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VenueSummary {
    pub id: String, // 24-hex ObjectID
    pub slug: String,
    pub name: String,
    pub short_description: Option<String>,
    pub address: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub currency: Option<String>,
    pub product_line: Option<String>,
    pub tags: Vec<String>,
    pub rating_score: Option<f64>,
    pub rating_volume: Option<u32>,
    pub delivery_fee_minor: Option<i64>,
    pub delivery_fee_display: Option<String>,
    pub min_order_minor: Option<i64>,
    pub estimate_minutes: Option<u32>,
    pub estimate_range: Option<String>,
    pub price_range: Option<u32>,
    pub is_open: Option<bool>,
    pub delivers: bool,
    pub supports_pickup: bool,
    pub wolt_plus: bool,
    pub promotions: Vec<PromotionBadge>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpeningHoursDay {
    pub day: String,
    pub times: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VenueDetails {
    pub summary: VenueSummary,
    pub description: Option<String>,
    pub open_status_text: Option<String>,
    pub opening_times: Vec<OpeningHoursDay>,
    pub delivery_methods: Vec<String>,
    pub share_url: Option<String>,
    pub phone: Option<String>,
    pub website: Option<String>,
    pub timezone: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResults {
    pub query: String,
    pub venues: Vec<VenueSummary>,
    pub items: Vec<ItemSearchHit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemSearchHit {
    pub item_id: String,
    pub name: String,
    pub price_minor: i64,
    pub currency: String,
    pub venue_id: String,
    pub venue_slug: Option<String>,
    pub venue_name: String,
    pub product_line: Option<String>,
    pub is_weighted: bool,
    pub unit_size: Option<String>,
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MenuCategory {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub depth: usize,
    pub parent_slug: Option<String>,
    pub subcategories: Vec<String>,
    pub item_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptionPrerequisite {
    pub group_id: Option<String>,
    pub group_name: Option<String>,
    pub value_id: String,
    pub value_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MenuOptionValue {
    pub id: String,
    pub name: String,
    pub price_minor: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MenuOptionGroup {
    pub group_id: String, // binding id required by Wolt POST /baskets
    pub name: String,
    pub option_type: Option<String>,
    pub required: bool,
    pub conditional: bool,
    pub prerequisites: Vec<OptionPrerequisite>,
    pub min: u32,
    pub max: Option<u32>,
    pub max_single_selections: Option<u32>,
    pub values: Vec<MenuOptionValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MenuItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub price_minor: i64,
    pub currency: String,
    pub category_id: Option<String>,
    pub available: bool,
    pub image_url: Option<String>,
    pub is_weighted: bool,
    pub grams_per_step: Option<u32>,
    pub max_quantity: Option<u32>,
    pub option_groups: Vec<MenuOptionGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MenuData {
    pub venue: VenueDetails,
    pub loading_strategy: String, // "full" or "partial"
    pub primary_language: Option<String>,
    pub categories: Vec<MenuCategory>,
    pub items: Vec<MenuItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SelectedOptionValue {
    pub id: String,
    pub name: String,
    pub count: u32,
    pub price_minor: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SelectedOptionGroup {
    pub group_id: String,
    pub values: Vec<SelectedOptionValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BasketItem {
    pub item_id: String,
    pub name: String,
    pub count: u32,
    pub unit_price_minor: i64,
    pub total_price_minor: i64,
    pub category_id: Option<String>,
    pub options: Vec<SelectedOptionGroup>,
    pub special_instructions: Option<String>,
    pub grams: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Basket {
    pub id: String,
    pub venue_id: String,
    pub venue_slug: Option<String>,
    pub venue_name: String,
    pub currency: String,
    pub country: Option<String>,
    pub subtotal_minor: i64,
    pub items: Vec<BasketItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentMethod {
    pub id: String,
    pub label: String,
    pub method_type: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckoutRow {
    pub label: String,
    pub amount_minor: i64,
    pub formatted: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckoutPreview {
    pub checkout_id: Option<String>,
    pub basket_id: String,
    pub venue_id: String,
    pub venue_slug: Option<String>,
    pub venue_name: String,
    pub delivery_address: String,
    pub items: Vec<BasketItem>,
    pub subtotal_minor: i64,
    pub delivery_fee_minor: i64,
    pub service_fee_minor: i64,
    pub tax_minor: i64,
    pub discount_minor: i64,
    pub credits_minor: i64,
    pub tip_minor: i64,
    pub payable_amount_minor: i64,
    pub currency: String,
    pub eta_display: String,
    pub payment_summary: String,
    pub available_offers: Vec<PromotionBadge>,
    pub extra_rows: Vec<CheckoutRow>,
    pub web_checkout_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderSubmissionResult {
    pub submitted_via_api: bool,
    pub order_id: Option<String>,
    pub status: String,
    pub payable_amount_minor: i64,
    pub currency: String,
    pub tracking_url: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderLineSummary {
    pub item_id: Option<String>,
    pub name: String,
    pub count: u32,
    pub price_minor: Option<i64>,
    pub options: Vec<SelectedOptionGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderSummary {
    pub purchase_id: String,
    pub venue_id: Option<String>,
    pub venue_slug: Option<String>,
    pub venue_name: String,
    pub status: String,
    pub is_active: bool,
    pub total_minor: i64,
    pub total_display: String,
    pub currency: String,
    pub received_at: String,
    pub items: Vec<OrderLineSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderTracking {
    pub purchase_id: String,
    pub venue_name: String,
    pub status: String,
    pub preparation_stage: String,
    pub eta_display: Option<String>,
    pub delivery_eta_iso: Option<String>,
    pub courier_delivering: Option<bool>,
    pub courier_lat: Option<f64>,
    pub courier_lon: Option<f64>,
    pub tracking_url: String,
    pub cancellation_info: String,
    pub cancellable_via_api: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReorderReport {
    pub source_purchase_id: String,
    pub venue_id: String,
    pub venue_name: String,
    pub added_items: Vec<String>,
    pub unavailable_items: Vec<String>,
    pub customization_warnings: Vec<String>,
    pub basket: Basket,
    pub preview: CheckoutPreview,
}
