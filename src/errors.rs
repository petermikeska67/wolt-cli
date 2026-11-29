use std::process::ExitCode;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum WoltExitCode {
    Success = 0,
    GeneralError = 1,
    UsageOrValidation = 2,
    AuthRequired = 3,
    NetworkOrRateLimit = 4,
    Conflict = 5,
    Unavailable = 6,
    OrderAmbiguous = 7,
    UnsupportedApi = 8,
    UserCancelled = 130,
}

impl From<WoltExitCode> for ExitCode {
    fn from(code: WoltExitCode) -> Self {
        ExitCode::from(code as u8)
    }
}

#[derive(Debug, Error)]
pub enum WoltError {
    #[error("Authentication required.\n\nRun:\n    woltctl auth login")]
    NotAuthenticated,

    #[error("Your Wolt session has expired.\n\nRun:\n    woltctl auth login")]
    SessionExpired,

    #[error("Wolt is rate-limiting requests.{retry_hint}")]
    RateLimited {
        retry_after_secs: Option<u64>,
        retry_hint: String,
    },

    #[error("Network error: {0}")]
    Network(String),

    #[error("Unexpected response schema from `{endpoint}`: {detail}")]
    SchemaMismatch { endpoint: String, detail: String },

    #[error("Wolt API error (HTTP {status}): {message}")]
    Api { status: u16, message: String },

    #[error("Invalid or missing delivery location: {0}")]
    Location(String),

    #[error("Venue `{venue}` is currently unavailable{reason}.")]
    VenueUnavailable { venue: String, reason: String },

    #[error("Menu item `{item}` is currently unavailable.")]
    ItemUnavailable { item: String },

    #[error("Invalid item customization: {0}")]
    InvalidCustomization(String),

    #[error("Cart conflict: an active basket already exists for `{existing_venue}` ({existing_venue_id}), while adding from `{requested_venue}` ({requested_venue_id}).\nPass `--replace` or clear the existing basket first so nothing is discarded silently.")]
    CartConflict {
        existing_venue: String,
        existing_venue_id: String,
        requested_venue: String,
        requested_venue_id: String,
    },

    #[error("No active basket found{0}.")]
    CartNotFound(String),

    #[error("Checkout details changed ({field}: expected {expected}, got {actual}). Review the updated order summary and confirm again.")]
    CheckoutChanged {
        field: String,
        expected: String,
        actual: String,
    },

    #[error("Checkout error: {0}")]
    CheckoutFailed(String),

    #[error("Payment failed: {0}")]
    PaymentFailed(String),

    #[error("Order submission outcome is ambiguous ({0}).\nDo NOT retry blindly! Check `woltctl orders active` and `woltctl orders history` first.")]
    OrderAmbiguous(String),

    #[error("Duplicate order prevented by idempotency guard: {0}")]
    DuplicateOrderPrevented(String),

    #[error("Unsupported operation: {0}")]
    UnsupportedOperation(String),

    #[error("Order cancelled by user before submission.")]
    UserCancelled,

    #[error("Configuration error: {0}")]
    Config(String),

    #[error("Local storage error: {0}")]
    Storage(String),

    #[error("Secure storage error: {0}")]
    SecureStorage(String),

    #[error("Validation error: {0}")]
    Validation(String),

    #[error("Terminal or I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

impl WoltError {
    pub fn rate_limited(retry_after_secs: Option<u64>) -> Self {
        let retry_hint = match retry_after_secs {
            Some(s) => format!(" Retry after {s} seconds."),
            None => " Please wait a moment and try again.".into(),
        };
        Self::RateLimited {
            retry_after_secs,
            retry_hint,
        }
    }

    pub fn exit_code(&self) -> WoltExitCode {
        match self {
            Self::NotAuthenticated | Self::SessionExpired => WoltExitCode::AuthRequired,
            Self::RateLimited { .. } | Self::Network(_) => WoltExitCode::NetworkOrRateLimit,
            Self::CartConflict { .. }
            | Self::CheckoutChanged { .. }
            | Self::DuplicateOrderPrevented(_) => WoltExitCode::Conflict,
            Self::VenueUnavailable { .. } | Self::ItemUnavailable { .. } => {
                WoltExitCode::Unavailable
            }
            Self::OrderAmbiguous(_) => WoltExitCode::OrderAmbiguous,
            Self::UnsupportedOperation(_) => WoltExitCode::UnsupportedApi,
            Self::UserCancelled => WoltExitCode::UserCancelled,
            Self::InvalidCustomization(_)
            | Self::Validation(_)
            | Self::Config(_)
            | Self::Location(_) => WoltExitCode::UsageOrValidation,
            _ => WoltExitCode::GeneralError,
        }
    }
}

pub type Result<T> = std::result::Result<T, WoltError>;
