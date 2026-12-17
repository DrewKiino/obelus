use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use crate::common::lock::locked;
use rusqlite::{Connection, OptionalExtension, params};
use uml::{Comparison, PortError, Store, WatchRecord};

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS watches (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    folder TEXT NOT NULL,
    comparison TEXT NOT NULL
)";

const BASELINE_TO_FLOOR: &str = "BEGIN;
ALTER TABLE watches RENAME TO watches_with_baseline;
CREATE TABLE watches (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    folder TEXT NOT NULL,
    floor TEXT,
    ceiling TEXT
);
INSERT INTO watches (id, folder, floor) SELECT id, folder, baseline FROM watches_with_baseline;
DROP TABLE watches_with_baseline;
COMMIT;";

const FLOOR_TO_COMPARISON: &str = r#"BEGIN;
ALTER TABLE watches RENAME TO watches_with_floor;
CREATE TABLE watches (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    folder TEXT NOT NULL,
    comparison TEXT NOT NULL
);
INSERT INTO watches (id, folder, comparison)
SELECT id, folder, CASE
    WHEN floor IS NULL THEN '{"mode":"onlyUnpushed"}'
    ELSE json_object('mode', 'rangeDiff', 'old', json('null'), 'new', json_object('base', floor, 'tip', ceiling))
END FROM watches_with_floor;
DROP TABLE watches_with_floor;
COMMIT;"#;

pub struct SqliteStore {
    connection: Mutex<Connection>,
}

fn failed(error: rusqlite::Error) -> PortError {
    PortError(format!("the watch store failed: {error}"))
}

fn has_column(connection: &Connection, column: &str) -> Result<bool, rusqlite::Error> {
    connection
        .prepare("SELECT 1 FROM pragma_table_info('watches') WHERE name = ?1")?
        .exists([column])
}

fn stored(comparison: &Comparison) -> Result<String, PortError> {
    serde_json::to_string(comparison).map_err(|error| PortError(error.to_string()))
}

fn comparison_in(text: String) -> rusqlite::Result<Comparison> {
    serde_json::from_str(&text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(error))
    })
}

impl SqliteStore {
    pub fn open(path: &Path) -> Result<SqliteStore, PortError> {
        let connection = Connection::open(path).map_err(failed)?;
        if has_column(&connection, "baseline").map_err(failed)? {
            connection
                .execute_batch(BASELINE_TO_FLOOR)
                .map_err(failed)?;
        }
        if has_column(&connection, "floor").map_err(failed)? {
            connection
                .execute_batch(FLOOR_TO_COMPARISON)
                .map_err(failed)?;
        }
        connection.execute(SCHEMA, []).map_err(failed)?;
        Ok(SqliteStore {
            connection: Mutex::new(connection),
        })
    }

    fn connection(&self) -> MutexGuard<'_, Connection> {
        locked(&self.connection)
    }
}

impl Store for SqliteStore {
    fn watches(&self) -> Result<Vec<WatchRecord>, PortError> {
        let connection = self.connection();
        let mut query = connection
            .prepare("SELECT id, folder, comparison FROM watches ORDER BY id")
            .map_err(failed)?;
        query
            .query_map([], |row| {
                Ok(WatchRecord {
                    id: row.get::<_, i64>(0)?.to_string(),
                    folder: row.get(1)?,
                    comparison: comparison_in(row.get(2)?)?,
                })
            })
            .map_err(failed)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(failed)
    }

    fn add(&self, folder: &str, comparison: &Comparison) -> Result<WatchRecord, PortError> {
        let stored = stored(comparison)?;
        let connection = self.connection();
        let existing: Option<i64> = connection
            .query_row(
                "SELECT id FROM watches WHERE folder = ?1 AND comparison = ?2",
                params![folder, stored],
                |row| row.get(0),
            )
            .optional()
            .map_err(failed)?;
        let id = match existing {
            Some(id) => id,
            None => {
                connection
                    .execute(
                        "INSERT INTO watches (folder, comparison) VALUES (?1, ?2)",
                        params![folder, stored],
                    )
                    .map_err(failed)?;
                connection.last_insert_rowid()
            }
        };
        Ok(WatchRecord {
            id: id.to_string(),
            folder: folder.to_string(),
            comparison: comparison.clone(),
        })
    }

    fn set_comparison(&self, id: &str, comparison: &Comparison) -> Result<(), PortError> {
        let stored = stored(comparison)?;
        self.connection()
            .execute(
                "UPDATE watches SET comparison = ?2 WHERE id = ?1",
                params![id, stored],
            )
            .map(|_| ())
            .map_err(failed)
    }

    fn remove(&self, id: &str) -> Result<(), PortError> {
        self.connection()
            .execute("DELETE FROM watches WHERE id = ?1", params![id])
            .map(|_| ())
            .map_err(failed)
    }
}
