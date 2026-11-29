use crate::api::models::SavedLocation;
use crate::config::{restrict_dir_permissions, restrict_file_permissions, AppConfig};
use crate::errors::{Result, WoltError};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
pub struct IdempotencyRecord {
    pub key: String,
    pub request_hash: String,
    pub status: String,
    pub order_id: Option<String>,
    pub response_json: Option<String>,
}

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    pub fn open_default() -> Result<Self> {
        let dir = AppConfig::default_data_dir()?;
        Self::open_at(&dir.join("woltctl.db"))
    }

    pub fn open_at(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| WoltError::Storage(format!("Failed creating data dir: {e}")))?;
            restrict_dir_permissions(parent)?;
        }
        let conn = Connection::open(path)
            .map_err(|e| WoltError::Storage(format!("Failed opening SQLite db: {e}")))?;
        restrict_file_permissions(path)?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()
            .map_err(|e| WoltError::Storage(format!("Failed opening in-memory SQLite: {e}")))?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS kv_cache (
                cache_key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL,
                expires_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS saved_locations (
                id TEXT PRIMARY KEY,
                label TEXT NOT NULL,
                city TEXT NOT NULL,
                street TEXT NOT NULL,
                building TEXT NOT NULL,
                apartment TEXT NOT NULL,
                postal_code TEXT NOT NULL,
                lat REAL NOT NULL,
                lon REAL NOT NULL,
                source TEXT NOT NULL,
                is_selected INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS idempotency_records (
                idempotency_key TEXT PRIMARY KEY,
                request_hash TEXT NOT NULL,
                status TEXT NOT NULL,
                order_id TEXT,
                response_json TEXT,
                created_at INTEGER NOT NULL
            );
            ",
        )
        .map_err(|e| WoltError::Storage(format!("SQLite schema migration failed: {e}")))?;
        Ok(())
    }

    pub fn get_cache(&self, key: &str) -> Result<Option<String>> {
        let now = Utc::now().timestamp();
        let conn = self.conn.lock().unwrap();
        let row: Option<(String, i64)> = conn
            .query_row(
                "SELECT value_json, expires_at FROM kv_cache WHERE cache_key = ?1",
                params![key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| WoltError::Storage(format!("Cache lookup failed: {e}")))?;

        match row {
            Some((v, exp)) if exp > now => Ok(Some(v)),
            Some(_) => {
                let _ = conn.execute("DELETE FROM kv_cache WHERE cache_key = ?1", params![key]);
                Ok(None)
            }
            None => Ok(None),
        }
    }

    pub fn set_cache(&self, key: &str, value_json: &str, ttl_seconds: i64) -> Result<()> {
        let exp = Utc::now().timestamp() + ttl_seconds.max(1);
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO kv_cache (cache_key, value_json, expires_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(cache_key) DO UPDATE SET value_json = excluded.value_json, expires_at = excluded.expires_at",
            params![key, value_json, exp],
        )
        .map_err(|e| WoltError::Storage(format!("Cache write failed: {e}")))?;
        Ok(())
    }

    pub fn clear_cache(&self) -> Result<()> {
        self.conn
            .lock()
            .unwrap()
            .execute("DELETE FROM kv_cache", [])
            .map_err(|e| WoltError::Storage(format!("Cache clear failed: {e}")))?;
        Ok(())
    }

    pub fn upsert_location(&self, loc: &SavedLocation, select_it: bool) -> Result<()> {
        let now = Utc::now().timestamp();
        let mut conn = self.conn.lock().unwrap();
        let tx = conn
            .transaction()
            .map_err(|e| WoltError::Storage(format!("SQLite tx error: {e}")))?;
        if select_it {
            tx.execute("UPDATE saved_locations SET is_selected = 0", [])
                .map_err(|e| WoltError::Storage(format!("Location clear selected failed: {e}")))?;
        }
        tx.execute(
            "INSERT INTO saved_locations (id, label, city, street, building, apartment, postal_code, lat, lon, source, is_selected, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(id) DO UPDATE SET
                label = excluded.label,
                city = excluded.city,
                street = excluded.street,
                building = excluded.building,
                apartment = excluded.apartment,
                postal_code = excluded.postal_code,
                lat = excluded.lat,
                lon = excluded.lon,
                source = excluded.source,
                is_selected = CASE WHEN ?11 = 1 THEN 1 ELSE saved_locations.is_selected END,
                updated_at = excluded.updated_at",
            params![
                loc.id,
                loc.label,
                loc.city,
                loc.street,
                loc.building,
                loc.apartment,
                loc.postal_code,
                loc.lat,
                loc.lon,
                loc.source,
                if select_it || loc.is_selected { 1 } else { 0 },
                now,
            ],
        )
        .map_err(|e| WoltError::Storage(format!("Location upsert failed: {e}")))?;
        tx.commit()
            .map_err(|e| WoltError::Storage(format!("SQLite commit error: {e}")))?;
        Ok(())
    }

    pub fn select_location(&self, id: &str) -> Result<SavedLocation> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn
            .transaction()
            .map_err(|e| WoltError::Storage(format!("SQLite tx error: {e}")))?;
        tx.execute("UPDATE saved_locations SET is_selected = 0", [])
            .map_err(|e| WoltError::Storage(format!("Location reset failed: {e}")))?;
        let changed = tx
            .execute(
                "UPDATE saved_locations SET is_selected = 1 WHERE id = ?1",
                params![id],
            )
            .map_err(|e| WoltError::Storage(format!("Location select failed: {e}")))?;
        if changed == 0 {
            return Err(WoltError::Location(format!(
                "Saved location `{id}` not found"
            )));
        }
        tx.commit()
            .map_err(|e| WoltError::Storage(format!("SQLite commit error: {e}")))?;
        drop(conn);
        self.get_selected_location()?
            .ok_or_else(|| WoltError::Location(format!("Saved location `{id}` missing")))
    }

    pub fn list_locations(&self) -> Result<Vec<SavedLocation>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT id, label, city, street, building, apartment, postal_code, lat, lon, source, is_selected
                 FROM saved_locations ORDER BY is_selected DESC, updated_at DESC",
            )
            .map_err(|e| WoltError::Storage(format!("Location query failed: {e}")))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(SavedLocation {
                    id: r.get(0)?,
                    label: r.get(1)?,
                    city: r.get(2)?,
                    street: r.get(3)?,
                    building: r.get(4)?,
                    apartment: r.get(5)?,
                    postal_code: r.get(6)?,
                    lat: r.get(7)?,
                    lon: r.get(8)?,
                    source: r.get(9)?,
                    is_selected: r.get::<_, i64>(10)? != 0,
                })
            })
            .map_err(|e| WoltError::Storage(format!("Location map failed: {e}")))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| WoltError::Storage(format!("Location row error: {e}")))?);
        }
        Ok(out)
    }

    pub fn get_selected_location(&self) -> Result<Option<SavedLocation>> {
        let list = self.list_locations()?;
        Ok(list.into_iter().find(|l| l.is_selected))
    }

    pub fn get_idempotency(&self, key: &str) -> Result<Option<IdempotencyRecord>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT idempotency_key, request_hash, status, order_id, response_json
             FROM idempotency_records WHERE idempotency_key = ?1",
            params![key],
            |r| {
                Ok(IdempotencyRecord {
                    key: r.get(0)?,
                    request_hash: r.get(1)?,
                    status: r.get(2)?,
                    order_id: r.get(3)?,
                    response_json: r.get(4)?,
                })
            },
        )
        .optional()
        .map_err(|e| WoltError::Storage(format!("Idempotency lookup failed: {e}")))
    }

    pub fn reserve_idempotency(&self, key: &str, request_hash: &str) -> Result<()> {
        let now = Utc::now().timestamp();
        self.conn
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO idempotency_records (idempotency_key, request_hash, status, created_at)
                 VALUES (?1, ?2, 'in_flight', ?3)",
                params![key, request_hash, now],
            )
            .map_err(|e| WoltError::Storage(format!("Idempotency reserve failed: {e}")))?;
        Ok(())
    }

    pub fn complete_idempotency(
        &self,
        key: &str,
        status: &str,
        order_id: Option<&str>,
        response_json: Option<&str>,
    ) -> Result<()> {
        self.conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE idempotency_records SET status = ?2, order_id = ?3, response_json = ?4 WHERE idempotency_key = ?1",
                params![key, status, order_id, response_json],
            )
            .map_err(|e| WoltError::Storage(format!("Idempotency update failed: {e}")))?;
        Ok(())
    }
}
