use crate::model::{Meta, Session};
use anyhow::Result;
use rusqlite::{params, Connection};
use std::{collections::HashMap, path::Path};

pub struct Metadata(Connection);

impl Metadata {
    pub fn open(path: &Path) -> Result<Self> {
        let db = super::open(path)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS session_meta(
            session_key TEXT PRIMARY KEY, custom_title TEXT NOT NULL, pinned INTEGER NOT NULL,
            tags TEXT NOT NULL, note TEXT NOT NULL, updated_at INTEGER NOT NULL
        )",
        )?;
        Ok(Self(db))
    }

    pub fn save(&self, key: &str, m: &Meta) -> Result<()> {
        self.0.execute("INSERT INTO session_meta VALUES (?1,?2,?3,?4,?5,unixepoch())
            ON CONFLICT(session_key) DO UPDATE SET custom_title=excluded.custom_title,
            pinned=excluded.pinned,tags=excluded.tags,note=excluded.note,updated_at=excluded.updated_at",
            params![key,m.custom_title,m.pinned,serde_json::to_string(&m.tags)?,m.note])?;
        Ok(())
    }

    pub fn apply(&self, rows: &mut [Session]) -> Result<()> {
        let mut stmt = self
            .0
            .prepare("SELECT session_key,custom_title,pinned,tags,note FROM session_meta")?;
        let mut cursor = stmt.query([])?;
        let mut all = HashMap::new();
        while let Some(row) = cursor.next()? {
            all.insert(
                row.get::<_, String>(0)?,
                Meta {
                    custom_title: row.get(1)?,
                    pinned: row.get(2)?,
                    tags: serde_json::from_str(&row.get::<_, String>(3)?)?,
                    note: row.get(4)?,
                },
            );
        }
        for s in rows {
            if let Some(m) = all.remove(&s.key()) {
                if !m.custom_title.is_empty() {
                    s.title.clone_from(&m.custom_title);
                }
                s.meta = m;
            }
        }
        Ok(())
    }
}
