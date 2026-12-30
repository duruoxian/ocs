use anyhow::{Context, Result};
use rusqlite::{types::FromSql, Connection, OpenFlags, Row};
use std::{path::Path, time::Duration};

pub(super) fn open(path: &Path) -> Result<Connection> {
    // A normal read-only connection sees uncheckpointed WAL rows. Opening an
    // immutable database here would hide the newest sessions.
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .context("Cannot open session database read-only")?;
    db.busy_timeout(Duration::from_secs(2))?;
    Ok(db)
}

pub(super) fn has_table(db: &Connection, table: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
        [table],
        |row| row.get(0),
    )?)
}

pub(super) fn has_column(db: &Connection, table: &str, column: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name=?2)",
        [table, column],
        |row| row.get(0),
    )?)
}

/// Missing optional columns and SQL NULL are common across upstream versions.
/// Required IDs and malformed column types must still surface as errors.
pub(super) trait OptionalColumn {
    fn optional<T: FromSql + Default>(&self, column: &str) -> rusqlite::Result<T>;
}

impl OptionalColumn for Row<'_> {
    fn optional<T: FromSql + Default>(&self, column: &str) -> rusqlite::Result<T> {
        match self.get::<_, Option<T>>(column) {
            Ok(v) => Ok(v.unwrap_or_default()),
            Err(rusqlite::Error::InvalidColumnName(_)) => Ok(T::default()),
            Err(err) => Err(err),
        }
    }
}
