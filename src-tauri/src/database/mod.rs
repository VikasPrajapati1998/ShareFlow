//! Settings and transfer history in one small SQLite file. File contents, text contents
//! and pairing codes are never stored.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::{Error, ErrorCode, Result};
use crate::model::{ThemePreference, TransportPreference, HARD_MAX_BYTES, MB};

const MAX_HISTORY: u32 = 1_000;
const MAX_NAME_CHARS: usize = 60;
const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS settings (id INTEGER PRIMARY KEY CHECK (id = 1), value TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS history (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL,
        file_count INTEGER NOT NULL,
        direction TEXT NOT NULL,
        size INTEGER NOT NULL,
        device_name TEXT NOT NULL,
        status TEXT NOT NULL,
        timestamp INTEGER NOT NULL
    );";

/// Everything the user can configure.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub device_name: String,
    pub download_dir: PathBuf,
    pub max_transfer_mb: u64,
    pub code_expiry_seconds: u64,
    pub theme: ThemePreference,
    pub preferred_transport: TransportPreference,
    pub auto_discovery: bool,
    pub notifications: bool,
    pub save_history: bool,
}

impl Settings {
    /// The settings of a new installation.
    pub fn defaults(download_dir: PathBuf) -> Self {
        let name = gethostname::gethostname().to_string_lossy().trim().chars().take(MAX_NAME_CHARS).collect::<String>();
        Self {
            device_name: if name.is_empty() { "My computer".into() } else { name },
            download_dir,
            max_transfer_mb: HARD_MAX_BYTES / MB,
            code_expiry_seconds: 300,
            theme: ThemePreference::default(),
            preferred_transport: TransportPreference::default(),
            auto_discovery: true,
            notifications: true,
            save_history: true,
        }
    }

    /// Checks all values and tidies the name.
    pub fn validated(mut self) -> Result<Self> {
        let invalid = |message: &str| Err(Error::new(ErrorCode::InvalidInput, message));
        self.device_name = self.device_name.trim().to_owned();
        if self.device_name.is_empty() || self.device_name.chars().count() > MAX_NAME_CHARS {
            return invalid("The device name must have 1 to 60 characters.");
        }
        if !(1..=HARD_MAX_BYTES / MB).contains(&self.max_transfer_mb) {
            return invalid("The maximum transfer size must be between 1 MB and 20 GB.");
        }
        if !(60..=1800).contains(&self.code_expiry_seconds) {
            return invalid("Codes can be valid for 1 to 30 minutes.");
        }
        if !self.download_dir.is_absolute() {
            return invalid("Choose a download folder.");
        }
        Ok(self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    Sent,
    Received,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HistoryStatus {
    Completed,
    Failed,
    Cancelled,
    Declined,
}

/// One past transfer: names and numbers only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: i64,
    pub name: String,
    pub file_count: u32,
    pub direction: Direction,
    pub size: u64,
    pub device_name: String,
    pub status: HistoryStatus,
    pub timestamp: u64,
}

/// The database connection.
pub struct Database(Mutex<Connection>);

impl Database {
    /// Opens or creates the database file. A damaged file is set aside and replaced; if no
    /// file can be used at all, settings and history last until the program ends.
    pub fn open(path: &Path) -> Result<Self> {
        let error = match Connection::open(path).and_then(Self::prepare) {
            Ok(database) => return Ok(database),
            Err(error) => error,
        };
        tracing::error!(%error, "the database cannot be used");
        let damaged = matches!(
            error.sqlite_error_code(),
            Some(rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt)
        );
        if damaged && std::fs::rename(path, path.with_extension("damaged")).is_ok() {
            if let Ok(database) = Connection::open(path).and_then(Self::prepare) {
                return Ok(database);
            }
        }
        Connection::open_in_memory().and_then(Self::prepare).map_err(failed)
    }

    fn prepare(connection: Connection) -> rusqlite::Result<Self> {
        // Two copies of the app may use the same file.
        connection.busy_timeout(std::time::Duration::from_secs(3))?;
        connection.execute_batch(SCHEMA)?;
        Ok(Self(Mutex::new(connection)))
    }

    fn connection(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Loads the settings; unreadable ones are replaced by `defaults`.
    pub fn settings(&self, defaults: Settings) -> Result<Settings> {
        let stored: Option<String> = self
            .connection()
            .query_row("SELECT value FROM settings WHERE id = 1", [], |row| row.get(0))
            .optional()
            .map_err(failed)?;
        let Some(stored) = stored else { return Ok(defaults) };
        match serde_json::from_str::<Settings>(&stored) {
            Ok(settings) => Ok(settings.validated().unwrap_or(defaults)),
            Err(error) => {
                tracing::warn!(%error, "stored settings are not readable, using defaults");
                Ok(defaults)
            }
        }
    }

    /// Stores the settings.
    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        let value = serde_json::to_string(settings).map_err(|e| Error::from(ErrorCode::Internal).caused_by(e))?;
        self.connection()
            .execute("INSERT INTO settings (id, value) VALUES (1, ?1) ON CONFLICT (id) DO UPDATE SET value = ?1", [value])
            .map_err(failed)?;
        Ok(())
    }

    /// Adds a transfer that ended now. The entry's ID and time are assigned here.
    pub fn add_history(&self, entry: &HistoryEntry) -> Result<()> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64;
        let connection = self.connection();
        connection
            .execute(
                "INSERT INTO history (name, file_count, direction, size, device_name, status, timestamp)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    entry.name,
                    entry.file_count,
                    to_text(entry.direction)?,
                    entry.size as i64,
                    entry.device_name,
                    to_text(entry.status)?,
                    now
                ],
            )
            .map_err(failed)?;
        connection
            .execute("DELETE FROM history WHERE id <= (SELECT MAX(id) FROM history) - ?1", [MAX_HISTORY])
            .map_err(failed)?;
        Ok(())
    }

    /// All transfers, newest first.
    pub fn history(&self) -> Result<Vec<HistoryEntry>> {
        let connection = self.connection();
        let mut statement = connection
            .prepare("SELECT id, name, file_count, direction, size, device_name, status, timestamp FROM history ORDER BY id DESC")
            .map_err(failed)?;
        let rows = statement
            .query_map([], |row| {
                Ok(HistoryEntry {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    file_count: row.get(2)?,
                    direction: from_text(3, row.get(3)?)?,
                    size: row.get::<_, i64>(4)? as u64,
                    device_name: row.get(5)?,
                    status: from_text(6, row.get(6)?)?,
                    timestamp: row.get::<_, i64>(7)? as u64,
                })
            })
            .map_err(failed)?;
        rows.collect::<rusqlite::Result<_>>().map_err(failed)
    }

    /// Deletes the whole history.
    pub fn clear_history(&self) -> Result<()> {
        self.connection().execute("DELETE FROM history", []).map_err(failed)?;
        Ok(())
    }
}

fn to_text<T: Serialize>(value: T) -> Result<String> {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(text)) => Ok(text),
        _ => Err(ErrorCode::Internal.into()),
    }
}

fn from_text<T: serde::de::DeserializeOwned>(column: usize, text: String) -> rusqlite::Result<T> {
    serde_json::from_value(serde_json::Value::String(text))
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, Box::new(e)))
}

fn failed(error: rusqlite::Error) -> Error {
    Error::new(ErrorCode::Internal, "The settings and history file could not be used.").caused_by(error)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> (tempfile::TempDir, Database) {
        let dir = tempfile::tempdir().unwrap();
        let database = Database::open(&dir.path().join("test.db")).unwrap();
        (dir, database)
    }

    #[test]
    fn settings_are_kept_and_checked() {
        let (dir, database) = open();
        let defaults = Settings::defaults(dir.path().to_owned());
        assert_eq!(database.settings(defaults.clone()).unwrap(), defaults);
        let changed = Settings { device_name: "Büro".into(), max_transfer_mb: 100, ..defaults.clone() };
        database.save_settings(&changed).unwrap();
        assert_eq!(database.settings(defaults.clone()).unwrap(), changed);
        assert!(Settings { max_transfer_mb: 20 * 1024 + 1, ..defaults.clone() }.validated().is_err());
        assert!(Settings { max_transfer_mb: 0, ..defaults.clone() }.validated().is_err());
        assert!(Settings { device_name: "  ".into(), ..defaults.clone() }.validated().is_err());
        assert!(Settings { code_expiry_seconds: 5, ..defaults }.validated().is_err());
    }

    #[test]
    fn a_damaged_file_does_not_stop_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db");
        std::fs::write(&path, "this is not a database, but long enough to look like one".repeat(50)).unwrap();
        let database = Database::open(&path).unwrap();
        let settings = Settings::defaults(dir.path().to_owned());
        database.save_settings(&settings).unwrap();
        drop(database);
        assert!(path.with_extension("damaged").exists());
        assert_eq!(Database::open(&path).unwrap().settings(settings.clone()).unwrap(), settings);
        // A path that can never be a file falls back to memory.
        assert!(Database::open(dir.path()).is_ok());
    }

    #[test]
    fn history_is_listed_newest_first_and_cleared() {
        let (_dir, database) = open();
        let entry = |name: &str| HistoryEntry {
            id: 0,
            name: name.into(),
            file_count: 2,
            direction: Direction::Received,
            size: 42,
            device_name: "Laptop".into(),
            status: HistoryStatus::Completed,
            timestamp: 0,
        };
        database.add_history(&entry("first")).unwrap();
        database.add_history(&entry("second")).unwrap();
        let history = database.history().unwrap();
        assert_eq!(history.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(), ["second", "first"]);
        assert_eq!((history[0].size, history[0].direction), (42, Direction::Received));
        assert!(history[0].timestamp > 1_700_000_000_000);
        database.clear_history().unwrap();
        assert!(database.history().unwrap().is_empty());
    }
}
