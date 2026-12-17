use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use crate::common::lock::locked;
use rusqlite::{Connection, params};
use uml::{CommitSeries, Comparison, PortError, RangeDiff, Series, Store, WatchRecord};

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS watches (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    folder TEXT NOT NULL,
    mode TEXT NOT NULL,
    onto TEXT,
    old_base TEXT,
    old_tip TEXT,
    new_base TEXT,
    new_tip TEXT,
    a TEXT,
    b TEXT,
    uncommitted INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS watch_commits (
    watch_id INTEGER NOT NULL REFERENCES watches(id),
    position INTEGER NOT NULL,
    commit_id TEXT NOT NULL,
    PRIMARY KEY (watch_id, position)
);";

const WATCH_COLUMNS: &str =
    "id, folder, mode, onto, old_base, old_tip, new_base, new_tip, a, b, uncommitted";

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

const ONLY_UNCOMMITTED: &str = "onlyUncommitted";
const ONLY_UNPUSHED: &str = "onlyUnpushed";
const AGAINST_REBASE: &str = "againstRebase";
const RANGE_DIFF: &str = "rangeDiff";
const AGAINST_BRANCH: &str = "againstBranch";
const COMMITS: &str = "commits";

#[derive(Default)]
struct Columns {
    mode: String,
    onto: Option<String>,
    old_base: Option<String>,
    old_tip: Option<String>,
    new_base: Option<String>,
    new_tip: Option<String>,
    a: Option<String>,
    b: Option<String>,
    uncommitted: bool,
}

fn columns_of(comparison: &Comparison) -> (Columns, Vec<String>) {
    let mode = |name: &str| Columns {
        mode: name.to_string(),
        ..Columns::default()
    };
    match comparison {
        Comparison::OnlyUncommitted => (mode(ONLY_UNCOMMITTED), Vec::new()),
        Comparison::OnlyUnpushed => (mode(ONLY_UNPUSHED), Vec::new()),
        Comparison::AgainstRebase { onto } => (
            Columns {
                onto: onto.clone(),
                ..mode(AGAINST_REBASE)
            },
            Vec::new(),
        ),
        Comparison::RangeDiff(range_diff) => (
            Columns {
                old_base: range_diff.old.as_ref().map(|old| old.base.clone()),
                old_tip: range_diff.old.as_ref().map(|old| old.tip.clone()),
                new_base: Some(range_diff.new.base.clone()),
                new_tip: range_diff.new.tip.clone(),
                ..mode(RANGE_DIFF)
            },
            Vec::new(),
        ),
        Comparison::AgainstBranch { a, b } => (
            Columns {
                a: a.clone(),
                b: Some(b.clone()),
                ..mode(AGAINST_BRANCH)
            },
            Vec::new(),
        ),
        Comparison::Commits { ids, uncommitted } => (
            Columns {
                uncommitted: *uncommitted,
                ..mode(COMMITS)
            },
            ids.clone(),
        ),
    }
}

fn comparison_of(columns: Columns, ids: Vec<String>) -> Result<Comparison, PortError> {
    let missing = |column: &str| {
        PortError(format!(
            "the watch store has a {} watch with no {column}",
            columns.mode
        ))
    };
    Ok(match columns.mode.as_str() {
        ONLY_UNCOMMITTED => Comparison::OnlyUncommitted,
        ONLY_UNPUSHED => Comparison::OnlyUnpushed,
        AGAINST_REBASE => Comparison::AgainstRebase {
            onto: columns.onto.clone(),
        },
        RANGE_DIFF => Comparison::RangeDiff(RangeDiff {
            old: match (&columns.old_base, &columns.old_tip) {
                (Some(base), Some(tip)) => Some(CommitSeries {
                    base: base.clone(),
                    tip: tip.clone(),
                }),
                _ => None,
            },
            new: Series {
                base: columns
                    .new_base
                    .clone()
                    .ok_or_else(|| missing("new_base"))?,
                tip: columns.new_tip.clone(),
            },
        }),
        AGAINST_BRANCH => Comparison::AgainstBranch {
            a: columns.a.clone(),
            b: columns.b.clone().ok_or_else(|| missing("b"))?,
        },
        COMMITS => Comparison::Commits {
            ids,
            uncommitted: columns.uncommitted,
        },
        other => {
            return Err(PortError(format!(
                "the watch store has a watch with the unknown mode {other}"
            )));
        }
    })
}

fn insert_watch(
    connection: &Connection,
    id: Option<i64>,
    folder: &str,
    comparison: &Comparison,
) -> rusqlite::Result<i64> {
    let (columns, ids) = columns_of(comparison);
    connection.execute(
        &format!("INSERT INTO watches ({WATCH_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"),
        params![
            id,
            folder,
            columns.mode,
            columns.onto,
            columns.old_base,
            columns.old_tip,
            columns.new_base,
            columns.new_tip,
            columns.a,
            columns.b,
            columns.uncommitted
        ],
    )?;
    let id = connection.last_insert_rowid();
    insert_commits(connection, id, &ids)?;
    Ok(id)
}

fn insert_commits(connection: &Connection, id: i64, ids: &[String]) -> rusqlite::Result<()> {
    let mut insert = connection
        .prepare("INSERT INTO watch_commits (watch_id, position, commit_id) VALUES (?1, ?2, ?3)")?;
    for (position, commit) in ids.iter().enumerate() {
        insert.execute(params![id, position as i64, commit])?;
    }
    Ok(())
}

fn commits_of(connection: &Connection, id: i64) -> rusqlite::Result<Vec<String>> {
    connection
        .prepare("SELECT commit_id FROM watch_commits WHERE watch_id = ?1 ORDER BY position")?
        .query_map([id], |row| row.get(0))?
        .collect()
}

fn records(connection: &Connection) -> Result<Vec<WatchRecord>, PortError> {
    let rows: Vec<(i64, String, Columns)> = connection
        .prepare(&format!("SELECT {WATCH_COLUMNS} FROM watches ORDER BY id"))
        .map_err(failed)?
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                Columns {
                    mode: row.get(2)?,
                    onto: row.get(3)?,
                    old_base: row.get(4)?,
                    old_tip: row.get(5)?,
                    new_base: row.get(6)?,
                    new_tip: row.get(7)?,
                    a: row.get(8)?,
                    b: row.get(9)?,
                    uncommitted: row.get(10)?,
                },
            ))
        })
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)?;
    rows.into_iter()
        .map(|(id, folder, columns)| {
            Ok(WatchRecord {
                id: id.to_string(),
                folder,
                comparison: comparison_of(columns, commits_of(connection, id).map_err(failed)?)?,
            })
        })
        .collect()
}

fn comparison_in(text: String) -> rusqlite::Result<Comparison> {
    serde_json::from_str(&text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(error))
    })
}

fn comparison_to_columns(connection: &mut Connection) -> rusqlite::Result<()> {
    let transaction = connection.transaction()?;
    transaction.execute_batch("ALTER TABLE watches RENAME TO watches_with_comparison;")?;
    transaction.execute_batch(SCHEMA)?;
    let old: Vec<(i64, String, Comparison)> = transaction
        .prepare("SELECT id, folder, comparison FROM watches_with_comparison ORDER BY id")?
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, comparison_in(row.get(2)?)?))
        })?
        .collect::<Result<_, _>>()?;
    for (id, folder, comparison) in old {
        insert_watch(&transaction, Some(id), &folder, &comparison)?;
    }
    transaction.execute_batch("DROP TABLE watches_with_comparison;")?;
    transaction.commit()
}

impl SqliteStore {
    pub fn open(path: &Path) -> Result<SqliteStore, PortError> {
        let mut connection = Connection::open(path).map_err(failed)?;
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
        if has_column(&connection, "comparison").map_err(failed)? {
            comparison_to_columns(&mut connection).map_err(failed)?;
        }
        connection.execute_batch(SCHEMA).map_err(failed)?;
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
        records(&self.connection())
    }

    fn add(&self, folder: &str, comparison: &Comparison) -> Result<WatchRecord, PortError> {
        let connection = self.connection();
        let existing = records(&connection)?
            .into_iter()
            .find(|record| record.folder == folder && record.comparison == *comparison);
        if let Some(record) = existing {
            return Ok(record);
        }
        let id = insert_watch(&connection, None, folder, comparison).map_err(failed)?;
        Ok(WatchRecord {
            id: id.to_string(),
            folder: folder.to_string(),
            comparison: comparison.clone(),
        })
    }

    fn set_diff(&self, id: &str, comparison: &Comparison) -> Result<(), PortError> {
        let mut connection = self.connection();
        let transaction = connection.transaction().map_err(failed)?;
        let folder: String = transaction
            .query_row("SELECT folder FROM watches WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .map_err(failed)?;
        let id: i64 = id
            .parse()
            .map_err(|_| PortError(format!("no watch has id {id}")))?;
        transaction
            .execute("DELETE FROM watch_commits WHERE watch_id = ?1", [id])
            .map_err(failed)?;
        transaction
            .execute("DELETE FROM watches WHERE id = ?1", [id])
            .map_err(failed)?;
        insert_watch(&transaction, Some(id), &folder, comparison).map_err(failed)?;
        transaction.commit().map_err(failed)
    }

    fn remove(&self, id: &str) -> Result<(), PortError> {
        let mut connection = self.connection();
        let transaction = connection.transaction().map_err(failed)?;
        transaction
            .execute("DELETE FROM watch_commits WHERE watch_id = ?1", params![id])
            .map_err(failed)?;
        transaction
            .execute("DELETE FROM watches WHERE id = ?1", params![id])
            .map_err(failed)?;
        transaction.commit().map_err(failed)
    }
}
