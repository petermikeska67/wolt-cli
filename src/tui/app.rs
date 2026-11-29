use crate::api::cart::{
    add_item_validated, clear_all_baskets, list_baskets, remove_item, update_item_quantity,
};
use crate::api::checkout::{preview_checkout, submit_confirmed_order};
use crate::api::client::WoltApiClient;
use crate::api::discovery::{discover_venues, DiscoveryFilter};
use crate::api::location::{
    add_local_location, geocode_candidates, get_current_location, list_locations, select_location,
    sync_wolt_addresses,
};
use crate::api::menu::get_menu;
use crate::api::models::{
    Basket, CheckoutPreview, MenuData, MenuItem, OrderSubmissionResult, OrderSummary,
    OrderTracking, SavedLocation, SearchResults, SelectedOptionGroup, SelectedOptionValue,
    VenueDetails, VenueSummary,
};
use crate::api::orders::{list_active_orders, list_order_history, prepare_reorder};
use crate::api::restaurant::get_venue_info;
use crate::api::search::unified_search;
use crate::api::tracking::get_tracking;
use crate::errors::WoltError;
use crate::utils::formatting::format_money;
use crossterm::event::{KeyCode, KeyEvent};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Locations,
    Restaurants,
    Search,
    VenueDetails,
    Menu,
    Customize,
    Cart,
    Checkout,
    Orders,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputTarget {
    None,
    GeocodeQuery,
    SearchQuery,
    PromoCode,
}

#[derive(Debug, Clone)]
pub enum ModalState {
    None,
    ConfirmCheckout {
        yes_selected: bool,
        idempotency_key: String,
    },
    CartConflict {
        yes_selected: bool,
        existing_venue: String,
        requested_venue: String,
        venue_slug: String,
        item_id: String,
        count: u32,
        options: Vec<SelectedOptionGroup>,
    },
}

pub struct App {
    pub screen: Screen,
    pub status_line: String,
    pub error_line: Option<String>,
    pub mode_label: String,
    pub authenticated: bool,

    pub locations: Vec<SavedLocation>,
    pub location_idx: usize,
    pub active_location: Option<SavedLocation>,

    pub venues: Vec<VenueSummary>,
    pub venue_idx: usize,
    pub open_only: bool,

    pub search_query: String,
    pub search_results: Option<SearchResults>,
    pub search_idx: usize,

    pub current_venue: Option<VenueDetails>,
    pub current_menu: Option<MenuData>,
    pub category_idx: usize,
    pub menu_item_idx: usize,
    pub menu_focus_items: bool,

    pub customize_item: Option<MenuItem>,
    pub customize_count: u32,
    pub customize_cursor: usize,
    pub customize_selected: HashMap<(String, String), u32>,

    pub basket: Option<Basket>,
    pub cart_idx: usize,

    pub checkout_preview: Option<CheckoutPreview>,
    pub checkout_tip_minor: i64,
    pub checkout_promo: Option<String>,
    pub last_order_result: Option<OrderSubmissionResult>,

    pub active_orders: Vec<OrderSummary>,
    pub history_orders: Vec<OrderSummary>,
    pub order_idx: usize,
    pub tracking: Option<OrderTracking>,

    pub input_target: InputTarget,
    pub input_buffer: String,
    pub modal: ModalState,
}

impl App {
    pub fn new() -> Self {
        Self {
            screen: Screen::Restaurants,
            status_line: "Ready. Press 1-7 to switch tabs or ? for keys.".into(),
            error_line: None,
            mode_label: "live".into(),
            authenticated: false,
            locations: Vec::new(),
            location_idx: 0,
            active_location: None,
            venues: Vec::new(),
            venue_idx: 0,
            open_only: false,
            search_query: String::new(),
            search_results: None,
            search_idx: 0,
            current_venue: None,
            current_menu: None,
            category_idx: 0,
            menu_item_idx: 0,
            menu_focus_items: true,
            customize_item: None,
            customize_count: 1,
            customize_cursor: 0,
            customize_selected: HashMap::new(),
            basket: None,
            cart_idx: 0,
            checkout_preview: None,
            checkout_tip_minor: 0,
            checkout_promo: None,
            last_order_result: None,
            active_orders: Vec::new(),
            history_orders: Vec::new(),
            order_idx: 0,
            tracking: None,
            input_target: InputTarget::None,
            input_buffer: String::new(),
            modal: ModalState::None,
        }
    }

    pub async fn bootstrap(&mut self, client: &WoltApiClient) {
        self.mode_label = client.cfg.general.transport.to_string();
        if let Ok(auth) = client.auth().status() {
            self.authenticated = auth.authenticated;
        }
        self.refresh_locations(client);
        if self.active_location.is_some() {
            self.refresh_restaurants(client).await;
            self.refresh_cart(client).await;
        } else {
            self.screen = Screen::Locations;
            self.status_line =
                "No delivery location selected. Press `a` to geocode & add one.".into();
        }
    }

    pub fn refresh_locations(&mut self, client: &WoltApiClient) {
        self.error_line = None;
        match list_locations(client) {
            Ok(locs) => {
                self.locations = locs;
                self.active_location = get_current_location(client).ok();
                if self.location_idx >= self.locations.len() && !self.locations.is_empty() {
                    self.location_idx = self.locations.len() - 1;
                }
            }
            Err(e) => self.error_line = Some(e.to_string()),
        }
    }

    pub async fn refresh_restaurants(&mut self, client: &WoltApiClient) {
        self.error_line = None;
        let filter = DiscoveryFilter {
            open_only: self.open_only,
            limit: 50,
            ..Default::default()
        };
        match discover_venues(client, &filter).await {
            Ok(vs) => {
                self.status_line = format!("Loaded {} venue(s).", vs.len());
                self.venues = vs;
                self.venue_idx = 0;
            }
            Err(e) => self.error_line = Some(e.to_string()),
        }
    }

    pub async fn refresh_cart(&mut self, client: &WoltApiClient) {
        match list_baskets(client).await {
            Ok(mut baskets) => {
                self.basket = if baskets.is_empty() {
                    None
                } else {
                    Some(baskets.remove(0))
                };
                self.cart_idx = 0;
            }
            Err(WoltError::NotAuthenticated | WoltError::SessionExpired) => {
                self.basket = None;
            }
            Err(e) => self.error_line = Some(e.to_string()),
        }
    }

    pub async fn refresh_orders(&mut self, client: &WoltApiClient) {
        self.error_line = None;
        let active = list_active_orders(client, 15).await;
        let history = list_order_history(client, 15, 0).await;
        match (active, history) {
            (Ok(a), Ok(h)) => {
                self.active_orders = a;
                self.history_orders = h;
                self.order_idx = 0;
                if let Some(first) = self
                    .active_orders
                    .first()
                    .or_else(|| self.history_orders.first())
                {
                    let id = first.purchase_id.clone();
                    self.tracking = get_tracking(client, &id).await.ok();
                }
                self.status_line = format!(
                    "Loaded {} active, {} past order(s).",
                    self.active_orders.len(),
                    self.history_orders.len()
                );
            }
            (Err(e), _) | (_, Err(e)) => self.error_line = Some(e.to_string()),
        }
    }

    pub async fn open_venue_menu(&mut self, client: &WoltApiClient, slug: &str) {
        self.error_line = None;
        match get_menu(client, slug).await {
            Ok(menu) => {
                self.current_venue = Some(menu.venue.clone());
                self.current_menu = Some(menu);
                self.category_idx = 0;
                self.menu_item_idx = 0;
                self.screen = Screen::Menu;
                self.status_line = format!("Viewing menu for `{slug}`.");
            }
            Err(e) => self.error_line = Some(e.to_string()),
        }
    }

    pub async fn open_venue_details(&mut self, client: &WoltApiClient, slug_or_id: &str) {
        self.error_line = None;
        match get_venue_info(client, slug_or_id).await {
            Ok(details) => {
                self.current_venue = Some(details);
                self.screen = Screen::VenueDetails;
                self.status_line = "Viewing venue details. Press Enter for menu.".into();
            }
            Err(e) => self.error_line = Some(e.to_string()),
        }
    }

    pub fn filtered_menu_items(&self) -> Vec<&MenuItem> {
        let Some(ref menu) = self.current_menu else {
            return Vec::new();
        };
        if let Some(cat) = menu.categories.get(self.category_idx) {
            let scoped: Vec<&MenuItem> = menu
                .items
                .iter()
                .filter(|it| {
                    cat.item_ids.contains(&it.id)
                        || it.category_id.as_deref() == Some(cat.id.as_str())
                })
                .collect();
            if !scoped.is_empty() {
                return scoped;
            }
        }
        menu.items.iter().collect()
    }

    pub fn flattened_customize_rows(&self) -> Vec<(String, String, String, String, i64, bool)> {
        let mut rows = Vec::new();
        let Some(ref item) = self.customize_item else {
            return rows;
        };
        for g in &item.option_groups {
            for v in &g.values {
                let checked = self
                    .customize_selected
                    .get(&(g.group_id.clone(), v.id.clone()))
                    .copied()
                    .unwrap_or(0)
                    > 0;
                rows.push((
                    g.group_id.clone(),
                    g.name.clone(),
                    v.id.clone(),
                    v.name.clone(),
                    v.price_minor,
                    checked,
                ));
            }
        }
        rows
    }

    fn build_selected_options(&self) -> Vec<SelectedOptionGroup> {
        let Some(ref item) = self.customize_item else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for g in &item.option_groups {
            let mut vals = Vec::new();
            for v in &g.values {
                if let Some(&cnt) = self
                    .customize_selected
                    .get(&(g.group_id.clone(), v.id.clone()))
                {
                    if cnt > 0 {
                        vals.push(SelectedOptionValue {
                            id: v.id.clone(),
                            name: v.name.clone(),
                            count: cnt,
                            price_minor: v.price_minor,
                        });
                    }
                }
            }
            if !vals.is_empty() {
                out.push(SelectedOptionGroup {
                    group_id: g.group_id.clone(),
                    values: vals,
                });
            }
        }
        out
    }

    async fn try_add_customized_to_cart(&mut self, client: &WoltApiClient, replace_existing: bool) {
        let Some(ref menu) = self.current_menu else {
            return;
        };
        let Some(ref item) = self.customize_item else {
            return;
        };
        let venue_slug = menu.venue.summary.slug.clone();
        let item_id = item.id.clone();
        let count = self.customize_count;
        let options = self.build_selected_options();
        self.error_line = None;

        match add_item_validated(
            client,
            &venue_slug,
            &item_id,
            count,
            options.clone(),
            None,
            None,
            replace_existing,
        )
        .await
        {
            Ok(b) => {
                self.basket = Some(b);
                self.screen = Screen::Cart;
                self.status_line = "Item added to basket.".into();
            }
            Err(WoltError::CartConflict {
                existing_venue,
                requested_venue,
                ..
            }) => {
                self.modal = ModalState::CartConflict {
                    yes_selected: false, // Default No: never silently discard existing cart
                    existing_venue,
                    requested_venue,
                    venue_slug,
                    item_id,
                    count,
                    options,
                };
            }
            Err(e) => self.error_line = Some(e.to_string()),
        }
    }

    /// Returns true if the application should exit.
    pub async fn handle_key(&mut self, key: KeyEvent, client: &WoltApiClient) -> bool {
        if self.input_target != InputTarget::None {
            return self.handle_input_key(key, client).await;
        }
        if !matches!(self.modal, ModalState::None) {
            return self.handle_modal_key(key, client).await;
        }

        match key.code {
            KeyCode::Char('q') => return true,
            KeyCode::Char('1') => {
                self.screen = Screen::Locations;
                self.refresh_locations(client);
            }
            KeyCode::Char('2') => {
                self.screen = Screen::Restaurants;
                if self.venues.is_empty() {
                    self.refresh_restaurants(client).await;
                }
            }
            KeyCode::Char('3') => {
                self.screen = Screen::Search;
            }
            KeyCode::Char('4') => {
                if self.current_menu.is_some() {
                    self.screen = Screen::Menu;
                } else {
                    self.status_line = "Select a restaurant first to browse its menu.".into();
                }
            }
            KeyCode::Char('5') => {
                self.screen = Screen::Cart;
                self.refresh_cart(client).await;
            }
            KeyCode::Char('6') => {
                self.open_checkout_preview(client).await;
            }
            KeyCode::Char('7') => {
                self.screen = Screen::Orders;
                self.refresh_orders(client).await;
            }
            KeyCode::Esc | KeyCode::Backspace => match self.screen {
                Screen::Customize => self.screen = Screen::Menu,
                Screen::Menu | Screen::VenueDetails => self.screen = Screen::Restaurants,
                Screen::Checkout => self.screen = Screen::Cart,
                _ => {}
            },
            _ => self.handle_screen_key(key, client).await,
        }
        false
    }

    async fn open_checkout_preview(&mut self, client: &WoltApiClient) {
        self.error_line = None;
        match preview_checkout(
            client,
            self.checkout_tip_minor,
            self.checkout_promo.as_deref(),
        )
        .await
        {
            Ok(preview) => {
                self.checkout_preview = Some(preview);
                self.screen = Screen::Checkout;
                self.status_line =
                    "Review checkout totals carefully. Press Enter to confirm or Esc to go back."
                        .into();
            }
            Err(e) => {
                self.error_line = Some(e.to_string());
                if matches!(e, WoltError::CartNotFound(_)) {
                    self.screen = Screen::Cart;
                }
            }
        }
    }

    async fn handle_input_key(&mut self, key: KeyEvent, client: &WoltApiClient) -> bool {
        match key.code {
            KeyCode::Esc => {
                self.input_target = InputTarget::None;
                self.input_buffer.clear();
            }
            KeyCode::Backspace => {
                self.input_buffer.pop();
            }
            KeyCode::Enter => {
                let query = self.input_buffer.trim().to_string();
                let target = self.input_target.clone();
                self.input_target = InputTarget::None;
                self.input_buffer.clear();
                if query.is_empty() {
                    return false;
                }
                match target {
                    InputTarget::GeocodeQuery => match geocode_candidates(client, &query).await {
                        Ok(cands) if !cands.is_empty() => {
                            let c = &cands[0];
                            match add_local_location(
                                client,
                                None,
                                c.label.clone(),
                                c.city.clone(),
                                c.street.clone(),
                                c.house_number.clone(),
                                String::new(),
                                c.postal_code.clone(),
                                c.lat,
                                c.lon,
                                true,
                            ) {
                                Ok(saved) => {
                                    self.refresh_locations(client);
                                    self.status_line = format!(
                                        "Selected `{}` ({:.4}, {:.4}).",
                                        saved.display_address(),
                                        saved.lat,
                                        saved.lon
                                    );
                                    self.refresh_restaurants(client).await;
                                }
                                Err(e) => self.error_line = Some(e.to_string()),
                            }
                        }
                        Ok(_) => {
                            self.error_line =
                                Some(format!("No geocoding match found for `{query}`"))
                        }
                        Err(e) => self.error_line = Some(e.to_string()),
                    },
                    InputTarget::SearchQuery => {
                        self.search_query = query.clone();
                        match unified_search(client, &query).await {
                            Ok(res) => {
                                self.status_line = format!(
                                    "Found {} venue(s) and {} item(s).",
                                    res.venues.len(),
                                    res.items.len()
                                );
                                self.search_results = Some(res);
                                self.search_idx = 0;
                                self.screen = Screen::Search;
                            }
                            Err(e) => self.error_line = Some(e.to_string()),
                        }
                    }
                    InputTarget::PromoCode => {
                        self.checkout_promo = Some(query);
                        self.open_checkout_preview(client).await;
                    }
                    InputTarget::None => {}
                }
            }
            KeyCode::Char(c) => {
                self.input_buffer.push(c);
            }
            _ => {}
        }
        false
    }

    async fn handle_modal_key(&mut self, key: KeyEvent, client: &WoltApiClient) -> bool {
        match &mut self.modal {
            ModalState::ConfirmCheckout {
                yes_selected,
                idempotency_key,
            } => {
                let mut yes = *yes_selected;
                let key_str = idempotency_key.clone();
                match key.code {
                    KeyCode::Left | KeyCode::Right | KeyCode::Tab => {
                        yes = !yes;
                        if let ModalState::ConfirmCheckout { yes_selected, .. } = &mut self.modal {
                            *yes_selected = yes;
                        }
                    }
                    KeyCode::Char('y') | KeyCode::Char('Y') => {
                        if let ModalState::ConfirmCheckout { yes_selected, .. } = &mut self.modal {
                            *yes_selected = true;
                        }
                    }
                    KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                        self.modal = ModalState::None;
                        self.status_line = "Order placement cancelled (default No).".into();
                    }
                    KeyCode::Enter => {
                        self.modal = ModalState::None;
                        if !yes {
                            self.status_line = "Order placement cancelled.".into();
                            return false;
                        }
                        if let Some(ref preview) = self.checkout_preview {
                            match submit_confirmed_order(
                                client,
                                preview,
                                self.checkout_promo.as_deref(),
                                &key_str,
                            )
                            .await
                            {
                                Ok(res) => {
                                    self.last_order_result = Some(res.clone());
                                    self.status_line =
                                        format!("Order {}: {}", res.status, res.note);
                                    self.refresh_cart(client).await;
                                    self.refresh_orders(client).await;
                                    self.screen = Screen::Orders;
                                }
                                Err(e) => self.error_line = Some(e.to_string()),
                            }
                        }
                    }
                    _ => {}
                }
            }
            ModalState::CartConflict {
                yes_selected,
                venue_slug,
                item_id,
                count,
                options,
                ..
            } => {
                let mut yes = *yes_selected;
                let slug = venue_slug.clone();
                let iid = item_id.clone();
                let cnt = *count;
                let opts = options.clone();
                match key.code {
                    KeyCode::Left | KeyCode::Right | KeyCode::Tab => {
                        yes = !yes;
                        if let ModalState::CartConflict { yes_selected, .. } = &mut self.modal {
                            *yes_selected = yes;
                        }
                    }
                    KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                        self.modal = ModalState::None;
                        self.status_line = "Kept existing cart unchanged.".into();
                    }
                    KeyCode::Enter => {
                        self.modal = ModalState::None;
                        if yes {
                            match add_item_validated(
                                client, &slug, &iid, cnt, opts, None, None, true,
                            )
                            .await
                            {
                                Ok(b) => {
                                    self.basket = Some(b);
                                    self.screen = Screen::Cart;
                                    self.status_line = "Replaced basket and added item.".into();
                                }
                                Err(e) => self.error_line = Some(e.to_string()),
                            }
                        } else {
                            self.status_line = "Kept existing cart unchanged.".into();
                        }
                    }
                    _ => {}
                }
            }
            ModalState::None => {}
        }
        false
    }

    async fn handle_screen_key(&mut self, key: KeyEvent, client: &WoltApiClient) {
        match self.screen {
            Screen::Locations => match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    self.location_idx = self.location_idx.saturating_sub(1);
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if self.location_idx + 1 < self.locations.len() {
                        self.location_idx += 1;
                    }
                }
                KeyCode::Enter => {
                    if let Some(loc) = self.locations.get(self.location_idx).cloned() {
                        match select_location(client, &loc.id) {
                            Ok(sel) => {
                                self.refresh_locations(client);
                                self.status_line = format!("Active location: {}", sel.label);
                                self.refresh_restaurants(client).await;
                                self.screen = Screen::Restaurants;
                            }
                            Err(e) => self.error_line = Some(e.to_string()),
                        }
                    }
                }
                KeyCode::Char('a') => {
                    self.input_target = InputTarget::GeocodeQuery;
                    self.input_buffer.clear();
                }
                KeyCode::Char('s') => {
                    self.error_line = None;
                    match sync_wolt_addresses(client).await {
                        Ok(synced) => {
                            self.refresh_locations(client);
                            self.status_line =
                                format!("Synced {} Wolt saved address(es).", synced.len());
                        }
                        Err(e) => self.error_line = Some(e.to_string()),
                    }
                }
                _ => {}
            },
            Screen::Restaurants => match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    self.venue_idx = self.venue_idx.saturating_sub(1);
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if self.venue_idx + 1 < self.venues.len() {
                        self.venue_idx += 1;
                    }
                }
                KeyCode::Char('f') => {
                    self.open_only = !self.open_only;
                    self.refresh_restaurants(client).await;
                }
                KeyCode::Char('r') => {
                    self.refresh_restaurants(client).await;
                }
                KeyCode::Char('/') => {
                    self.input_target = InputTarget::SearchQuery;
                    self.input_buffer.clear();
                }
                KeyCode::Char('i') => {
                    if let Some(v) = self.venues.get(self.venue_idx).cloned() {
                        self.open_venue_details(client, &v.slug).await;
                    }
                }
                KeyCode::Enter => {
                    if let Some(v) = self.venues.get(self.venue_idx).cloned() {
                        self.open_venue_menu(client, &v.slug).await;
                    }
                }
                _ => {}
            },
            Screen::Search => match key.code {
                KeyCode::Char('/') => {
                    self.input_target = InputTarget::SearchQuery;
                    self.input_buffer.clear();
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    self.search_idx = self.search_idx.saturating_sub(1);
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if let Some(ref res) = self.search_results {
                        let total = res.venues.len() + res.items.len();
                        if self.search_idx + 1 < total {
                            self.search_idx += 1;
                        }
                    }
                }
                KeyCode::Enter => {
                    if let Some(ref res) = self.search_results {
                        if self.search_idx < res.venues.len() {
                            let slug = res.venues[self.search_idx].slug.clone();
                            self.open_venue_menu(client, &slug).await;
                        } else {
                            let idx = self.search_idx - res.venues.len();
                            if let Some(item) = res.items.get(idx) {
                                let slug = item
                                    .venue_slug
                                    .clone()
                                    .unwrap_or_else(|| item.venue_id.clone());
                                self.open_venue_menu(client, &slug).await;
                            }
                        }
                    }
                }
                _ => {}
            },
            Screen::VenueDetails => {
                if key.code == KeyCode::Enter {
                    if let Some(ref v) = self.current_venue {
                        let slug = v.summary.slug.clone();
                        self.open_venue_menu(client, &slug).await;
                    }
                }
            }
            Screen::Menu => {
                let cat_len = self
                    .current_menu
                    .as_ref()
                    .map(|m| m.categories.len())
                    .unwrap_or(0);
                let items_len = self.filtered_menu_items().len();
                match key.code {
                    KeyCode::Tab | KeyCode::Left | KeyCode::Right => {
                        self.menu_focus_items = !self.menu_focus_items;
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        if self.menu_focus_items {
                            self.menu_item_idx = self.menu_item_idx.saturating_sub(1);
                        } else {
                            self.category_idx = self.category_idx.saturating_sub(1);
                            self.menu_item_idx = 0;
                        }
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        if self.menu_focus_items {
                            if self.menu_item_idx + 1 < items_len {
                                self.menu_item_idx += 1;
                            }
                        } else if self.category_idx + 1 < cat_len {
                            self.category_idx += 1;
                            self.menu_item_idx = 0;
                        }
                    }
                    KeyCode::Char('i') => {
                        if let Some(ref menu) = self.current_menu {
                            let slug = menu.venue.summary.slug.clone();
                            self.open_venue_details(client, &slug).await;
                        }
                    }
                    KeyCode::Enter => {
                        let picked = self
                            .filtered_menu_items()
                            .get(self.menu_item_idx)
                            .map(|it| (*it).clone());
                        if let Some(item) = picked {
                            self.customize_item = Some(item);
                            self.customize_count = 1;
                            self.customize_cursor = 0;
                            self.customize_selected.clear();
                            self.screen = Screen::Customize;
                        }
                    }
                    _ => {}
                }
            }
            Screen::Customize => {
                let rows = self.flattened_customize_rows();
                match key.code {
                    KeyCode::Up | KeyCode::Char('k') => {
                        self.customize_cursor = self.customize_cursor.saturating_sub(1);
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        if self.customize_cursor + 1 < rows.len() {
                            self.customize_cursor += 1;
                        }
                    }
                    KeyCode::Char('+') | KeyCode::Char('=') => {
                        self.customize_count = self.customize_count.saturating_add(1).min(99);
                    }
                    KeyCode::Char('-') => {
                        if self.customize_count > 1 {
                            self.customize_count -= 1;
                        }
                    }
                    KeyCode::Char(' ') => {
                        if let Some((gid, _, vid, _, _, checked)) = rows.get(self.customize_cursor)
                        {
                            let key = (gid.clone(), vid.clone());
                            if *checked {
                                self.customize_selected.remove(&key);
                            } else {
                                self.customize_selected.insert(key, 1);
                            }
                        }
                    }
                    KeyCode::Enter | KeyCode::Char('c') => {
                        self.try_add_customized_to_cart(client, false).await;
                    }
                    _ => {}
                }
            }
            Screen::Cart => {
                let item_id = self
                    .basket
                    .as_ref()
                    .and_then(|b| b.items.get(self.cart_idx))
                    .map(|i| (i.item_id.clone(), i.count));
                match key.code {
                    KeyCode::Up | KeyCode::Char('k') => {
                        self.cart_idx = self.cart_idx.saturating_sub(1);
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        if let Some(ref b) = self.basket {
                            if self.cart_idx + 1 < b.items.len() {
                                self.cart_idx += 1;
                            }
                        }
                    }
                    KeyCode::Char('+') | KeyCode::Char('=') => {
                        if let Some((iid, cnt)) = item_id {
                            match update_item_quantity(client, &iid, cnt + 1).await {
                                Ok(b) => self.basket = Some(b),
                                Err(e) => self.error_line = Some(e.to_string()),
                            }
                        }
                    }
                    KeyCode::Char('-') => {
                        if let Some((iid, cnt)) = item_id {
                            if cnt <= 1 {
                                match remove_item(client, &iid).await {
                                    Ok(()) => self.refresh_cart(client).await,
                                    Err(e) => self.error_line = Some(e.to_string()),
                                }
                            } else {
                                match update_item_quantity(client, &iid, cnt - 1).await {
                                    Ok(b) => {
                                        self.basket =
                                            if b.items.is_empty() { None } else { Some(b) };
                                    }
                                    Err(e) => self.error_line = Some(e.to_string()),
                                }
                            }
                        }
                    }
                    KeyCode::Char('d') => {
                        if let Some((iid, _)) = item_id {
                            match remove_item(client, &iid).await {
                                Ok(()) => self.refresh_cart(client).await,
                                Err(e) => self.error_line = Some(e.to_string()),
                            }
                        }
                    }
                    KeyCode::Char('X') => match clear_all_baskets(client).await {
                        Ok(_) => {
                            self.basket = None;
                            self.status_line = "Cleared active basket.".into();
                        }
                        Err(e) => self.error_line = Some(e.to_string()),
                    },
                    KeyCode::Enter => {
                        self.open_checkout_preview(client).await;
                    }
                    _ => {}
                }
            }
            Screen::Checkout => match key.code {
                KeyCode::Char('+') | KeyCode::Char('=') => {
                    self.checkout_tip_minor = self.checkout_tip_minor.saturating_add(100);
                    self.open_checkout_preview(client).await;
                }
                KeyCode::Char('-') => {
                    self.checkout_tip_minor = self.checkout_tip_minor.saturating_sub(100);
                    self.open_checkout_preview(client).await;
                }
                KeyCode::Char('p') => {
                    self.input_target = InputTarget::PromoCode;
                    self.input_buffer.clear();
                }
                KeyCode::Enter if self.checkout_preview.is_some() => {
                    self.modal = ModalState::ConfirmCheckout {
                        yes_selected: false, // STRICTLY Default No
                        idempotency_key: format!("woltctl-tui-{}", Uuid::new_v4()),
                    };
                }
                _ => {}
            },
            Screen::Orders => {
                let mut combined: Vec<OrderSummary> = self.active_orders.clone();
                combined.extend(self.history_orders.clone());
                match key.code {
                    KeyCode::Up | KeyCode::Char('k') => {
                        self.order_idx = self.order_idx.saturating_sub(1);
                        if let Some(sel) = combined.get(self.order_idx) {
                            self.tracking = get_tracking(client, &sel.purchase_id).await.ok();
                        }
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        if self.order_idx + 1 < combined.len() {
                            self.order_idx += 1;
                            if let Some(sel) = combined.get(self.order_idx) {
                                self.tracking = get_tracking(client, &sel.purchase_id).await.ok();
                            }
                        }
                    }
                    KeyCode::Char('r') | KeyCode::Enter => {
                        if let Some(sel) = combined.get(self.order_idx) {
                            match get_tracking(client, &sel.purchase_id).await {
                                Ok(t) => {
                                    self.tracking = Some(t);
                                    self.status_line = "Refreshed live order tracking.".into();
                                }
                                Err(e) => self.error_line = Some(e.to_string()),
                            }
                        } else {
                            self.refresh_orders(client).await;
                        }
                    }
                    KeyCode::Char('o') => {
                        if let Some(sel) = combined.get(self.order_idx) {
                            match prepare_reorder(client, &sel.purchase_id, true).await {
                                Ok(rep) => {
                                    self.basket = Some(rep.basket);
                                    self.checkout_preview = Some(rep.preview);
                                    self.screen = Screen::Cart;
                                    self.status_line =
                                        "Rebuilt basket from past order (not submitted).".into();
                                }
                                Err(e) => self.error_line = Some(e.to_string()),
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    pub fn format_item_price(&self, minor: i64, currency: &str) -> String {
        format_money(minor, currency)
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}
