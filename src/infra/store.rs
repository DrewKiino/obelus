use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use crate::common::lock::locked;
use rusqlite::{Connection, OptionalExtension, params};
use uml::{PortError, Range, Store, WatchRecord};

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS watches (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    folder TEXT NOT NULL,
    floor TEXT,
    ceiling TEXT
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

pub struct SqliteStore {
    connection: Mutex<Connection>,
}

fn failed(error: rusqlite::Error) -> PortError {
    PortError(format!("the watch store failed: {error}"))
}

fn has_baseline_column(connection: &Connection) -> Result<bool, rusqlite::Error> {
    connection
        .prepare("SELECT 1 FROM pragma_table_info('watches') WHERE name = 'baseline'")?
        .exists([])
}

impl SqliteStore {
    pub fn open(path: &Path) -> Result<SqliteStore, PortError> {
        let connection = Connection::open(path).map_err(failed)?;
        if has_baseline_column(&connection).map_err(failed)? {
            connection
                .execute_batch(BASELINE_TO_FLOOR)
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
            .prepare("SELECT id, folder, floor, ceiling FROM watches ORDER BY id")
            .map_err(failed)?;
        query
            .query_map([], |row| {
                Ok(WatchRecord {
                    id: row.get::<_, i64>(0)?.to_string(),
                    folder: row.get(1)?,
                    range: Range {
                        floor: row.get(2)?,
                        ceiling: row.get(3)?,
                    },
                })
            })
            .map_err(failed)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(failed)
    }

    fn add(&self, folder: &str, range: &Range) -> Result<WatchRecord, PortError> {
        let connection = self.connection();
        let existing: Option<i64> = connection
            .query_row(
                "SELECT id FROM watches WHERE folder = ?1 AND floor IS ?2 AND ceiling IS ?3",
                params![folder, range.floor, range.ceiling],
                |row| row.get(0),
            )
            .optional()
            .map_err(failed)?;
        let id = match existing {
            Some(id) => id,
            None => {
                connection
                    .execute(
                        "INSERT INTO watches (folder, floor, ceiling) VALUES (?1, ?2, ?3)",
                        params![folder, range.floor, range.ceiling],
                    )
                    .map_err(failed)?;
                connection.last_insert_rowid()
            }
        };
        Ok(WatchRecord {
            id: id.to_string(),
            folder: folder.to_string(),
            range: range.clone(),
        })
    }

    fn set_range(&self, id: &str, range: &Range) -> Result<(), PortError> {
        self.connection()
            .execute(
                "UPDATE watches SET floor = ?2, ceiling = ?3 WHERE id = ?1",
                params![id, range.floor, range.ceiling],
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
