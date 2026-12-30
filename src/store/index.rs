use super::meta::Metadata;
use crate::{
    config::Config,
    grouping,
    model::{Session, Tool, Turn},
    providers::{provider, Scan},
};
use anyhow::{Context, Result};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, Transaction};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

// Keep text in one place. Cascading deletes and the FTS triggers are in the
// same transaction, so readers never see hits for an old version of a turn.
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS sources(
 id INTEGER PRIMARY KEY, tool TEXT NOT NULL, path TEXT NOT NULL, stamp TEXT NOT NULL,
 schema_name TEXT NOT NULL, warnings TEXT NOT NULL, UNIQUE(tool,path));
CREATE TABLE IF NOT EXISTS sessions(
 session_key TEXT PRIMARY KEY, source_id INTEGER NOT NULL REFERENCES sources ON DELETE CASCADE,
 updated_ms INTEGER NOT NULL, summary TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS by_source ON sessions(source_id);
CREATE TABLE IF NOT EXISTS turns(
 id INTEGER PRIMARY KEY, session_key TEXT NOT NULL REFERENCES sessions ON DELETE CASCADE,
 turn_idx INTEGER NOT NULL, user_text TEXT NOT NULL, assistant_text TEXT NOT NULL,
 details TEXT NOT NULL, model TEXT NOT NULL, time_ms INTEGER NOT NULL,
 reply_ms INTEGER NOT NULL DEFAULT 0, UNIQUE(session_key,turn_idx));
CREATE VIRTUAL TABLE IF NOT EXISTS turns_fts USING fts5(user_text, assistant_text,
 content='turns',content_rowid='id',tokenize='trigram');
CREATE TRIGGER IF NOT EXISTS turns_insert AFTER INSERT ON turns BEGIN
 INSERT INTO turns_fts(rowid,user_text,assistant_text) VALUES(new.id,new.user_text,new.assistant_text);
END;
CREATE TRIGGER IF NOT EXISTS turns_delete AFTER DELETE ON turns BEGIN
 INSERT INTO turns_fts(turns_fts,rowid,user_text,assistant_text) VALUES('delete',old.id,old.user_text,old.assistant_text);
END;";

#[derive(Debug, Default)]
pub struct Report {
    pub schema: String,
    pub files: usize,
    pub scanned: usize,
    pub wal: bool,
    pub warnings: Vec<String>,
}

pub struct Index {
    db: Connection,
    pub meta: Metadata,
}

fn file_stamp(path: &Path) -> Result<String> {
    let stat = fs::metadata(path)?;
    let time = stat
        .modified()?
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Ok(format!("{}:{}", stat.len(), time.as_nanos()))
}

fn wal_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push("-wal");
    name.into()
}

fn stamp(tool: Tool, path: &Path) -> Result<String> {
    let mut result = file_stamp(path)?;
    if matches!(tool, Tool::Oc | Tool::Ag) {
        let wal = wal_path(path);
        if wal.try_exists()? {
            result.push_str(&format!("/{}", file_stamp(&wal)?));
        }
        // On Windows an open WAL may keep its last-write time until close.
        // data_version values from different connections are not comparable.
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let tables: &[(&str, &str)] = if tool == Tool::Oc {
            &[
                ("session_v2", "time_updated"),
                ("session", "time_updated"),
                ("session_message", "time_updated"),
            ]
        } else {
            &[("conversation_summaries", "last_modified_time")]
        };
        for &(table, column) in tables {
            if db.table_exists(None, table)? && db.column_exists(None, table, column)? {
                let sql = format!("SELECT count(*),cast(max({column}) AS TEXT) FROM {table}");
                let (n, t) = db.query_row(&sql, [], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?))
                })?;
                result.push_str(&format!("/{table}:{n}:{}", t.unwrap_or_default()));
            }
        }
    }
    Ok(result)
}

impl Index {
    pub fn open(path: &Path, meta: &Path) -> Result<Self> {
        let mut db = super::open(path)?;
        db.execute_batch(SCHEMA)
            .context("Creating ocs FTS5 index")?;
        if !db.column_exists(None, "turns", "reply_ms")? {
            let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            if !tx.column_exists(None, "turns", "reply_ms")? {
                // Re-read unchanged sources once to populate previously discarded timestamps.
                tx.execute_batch(
                    "ALTER TABLE turns ADD COLUMN reply_ms INTEGER NOT NULL DEFAULT 0;
                                  UPDATE sources SET stamp='';",
                )?;
            }
            tx.commit()?;
        }
        Ok(Self {
            db,
            meta: Metadata::open(meta)?,
        })
    }

    pub fn sync(&mut self, cfg: &Config, tool: Tool) -> Result<Report> {
        let root = cfg.source(tool);
        let mut report = Report::default();
        let paths = if !root.try_exists()? {
            report.schema = "missing".into();
            vec![]
        } else if matches!(tool, Tool::Cc | Tool::Cx) {
            grouping::jsonl_files(&root, tool == Tool::Cc)?
        } else {
            report.wal = fs::metadata(wal_path(&root)).is_ok_and(|s| s.len() > 0);
            vec![root]
        };
        report.files = paths.len();
        let mut cached = HashMap::new();
        {
            let mut stmt = self
                .db
                .prepare("SELECT path,stamp,schema_name,warnings FROM sources WHERE tool=?1")?;
            let mut cursor = stmt.query([tool.id()])?;
            while let Some(row) = cursor.next()? {
                cached.insert(
                    row.get::<_, String>(0)?,
                    (
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        serde_json::from_str::<Vec<String>>(&row.get::<_, String>(3)?)?,
                    ),
                );
            }
        }
        let mut schemas = HashSet::new();
        let mut stale = Vec::new();
        for path in paths {
            let name = path.to_str().context("Non-UTF8 session path")?.to_owned();
            let prior = cached.remove(&name);
            let result = (|| -> Result<_> {
                let version = stamp(tool, &path)?;
                if let Some((old, schema, warnings)) = prior {
                    if old == version {
                        return Ok((schema, warnings));
                    }
                }
                let mut scan = provider(tool).scan(&path)?;
                let tx = self.db.transaction()?;
                Self::replace(&tx, tool, &path, &version, &mut scan)?;
                tx.commit()?;
                report.scanned += 1;
                Ok((scan.schema, scan.warnings))
            })();
            match result {
                Ok((schema, warnings)) => {
                    schemas.insert(schema);
                    report.warnings.extend(
                        warnings
                            .into_iter()
                            .map(|w| format!("{}: {w}", path.display())),
                    );
                }
                Err(e) => {
                    report.warnings.push(format!("{}: {e:#}", path.display()));
                    stale.push(name);
                }
            }
        }
        // An unreadable/removed source must not remain searchable, especially
        // when the configured data directory changes between invocations.
        stale.extend(cached.into_keys());
        if !stale.is_empty() {
            let tx = self.db.transaction()?;
            for name in stale {
                tx.execute(
                    "DELETE FROM sources WHERE tool=?1 AND path=?2",
                    params![tool.id(), name],
                )?;
            }
            tx.commit()?;
        }
        if report.schema.is_empty() {
            let mut list: Vec<_> = schemas.into_iter().collect();
            list.sort();
            report.schema = if list.is_empty() {
                "empty or unreadable".into()
            } else {
                list.join(", ")
            };
        }
        Ok(report)
    }

    fn replace(
        tx: &Transaction<'_>,
        tool: Tool,
        path: &Path,
        version: &str,
        scan: &mut Scan,
    ) -> Result<()> {
        let id: i64 = tx.query_row(
            "INSERT INTO sources(tool,path,stamp,schema_name,warnings) VALUES(?1,?2,?3,?4,?5)
             ON CONFLICT(tool,path) DO UPDATE SET stamp=excluded.stamp,
                 schema_name=excluded.schema_name, warnings=excluded.warnings
             RETURNING id",
            params![
                tool.id(),
                path.to_str(),
                version,
                scan.schema,
                serde_json::to_string(&scan.warnings)?
            ],
            |r| r.get(0),
        )?;
        let mut old = tx
            .prepare("SELECT session_key FROM sessions WHERE source_id=?1")?
            .query_map([id], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<HashSet<_>>>()?;
        let mut add = tx.prepare(
            "INSERT INTO turns(session_key,turn_idx,user_text,assistant_text,details,model,time_ms,reply_ms)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        )?;
        let mut upsert = tx.prepare(
            "INSERT INTO sessions(session_key,source_id,updated_ms,summary) VALUES(?1,?2,?3,?4)
             ON CONFLICT(session_key) DO UPDATE SET source_id=excluded.source_id,
                 updated_ms=excluded.updated_ms, summary=excluded.summary",
        )?;
        let mut existing = tx.prepare(
            "SELECT user_text,assistant_text,details,model,time_ms,reply_ms
             FROM turns WHERE session_key=?1 ORDER BY turn_idx",
        )?;
        let mut truncate = tx.prepare("DELETE FROM turns WHERE session_key=?1 AND turn_idx>=?2")?;
        for s in &mut scan.sessions {
            let key = s.key();
            old.remove(&key);
            let turns = std::mem::take(&mut s.turns);
            s.path = path.to_owned();
            let summary = serde_json::to_string(s)?;
            upsert.execute(params![key, id, s.updated, summary])?;
            // Preserve the common prefix: appending a message should only
            // index new or edited turns, even for a large SQLite source.
            let mut rows = existing.query([&key])?;
            let mut same = 0;
            while let Some(r) = rows.next()? {
                let Some(t) = turns.get(same) else {
                    break;
                };
                if r.get_ref(0)?.as_str()? != t.user
                    || r.get_ref(1)?.as_str()? != t.assistant
                    || r.get_ref(2)?.as_str()? != t.details
                    || r.get_ref(3)?.as_str()? != t.model
                    || r.get::<_, i64>(4)? != t.time
                    || r.get::<_, i64>(5)? != t.reply_time
                {
                    break;
                }
                same += 1;
            }
            drop(rows);
            truncate.execute(params![key, same])?;
            for (idx, t) in turns.iter().enumerate().skip(same) {
                add.execute(params![
                    key,
                    idx,
                    t.user,
                    t.assistant,
                    t.details,
                    t.model,
                    t.time,
                    t.reply_time
                ])?;
            }
        }
        for key in old {
            tx.execute("DELETE FROM sessions WHERE session_key=?1", [key])?;
        }
        Ok(())
    }

    pub fn summaries(&self, tools: &[Tool]) -> Result<Vec<Session>> {
        let mut stmt = self.db.prepare(
            "SELECT summary FROM sessions JOIN sources ON sources.id=sessions.source_id
             WHERE tool=?1 ORDER BY updated_ms DESC",
        )?;
        let mut result = vec![];
        for tool in tools {
            let mut rows = stmt.query([tool.id()])?;
            while let Some(row) = rows.next()? {
                result.push(serde_json::from_str(row.get_ref(0)?.as_str()?)?);
            }
        }
        self.meta.apply(&mut result)?;
        result.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.id.cmp(&b.id)));
        Ok(result)
    }

    pub fn turns(&self, key: &str) -> Result<Vec<Turn>> {
        let mut stmt = self.db.prepare_cached(
            "SELECT user_text,assistant_text,details,model,time_ms,reply_ms FROM turns
             WHERE session_key=?1 ORDER BY turn_idx",
        )?;
        let rows = stmt.query_map([key], |r| {
            Ok(Turn {
                user: r.get(0)?,
                assistant: r.get(1)?,
                details: r.get(2)?,
                model: r.get(3)?,
                time: r.get(4)?,
                reply_time: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn matches(
        &self,
        text: &str,
        short_query_keys: impl Iterator<Item = String>,
    ) -> Result<HashMap<String, usize>> {
        if text.is_empty() {
            return Ok(HashMap::new());
        }
        // Short queries cannot produce a trigram. Use the (session_key, turn_idx)
        // index to skip filtered sessions and stop at each first matching turn.
        if text.chars().count() < 3 {
            let mut stmt = self.db.prepare_cached(
                "SELECT turn_idx FROM turns WHERE session_key=?1
                 AND (instr(lower(user_text),?2)>0 OR instr(lower(assistant_text),?2)>0)
                 ORDER BY turn_idx LIMIT 1",
            )?;
            let folded = text.to_ascii_lowercase();
            let mut hits = HashMap::new();
            for key in short_query_keys {
                if let Some(turn) = stmt.query_row([&key, &folded], |r| r.get(0)).optional()? {
                    hits.insert(key, turn);
                }
            }
            return Ok(hits);
        }
        let arg = format!("\"{}\"", text.replace('"', "\"\""));
        let mut stmt = self.db.prepare_cached(
            "SELECT session_key,min(turn_idx) FROM turns_fts JOIN turns ON turns.id=turns_fts.rowid
             WHERE turns_fts MATCH ?1 GROUP BY session_key",
        )?;
        let rows = stmt.query_map([arg], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn invalidate(&self, path: &Path) -> Result<()> {
        self.db
            .execute("UPDATE sources SET stamp='' WHERE path=?1", [path.to_str()])?;
        Ok(())
    }
}
