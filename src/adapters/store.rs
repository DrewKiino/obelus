use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use diff_core::{PortError, Store, WatchRecord};
use rusqlite::{Connection, params};

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS watches (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    folder TEXT NOT NULL,
    baseline TEXT NOT NULL,
    UNIQUE (folder, baseline)
)";

pub struct SqliteStore {
    connection: Mutex<Connection>,
}

fn failed(error: rusqlite::Error) -> PortError {
    PortError(format!("the watch store failed: {error}"))
}

impl SqliteStore {
    pub fn open(path: &Path) -> Result<SqliteStore, PortError> {
        let connection = Connection::open(path).map_err(failed)?;
        connection.execute(SCHEMA, []).map_err(failed)?;
        Ok(SqliteStore {
            connection: Mutex::new(connection),
        })
    }

    fn connection(&self) -> MutexGuard<'_, Connection> {
        self.connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl Store for SqliteStore {
    fn watches(&self) -> Result<Vec<WatchRecord>, PortError> {
        let connection = self.connection();
        let mut query = connection
            .prepare("SELECT id, folder, baseline FROM watches ORDER BY id")
            .map_err(failed)?;
        query
            .query_map([], |row| {
                Ok(WatchRecord {
                    id: row.get::<_, i64>(0)?.to_string(),
                    folder: row.get(1)?,
                    baseline: row.get(2)?,
                })
            })
            .map_err(failed)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(failed)
    }

    fn add(&self, folder: &str, baseline: &str) -> Result<WatchRecord, PortError> {
        let connection = self.connection();
        connection
            .execute(
                "INSERT OR IGNORE INTO watches (folder, baseline) VALUES (?1, ?2)",
                params![folder, baseline],
            )
            .map_err(failed)?;
        let id: i64 = connection
            .query_row(
                "SELECT id FROM watches WHERE folder = ?1 AND baseline = ?2",
                params![folder, baseline],
                |row| row.get(0),
            )
            .map_err(failed)?;
        Ok(WatchRecord {
            id: id.to_string(),
            folder: folder.to_string(),
            baseline: baseline.to_string(),
        })
    }

    fn remove(&self, id: &str) -> Result<(), PortError> {
        self.connection()
            .execute("DELETE FROM watches WHERE id = ?1", params![id])
            .map(|_| ())
            .map_err(failed)
    }
}
