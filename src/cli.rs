use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "woltctl",
    version,
    about = "Unofficial Linux-native Wolt consumer CLI & TUI (not affiliated with Wolt)",
    long_about = "woltctl is an unofficial personal-use Linux CLI and terminal UI client for Wolt.\nIt is NOT affiliated with, endorsed by, or supported by Wolt Oy.\nAll real order placements require explicit interactive confirmation (default No)."
)]
pub struct Cli {
    /// Output machine-readable JSON instead of human-friendly tables
    #[arg(long, global = true)]
    pub json: bool,

    /// Enable verbose debug logging
    #[arg(short, long, global = true)]
    pub verbose: bool,

    /// Suppress non-essential diagnostic output
    #[arg(short, long, global = true)]
    pub quiet: bool,

    /// Override config file path (defaults to XDG config directory)
    #[arg(long, global = true, value_name = "PATH")]
    pub config: Option<PathBuf>,

    /// Explicit local mock mode for offline exploration and testing (never sends network requests)
    #[arg(long, global = true)]
    pub mock: bool,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Authenticate and manage Wolt consumer session tokens
    Auth {
        #[command(subcommand)]
        command: AuthCommand,
    },
    /// Manage delivery addresses and coordinates
    Location {
        #[command(subcommand)]
        command: LocationCommand,
    },
    /// Browse and inspect nearby Wolt restaurants
    Restaurants {
        #[command(subcommand)]
        command: RestaurantsCommand,
    },
    /// Search restaurants and menu items around the selected location
    Search(SearchArgs),
    /// Inspect restaurant menus, categories, and item options
    Menu(MenuArgs),
    /// Inspect and modify your active Wolt basket
    Cart {
        #[command(subcommand)]
        command: CartCommand,
    },
    /// Preview checkout totals and submit confirmed orders
    Checkout {
        #[command(subcommand)]
        command: CheckoutCommand,
    },
    /// View active orders, order history, live tracking, and cancellations
    Orders {
        #[command(subcommand)]
        command: OrdersCommand,
    },
    /// Rebuild a cart from a previous order without automatically submitting it
    Reorder(ReorderArgs),
    /// View currently visible Wolt promotions and offers
    Promotions,
    /// Launch the interactive ratatui terminal interface
    Ui,
    /// Inspect or modify non-secret configuration settings
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
}

#[derive(Debug, Subcommand)]
pub enum AuthCommand {
    /// Store/verify a Wolt browser session (`__wrtoken`, Cookie header, or JWT)
    Login {
        /// Pass `__wrtoken`, Cookie header, JSON payload, or JWT directly instead of prompting
        #[arg(long, value_name = "TOKEN_OR_COOKIE")]
        token: Option<String>,
        /// Print login instructions without launching the desktop browser
        #[arg(long)]
        no_browser: bool,
    },
    /// Remove locally stored Wolt session tokens
    Logout,
    /// Display current authentication status and token expiry
    Status,
    /// Refresh the access token using the stored `__wrtoken` / refresh token
    Refresh,
}

#[derive(Debug, Subcommand)]
pub enum LocationCommand {
    /// List locally saved delivery addresses
    List,
    /// Show the currently selected delivery address
    Current,
    /// Add a local delivery address (manually via lat/lon or via Nominatim geocoding)
    Add(LocationAddArgs),
    /// Select a saved delivery address by ID
    Select {
        /// Saved location ID
        id: String,
    },
    /// Sync saved delivery addresses from your authenticated Wolt account
    Sync,
}

#[derive(Debug, Args)]
pub struct LocationAddArgs {
    /// Human label such as Home or Office
    #[arg(long)]
    pub label: Option<String>,
    /// City name
    #[arg(long, default_value = "")]
    pub city: String,
    /// Street name
    #[arg(long, default_value = "")]
    pub street: String,
    /// Street/building number
    #[arg(long, default_value = "")]
    pub building: String,
    /// Apartment or suite number
    #[arg(long, default_value = "")]
    pub apartment: String,
    /// Postal code
    #[arg(long, default_value = "")]
    pub postal_code: String,
    /// Latitude (-90..90)
    #[arg(long)]
    pub lat: Option<f64>,
    /// Longitude (-180..180)
    #[arg(long)]
    pub lon: Option<f64>,
    /// Free-text address query to geocode via OpenStreetMap Nominatim
    #[arg(long, value_name = "QUERY")]
    pub geocode: Option<String>,
    /// Immediately set the newly added location as active
    #[arg(long)]
    pub select: bool,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliSortField {
    Rating,
    DeliveryTime,
    Price,
}

#[derive(Debug, Subcommand)]
pub enum RestaurantsCommand {
    /// List nearby venues for the currently selected delivery location
    List {
        /// Only show currently open venues
        #[arg(long)]
        open: bool,
        /// Only show venues supporting delivery
        #[arg(long)]
        delivery: bool,
        /// Only show venues supporting pickup
        #[arg(long)]
        pickup: bool,
        /// Sort restaurants by rating, delivery-time, or price
        #[arg(long, value_enum)]
        sort: Option<CliSortField>,
        /// Filter locally by venue name, description, or tag
        #[arg(long)]
        query: Option<String>,
        /// Maximum venues to display
        #[arg(long, default_value_t = 30)]
        limit: usize,
        /// Pagination offset
        #[arg(long, default_value_t = 0)]
        offset: usize,
    },
    /// Show detailed metadata, hours, delivery options, and promotions for a venue
    Show {
        /// Venue slug (e.g. `nupoo-pizza-burger-vrsovice`) or 24-hex ObjectID
        venue: String,
    },
}

#[derive(Debug, Args)]
pub struct SearchArgs {
    /// Food, cuisine, restaurant, or item query
    pub query: String,
    /// Only display matching restaurants
    #[arg(long)]
    pub restaurants_only: bool,
    /// Only display matching items
    #[arg(long)]
    pub items_only: bool,
    /// Maximum results per section
    #[arg(long, default_value_t = 25)]
    pub limit: usize,
}

#[derive(Debug, Args)]
pub struct MenuArgs {
    /// Venue slug (e.g. `nupoo-pizza-burger-vrsovice`)
    pub venue: String,
    /// Filter items by category name or slug
    #[arg(long)]
    pub category: Option<String>,
    /// Search items within this venue
    #[arg(long)]
    pub search: Option<String>,
    /// Inspect full option groups and prerequisite rules for a specific item ID
    #[arg(long)]
    pub item: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum CartCommand {
    /// Show active Wolt baskets and items
    Show,
    /// Add an item to the Wolt basket after validating customization rules
    Add(CartAddArgs),
    /// Update the quantity of an item already in the basket (0 removes it)
    Update {
        /// Item ID
        item_id: String,
        /// New quantity
        count: u32,
    },
    /// Remove an item from the active basket
    Remove {
        /// Item ID
        item_id: String,
    },
    /// Delete all active baskets for the selected delivery location
    Clear {
        /// Optional confirmation flag for scripts
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, Args)]
pub struct CartAddArgs {
    /// Venue slug or 24-hex ObjectID
    pub venue: String,
    /// Menu item ID
    pub item_id: String,
    /// Item quantity
    #[arg(long, default_value_t = 1)]
    pub count: u32,
    /// Option selection formatted as GROUP_ID:VALUE_ID[:COUNT] (repeatable)
    #[arg(long = "option", value_name = "GROUP_ID:VALUE_ID[:COUNT]")]
    pub options: Vec<String>,
    /// Kitchen note / special instructions
    #[arg(long)]
    pub instructions: Option<String>,
    /// Weight in grams for weighted items
    #[arg(long)]
    pub grams: Option<u32>,
    /// Replace an existing basket from a different restaurant instead of aborting
    #[arg(long)]
    pub replace: bool,
}

#[derive(Debug, Subcommand)]
pub enum CheckoutCommand {
    /// Compute authoritative Wolt checkout totals, delivery fee, discounts, and ETA
    Preview {
        /// Courier tip in major currency units (e.g. `2.50`)
        #[arg(long, default_value = "0")]
        tip: String,
        /// Optional promo code
        #[arg(long)]
        promo: Option<String>,
    },
    /// Review final checkout summary and place an order after explicit `[y/N]` confirmation
    Confirm {
        /// Courier tip in major currency units (e.g. `2.50`)
        #[arg(long, default_value = "0")]
        tip: String,
        /// Optional promo code
        #[arg(long)]
        promo: Option<String>,
        /// Client-supplied idempotency key (generated automatically if omitted)
        #[arg(long)]
        idempotency_key: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum OrdersCommand {
    /// List currently active/in-progress Wolt orders
    Active {
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// List past Wolt order history
    History {
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long, default_value_t = 0)]
        offset: usize,
    },
    /// Show detailed line items for an order
    Show {
        /// Purchase / order ID
        purchase_id: String,
    },
    /// Track live delivery state and courier position for an order
    Track {
        /// Purchase / order ID
        purchase_id: String,
        /// Continuously poll until interrupted (Ctrl+C) or terminal order state
        #[arg(long)]
        watch: bool,
        /// Override base poll interval in seconds
        #[arg(long)]
        interval: Option<u64>,
    },
    /// Attempt order cancellation (documents live API limitations honestly)
    Cancel {
        /// Purchase / order ID
        purchase_id: String,
    },
}

#[derive(Debug, Args)]
pub struct ReorderArgs {
    /// Purchase ID to reorder, or `last` for the most recent order
    #[arg(default_value = "last")]
    pub order: String,
    /// Replace an existing basket from another restaurant
    #[arg(long)]
    pub replace: bool,
}

#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Display current effective configuration
    Show,
    /// Print the active config and data directory paths
    Path,
    /// Set default output format (`table` or `json`)
    SetOutput {
        #[arg(value_enum)]
        format: CliOutputFormat,
    },
    /// Set `app-language` header / localization preference (e.g. `en`, `cs`, `de`, `fi`)
    SetLanguage { language: String },
    /// Set default transport mode (`live` or `mock`)
    SetTransport {
        #[arg(value_enum)]
        transport: CliTransportMode,
    },
    /// Set default order-tracking poll interval in seconds (>= 5)
    SetPollInterval { seconds: u64 },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliOutputFormat {
    Table,
    Json,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliTransportMode {
    Live,
    Mock,
}
