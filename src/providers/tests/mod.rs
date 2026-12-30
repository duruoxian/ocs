mod antigravity;
mod jsonl;
mod opencode;

use super::{provider, rename_opencode, Scan};
use crate::model::{Session, Tool};
use rusqlite::Connection;
use std::{fs, path::PathBuf};
use tempfile::{tempdir, TempDir};

/// Keep the WAL writer open so a second connection must see its uncheckpointed rows.
fn database(sql: &str) -> (TempDir, PathBuf, Connection) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fixture.db");
    let db = Connection::open(&path).unwrap();
    db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;")
        .unwrap();
    db.execute_batch(sql).unwrap();
    (dir, path, db)
}

fn transcript(tool: Tool, text: &str) -> Scan {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fixture.jsonl");
    fs::write(&path, text).unwrap();
    provider(tool).scan(&path).unwrap()
}

#[test]
fn providers_do_not_create_missing_sources() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("absent");
    for tool in Tool::ALL {
        assert!(provider(tool).scan(&path).is_err());
    }
    assert!(rename_opencode(
        &Session {
            id: "missing".into(),
            path: path.clone(),
            source_table: "session".into(),
            ..Session::default()
        },
        "new"
    )
    .is_err());
    assert!(!path.exists());
}
