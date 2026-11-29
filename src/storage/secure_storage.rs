use crate::config::{restrict_dir_permissions, restrict_file_permissions, AppConfig};
use crate::errors::{Result, WoltError};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const SERVICE_NAME: &str = "woltctl";
const SESSION_KEY: &str = "wolt_session_v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretStorageKind {
    SystemKeyring,
    RestrictedFile,
    InMemoryTest,
}

impl std::fmt::Display for SecretStorageKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SystemKeyring => write!(f, "system-keyring"),
            Self::RestrictedFile => write!(f, "restricted-file (0600)"),
            Self::InMemoryTest => write!(f, "in-memory (test)"),
        }
    }
}

pub trait SecretBackend: Send + Sync {
    fn get_secret(&self, key: &str) -> Result<Option<String>>;
    fn set_secret(&self, key: &str, value: &str) -> Result<()>;
    fn delete_secret(&self, key: &str) -> Result<()>;
    fn kind(&self) -> SecretStorageKind;
}

pub struct SecureStorage {
    backend: Arc<dyn SecretBackend>,
}

impl SecureStorage {
    pub fn open_default() -> Result<Self> {
        let data_dir = AppConfig::default_data_dir()?;
        if std::env::var_os("WOLTCTL_DATA_DIR").is_some()
            || std::env::var_os("WOLTCTL_USE_FILE_KEYRING").is_some()
        {
            return Ok(Self::restricted_file(data_dir.join("session.secret.json")));
        }
        Self::open_with_dir(data_dir)
    }

    pub fn open_with_dir(data_dir: PathBuf) -> Result<Self> {
        let fallback_path = data_dir.join("session.secret.json");
        match keyring::Entry::new(SERVICE_NAME, "probe") {
            Ok(entry) => match entry.get_password() {
                Ok(_) | Err(keyring::Error::NoEntry) => {
                    return Ok(Self {
                        backend: Arc::new(KeyringWithFallback {
                            fallback_path,
                            active_kind: Mutex::new(SecretStorageKind::SystemKeyring),
                        }),
                    });
                }
                Err(e) => {
                    tracing::debug!(
                        "OS keyring unavailable ({e}); using 0600 restricted local secret storage"
                    );
                }
            },
            Err(e) => {
                tracing::debug!("Keyring init unavailable ({e}); using restricted file");
            }
        }
        Ok(Self {
            backend: Arc::new(RestrictedFileBackend {
                path: fallback_path,
            }),
        })
    }

    pub fn in_memory() -> Self {
        Self {
            backend: Arc::new(InMemorySecretBackend::default()),
        }
    }

    pub fn restricted_file(path: PathBuf) -> Self {
        Self {
            backend: Arc::new(RestrictedFileBackend { path }),
        }
    }

    pub fn kind(&self) -> SecretStorageKind {
        self.backend.kind()
    }

    pub fn load_session_json(&self) -> Result<Option<String>> {
        self.backend.get_secret(SESSION_KEY)
    }

    pub fn save_session_json(&self, json: &str) -> Result<()> {
        self.backend.set_secret(SESSION_KEY, json)
    }

    pub fn clear_session(&self) -> Result<()> {
        self.backend.delete_secret(SESSION_KEY)
    }
}

struct KeyringWithFallback {
    fallback_path: PathBuf,
    active_kind: Mutex<SecretStorageKind>,
}

impl SecretBackend for KeyringWithFallback {
    fn get_secret(&self, key: &str) -> Result<Option<String>> {
        let entry = keyring::Entry::new(SERVICE_NAME, key)
            .map_err(|e| WoltError::SecureStorage(format!("Keyring init failed: {e}")))?;
        match entry.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => RestrictedFileBackend {
                path: self.fallback_path.clone(),
            }
            .get_secret(key),
            Err(e) => {
                tracing::debug!("Keyring read failed ({e}); checking restricted fallback file");
                *self.active_kind.lock().unwrap() = SecretStorageKind::RestrictedFile;
                RestrictedFileBackend {
                    path: self.fallback_path.clone(),
                }
                .get_secret(key)
            }
        }
    }

    fn set_secret(&self, key: &str, value: &str) -> Result<()> {
        let entry = keyring::Entry::new(SERVICE_NAME, key)
            .map_err(|e| WoltError::SecureStorage(format!("Keyring init failed: {e}")))?;
        match entry.set_password(value) {
            Ok(()) => {
                *self.active_kind.lock().unwrap() = SecretStorageKind::SystemKeyring;
                let _ = fs::remove_file(&self.fallback_path);
                Ok(())
            }
            Err(e) => {
                tracing::warn!(
                    "OS keyring write failed ({e}); falling back to 0600 restricted file"
                );
                *self.active_kind.lock().unwrap() = SecretStorageKind::RestrictedFile;
                RestrictedFileBackend {
                    path: self.fallback_path.clone(),
                }
                .set_secret(key, value)
            }
        }
    }

    fn delete_secret(&self, key: &str) -> Result<()> {
        if let Ok(entry) = keyring::Entry::new(SERVICE_NAME, key) {
            let _ = entry.delete_credential();
        }
        RestrictedFileBackend {
            path: self.fallback_path.clone(),
        }
        .delete_secret(key)
    }

    fn kind(&self) -> SecretStorageKind {
        *self.active_kind.lock().unwrap()
    }
}

struct RestrictedFileBackend {
    path: PathBuf,
}

impl SecretBackend for RestrictedFileBackend {
    fn get_secret(&self, key: &str) -> Result<Option<String>> {
        if !self.path.exists() {
            return Ok(None);
        }
        let raw = fs::read_to_string(&self.path)
            .map_err(|e| WoltError::SecureStorage(format!("Failed reading secret file: {e}")))?;
        let map: HashMap<String, String> = serde_json::from_str(&raw).unwrap_or_default();
        Ok(map.get(key).cloned())
    }

    fn set_secret(&self, key: &str, value: &str) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| WoltError::SecureStorage(format!("Failed creating dir: {e}")))?;
            restrict_dir_permissions(parent)?;
        }
        let mut map: HashMap<String, String> = if self.path.exists() {
            fs::read_to_string(&self.path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default()
        } else {
            HashMap::new()
        };
        map.insert(key.to_string(), value.to_string());
        let json = serde_json::to_string(&map)
            .map_err(|e| WoltError::SecureStorage(format!("Serialize secret failed: {e}")))?;
        fs::write(&self.path, json)
            .map_err(|e| WoltError::SecureStorage(format!("Failed writing secret file: {e}")))?;
        restrict_file_permissions(&self.path)?;
        Ok(())
    }

    fn delete_secret(&self, key: &str) -> Result<()> {
        if !self.path.exists() {
            return Ok(());
        }
        let mut map: HashMap<String, String> = fs::read_to_string(&self.path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        map.remove(key);
        if map.is_empty() {
            let _ = fs::remove_file(&self.path);
        } else {
            let json = serde_json::to_string(&map)
                .map_err(|e| WoltError::SecureStorage(format!("Serialize secret failed: {e}")))?;
            fs::write(&self.path, json).map_err(|e| {
                WoltError::SecureStorage(format!("Failed updating secret file: {e}"))
            })?;
            restrict_file_permissions(&self.path)?;
        }
        Ok(())
    }

    fn kind(&self) -> SecretStorageKind {
        SecretStorageKind::RestrictedFile
    }
}

#[derive(Default)]
struct InMemorySecretBackend {
    map: Mutex<HashMap<String, String>>,
}

impl SecretBackend for InMemorySecretBackend {
    fn get_secret(&self, key: &str) -> Result<Option<String>> {
        Ok(self.map.lock().unwrap().get(key).cloned())
    }

    fn set_secret(&self, key: &str, value: &str) -> Result<()> {
        self.map
            .lock()
            .unwrap()
            .insert(key.to_string(), value.to_string());
        Ok(())
    }

    fn delete_secret(&self, key: &str) -> Result<()> {
        self.map.lock().unwrap().remove(key);
        Ok(())
    }

    fn kind(&self) -> SecretStorageKind {
        SecretStorageKind::InMemoryTest
    }
}
