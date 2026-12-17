use std::path::Path;
use std::sync::Mutex;

use crate::common::lock::locked;
use indexmap::IndexMap;
use rusqlite::{Connection, params};
use uml::PortError;

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS user_settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
)";

pub struct SqliteSettings {
    connection: Mutex<Connection>,
}

fn failed(error: rusqlite::Error) -> PortError {
    PortError(format!("the settings store failed: {error}"))
}

impl SqliteSettings {
    pub fn open(path: &Path) -> Result<SqliteSettings, PortError> {
        let connection = Connection::open(path).map_err(failed)?;
        connection.execute(SCHEMA, []).map_err(failed)?;
        Ok(SqliteSettings {
            connection: Mutex::new(connection),
        })
    }

    pub fn all(&self) -> Result<IndexMap<String, String>, PortError> {
        let connection = locked(&self.connection);
        let mut query = connection
            .prepare("SELECT key, value FROM user_settings ORDER BY key")
            .map_err(failed)?;
        query
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(failed)?
            .collect::<Result<IndexMap<_, _>, _>>()
            .map_err(failed)
    }

    pub fn set(&self, key: &str, value: &str) -> Result<(), PortError> {
        locked(&self.connection)
            .execute(
                "INSERT INTO user_settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map(|_| ())
            .map_err(failed)
    }
}
