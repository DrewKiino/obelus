use std::path::Path;
use std::sync::Mutex;

use language_servers::locked;
use rusqlite::{Connection, params};
use uml::PortError;

use crate::domain::link::{LinkStore, RemoteId, SavedMachine, SavedTab};

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS machines (
    name TEXT PRIMARY KEY,
    target TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS remote_tabs (
    machine TEXT NOT NULL,
    id TEXT NOT NULL,
    folder TEXT NOT NULL,
    branch TEXT NOT NULL,
    PRIMARY KEY (machine, id)
);";

pub struct SqliteLinks {
    connection: Mutex<Connection>,
}

fn failed(error: rusqlite::Error) -> PortError {
    PortError(format!("the machine store failed: {error}"))
}

impl SqliteLinks {
    pub fn open(path: &Path) -> Result<SqliteLinks, PortError> {
        let connection = Connection::open(path).map_err(failed)?;
        connection.execute_batch(SCHEMA).map_err(failed)?;
        Ok(SqliteLinks {
            connection: Mutex::new(connection),
        })
    }
}

impl LinkStore for SqliteLinks {
    fn machines(&self) -> Result<Vec<SavedMachine>, PortError> {
        locked(&self.connection)
            .prepare("SELECT name, target FROM machines ORDER BY rowid")
            .map_err(failed)?
            .query_map([], |row| {
                Ok(SavedMachine {
                    name: row.get(0)?,
                    target: row.get(1)?,
                })
            })
            .map_err(failed)?
            .collect::<Result<_, _>>()
            .map_err(failed)
    }

    fn save_machine(&self, machine: &SavedMachine) -> Result<(), PortError> {
        locked(&self.connection)
            .execute(
                "INSERT INTO machines (name, target) VALUES (?1, ?2)
                 ON CONFLICT(name) DO UPDATE SET target = excluded.target",
                params![machine.name, machine.target],
            )
            .map(|_| ())
            .map_err(failed)
    }

    fn remove_machine(&self, name: &str) -> Result<(), PortError> {
        locked(&self.connection)
            .execute("DELETE FROM machines WHERE name = ?1", [name])
            .map(|_| ())
            .map_err(failed)
    }

    fn tabs(&self) -> Result<Vec<SavedTab>, PortError> {
        locked(&self.connection)
            .prepare("SELECT machine, id, folder, branch FROM remote_tabs ORDER BY rowid")
            .map_err(failed)?
            .query_map([], |row| {
                Ok(SavedTab {
                    remote: RemoteId {
                        machine: row.get(0)?,
                        id: row.get(1)?,
                    },
                    folder: row.get(2)?,
                    branch: row.get(3)?,
                })
            })
            .map_err(failed)?
            .collect::<Result<_, _>>()
            .map_err(failed)
    }

    fn save_tab(&self, tab: &SavedTab) -> Result<(), PortError> {
        locked(&self.connection)
            .execute(
                "INSERT INTO remote_tabs (machine, id, folder, branch) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(machine, id) DO UPDATE
                 SET folder = excluded.folder, branch = excluded.branch",
                params![tab.remote.machine, tab.remote.id, tab.folder, tab.branch],
            )
            .map(|_| ())
            .map_err(failed)
    }

    fn remove_tab(&self, remote: &RemoteId) -> Result<(), PortError> {
        locked(&self.connection)
            .execute(
                "DELETE FROM remote_tabs WHERE machine = ?1 AND id = ?2",
                params![remote.machine, remote.id],
            )
            .map(|_| ())
            .map_err(failed)
    }
}
