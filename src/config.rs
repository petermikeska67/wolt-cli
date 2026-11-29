use crate::errors::{Result, WoltError};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum OutputFormat {
    #[default]
    Table,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum TransportMode {
    /// Real Wolt consumer APIs (`consumer-api.wolt.com`, `restaurant-api.wolt.com`, `authentication.wolt.com`)
    #[default]
    Live,
    /// Explicit local mock transport for tests and offline exploration (`--mock` only)
    Mock,
}

impl std::fmt::Display for TransportMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Live => write!(f, "live"),
            Self::Mock => write!(f, "mock"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub output: OutputFormat,
    pub use_tui: bool,
    pub language: String,
    pub transport: TransportMode,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            output: OutputFormat::Table,
            use_tui: false,
            language: "en".to_string(),
            transport: TransportMode::Live,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LocationConfig {
    pub default_address_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkConfig {
    pub timeout_seconds: u64,
    pub retry_attempts: u32,
    pub consumer_api_base: String,
    pub restaurant_api_base: String,
    pub auth_api_base: String,
    pub nominatim_base: String,
    pub web_base: String,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            timeout_seconds: 30,
            retry_attempts: 3,
            consumer_api_base: "https://consumer-api.wolt.com".to_string(),
            restaurant_api_base: "https://restaurant-api.wolt.com".to_string(),
            auth_api_base: "https://authentication.wolt.com".to_string(),
            nominatim_base: "https://nominatim.openstreetmap.org".to_string(),
            web_base: "https://wolt.com".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackingConfig {
    pub poll_interval_seconds: u64,
    pub max_poll_interval_seconds: u64,
}

impl Default for TrackingConfig {
    fn default() -> Self {
        Self {
            poll_interval_seconds: 30,
            max_poll_interval_seconds: 120,
        }
    }
}

/// Non-secret user configuration. Credentials, tokens, and cookies are NEVER persisted here.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AppConfig {
    pub general: GeneralConfig,
    pub location: LocationConfig,
    pub network: NetworkConfig,
    pub tracking: TrackingConfig,
}

impl AppConfig {
    pub fn default_config_path() -> Result<PathBuf> {
        if let Ok(p) = std::env::var("WOLTCTL_CONFIG") {
            if !p.trim().is_empty() {
                return Ok(PathBuf::from(p));
            }
        }
        let dirs = ProjectDirs::from("org", "woltctl", "woltctl")
            .ok_or_else(|| WoltError::Config("Could not locate XDG config directory".into()))?;
        Ok(dirs.config_dir().join("config.toml"))
    }

    pub fn default_data_dir() -> Result<PathBuf> {
        if let Ok(p) = std::env::var("WOLTCTL_DATA_DIR") {
            if !p.trim().is_empty() {
                return Ok(PathBuf::from(p));
            }
        }
        let dirs = ProjectDirs::from("org", "woltctl", "woltctl")
            .ok_or_else(|| WoltError::Config("Could not locate XDG data directory".into()))?;
        Ok(dirs.data_local_dir().to_path_buf())
    }

    pub fn load(path_override: Option<&Path>) -> Result<(Self, PathBuf)> {
        let path = match path_override {
            Some(p) => p.to_path_buf(),
            None => Self::default_config_path()?,
        };

        let cfg = if path.exists() {
            let raw = fs::read_to_string(&path).map_err(|e| {
                WoltError::Config(format!("Failed reading {}: {e}", path.display()))
            })?;
            toml::from_str::<AppConfig>(&raw).map_err(|e| {
                WoltError::Config(format!("Invalid TOML in {}: {e}", path.display()))
            })?
        } else {
            AppConfig::default()
        };

        cfg.validate()?;
        Ok((cfg, path))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| WoltError::Config(format!("Failed creating config dir: {e}")))?;
            restrict_dir_permissions(parent)?;
        }
        let serialized = toml::to_string_pretty(self)
            .map_err(|e| WoltError::Config(format!("Failed serializing config: {e}")))?;
        fs::write(path, serialized)
            .map_err(|e| WoltError::Config(format!("Failed writing {}: {e}", path.display())))?;
        restrict_file_permissions(path)?;
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        if self.network.timeout_seconds == 0 || self.network.timeout_seconds > 300 {
            return Err(WoltError::Config(
                "network.timeout_seconds must be between 1 and 300".into(),
            ));
        }
        if self.network.retry_attempts > 10 {
            return Err(WoltError::Config(
                "network.retry_attempts must be at most 10".into(),
            ));
        }
        if self.tracking.poll_interval_seconds < 5 {
            return Err(WoltError::Config(
                "tracking.poll_interval_seconds must be >= 5".into(),
            ));
        }
        if self.tracking.max_poll_interval_seconds < self.tracking.poll_interval_seconds {
            return Err(WoltError::Config(
                "tracking.max_poll_interval_seconds must be >= poll_interval_seconds".into(),
            ));
        }
        for (field, val) in [
            ("network.consumer_api_base", &self.network.consumer_api_base),
            (
                "network.restaurant_api_base",
                &self.network.restaurant_api_base,
            ),
            ("network.auth_api_base", &self.network.auth_api_base),
            ("network.nominatim_base", &self.network.nominatim_base),
            ("network.web_base", &self.network.web_base),
        ] {
            validate_https_or_loopback(field, val)?;
        }
        Ok(())
    }
}

pub fn validate_https_or_loopback(field: &str, raw: &str) -> Result<()> {
    let parsed = Url::parse(raw)
        .map_err(|e| WoltError::Config(format!("{field} is not a valid URL: {e}")))?;
    let host = parsed.host_str().unwrap_or("");
    let is_loopback = matches!(host, "127.0.0.1" | "localhost" | "::1");
    if parsed.scheme() != "https" && !is_loopback {
        return Err(WoltError::Config(format!(
            "{field} must use https:// (http:// is allowed only for loopback test servers)"
        )));
    }
    Ok(())
}

pub fn restrict_file_permissions(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(|e| {
            WoltError::Storage(format!(
                "Failed setting 0600 permissions on {}: {e}",
                path.display()
            ))
        })?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

pub fn restrict_dir_permissions(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(|e| {
            WoltError::Storage(format!(
                "Failed setting 0700 permissions on {}: {e}",
                path.display()
            ))
        })?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}
