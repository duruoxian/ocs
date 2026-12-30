use super::{
    record,
    sqlite::{has_column, has_table, open, OptionalColumn},
    Content, Scan, SessionProvider,
};
use crate::model::{Session, Tool, Usage};
use anyhow::{bail, ensure, Context, Result};
use rusqlite::{Connection, OpenFlags, Row};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path, time::Duration};

pub(super) struct OpenCode;

type Sessions = BTreeMap<String, Session>;

impl SessionProvider for OpenCode {
    fn scan(&self, path: &Path) -> Result<Scan> {
        let mut db = open(path)?;
        let tx = db.transaction()?;
        let v1 = has_table(&tx, "session")?;
        let v2 = has_table(&tx, "session_v2")?;
        let mut scan = Scan::new(match (v2, v1) {
            (true, true) => "v2 (session_v2) + v1 (session)",
            (true, false) => "v2 (session_v2)",
            (false, true) => "v1 (session)",
            _ => bail!("Unknown OpenCode schema: missing session_v2 and session"),
        });

        // One snapshot for both versions. A migrated ID shadows its legacy copy
        // even when the v2 row is now archived or a child.
        let mut sessions = Sessions::new();
        if v2 {
            load_sessions(&tx, "session_v2", path, &mut sessions, &mut scan)
                .context("OpenCode v2 session_v2")?;
            if has_table(&tx, "session_message")? {
                load_v2(&tx, &mut sessions, &mut scan).context("OpenCode v2 session_message")?;
            } else {
                scan.warn("OpenCode v2: missing session_message, only summaries available");
            }
        }
        if v1 {
            // Incomplete legacy migrations must not hide a healthy v2 database.
            if let Err(error) = load_legacy(&tx, path, &mut sessions, &mut scan) {
                if !v2 {
                    return Err(error);
                }
                scan.warn(format!("Cannot read OpenCode v1 history: {error:#}"));
            }
        }
        for session in sessions.into_values() {
            scan.push(session);
        }
        Ok(scan)
    }
}

fn load_legacy(
    db: &Connection,
    path: &Path,
    sessions: &mut Sessions,
    scan: &mut Scan,
) -> Result<()> {
    let count = sessions.len();
    load_sessions(db, "session", path, sessions, scan).context("OpenCode v1 session")?;
    if sessions.len() > count {
        if has_table(db, "message")? && has_table(db, "part")? {
            load_v1(db, sessions, scan).context("OpenCode v1 message/part")?;
        } else {
            scan.warn("OpenCode v1: missing message or part, only summaries available");
        }
    }
    Ok(())
}

fn load_sessions(
    db: &Connection,
    table: &'static str,
    path: &Path,
    sessions: &mut Sessions,
    scan: &mut Scan,
) -> Result<()> {
    let project = has_table(db, "project")? && has_column(db, table, "project_id")?;
    let mut sql = if project {
        let name = if has_column(db, "project", "name")? {
            "p.name"
        } else {
            "NULL"
        };
        let worktree = if has_column(db, "project", "worktree")? {
            "p.worktree"
        } else {
            "NULL"
        };
        format!(
            "SELECT s.*, {name} AS project_name, {worktree} AS worktree
                 FROM {table} s LEFT JOIN project p ON p.id=s.project_id"
        )
    } else {
        format!("SELECT s.* FROM {table} s")
    };
    if table == "session" && has_table(db, "session_v2")? {
        sql.push_str(" WHERE NOT EXISTS (SELECT 1 FROM session_v2 v WHERE v.id=s.id)");
    }
    let mut stmt = db.prepare(&sql)?;
    ensure!(stmt.column_index("id").is_ok(), "{table} is missing id");
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let id: String = row.get("id")?;
        if !row.optional::<String>("parent_id")?.is_empty()
            || row.optional::<i64>("time_archived")? != 0
        {
            continue;
        }
        let mut title: String = row.optional("title")?;
        if matches!(
            title.trim().to_lowercase().as_str(),
            "new session" | "new chat" | "新会话"
        ) {
            title.clear();
        }
        let model: String = row.optional("model")?;
        let mut session = Session {
            tool: Tool::Oc,
            id: id.clone(),
            title,
            directory: row.optional("directory")?,
            source_table: table.to_owned(),
            path: path.to_owned(),
            model: if model.trim_start().starts_with('{') {
                match serde_json::from_str::<Value>(&model) {
                    Ok(json) => model_name(&json),
                    Err(_) => {
                        scan.warn(format!("{table}: invalid model JSON"));
                        String::new()
                    }
                }
            } else {
                model
            },
            agent: row.optional("agent")?,
            created: row.optional("time_created")?,
            updated: row.optional("time_updated")?,
            additions: row.optional("summary_additions")?,
            deletions: row.optional("summary_deletions")?,
            files: row.optional("summary_files")?,
            usage: Usage {
                input: row.optional("tokens_input")?,
                output: row.optional("tokens_output")?,
                reasoning: row.optional("tokens_reasoning")?,
                cache_read: row.optional("tokens_cache_read")?,
                cache_write: row.optional("tokens_cache_write")?,
                cost: row.optional("cost")?,
            },
            ..Session::default()
        };
        if project {
            session.project_name = row.optional("project_name")?;
            session.worktree = row.optional("worktree")?;
        }
        sessions.insert(id, session);
    }
    Ok(())
}

fn model_name(value: &Value) -> String {
    if let Some(raw) = value.as_str() {
        return raw.to_owned();
    }
    let id = value["modelID"]
        .as_str()
        .or_else(|| value["id"].as_str())
        .unwrap_or_default();
    match value["providerID"].as_str() {
        Some(provider) if !provider.is_empty() && !id.is_empty() => format!("{provider}/{id}"),
        _ => id.to_owned(),
    }
}

fn read_json(row: &Row<'_>, column: &str, source: &str, scan: &mut Scan) -> Result<Option<Value>> {
    let Some(raw): Option<String> = row.get(column)? else {
        if column != "part_data" {
            scan.warn(format!("OpenCode {source}: missing JSON data"));
        }
        return Ok(None);
    };
    match serde_json::from_str::<Value>(&raw) {
        Ok(value) if value.is_object() => Ok(Some(value)),
        Ok(_) => {
            scan.warn(format!("OpenCode {source}: expected a JSON object"));
            Ok(None)
        }
        Err(_) => {
            scan.warn(format!("OpenCode {source}: invalid JSON"));
            Ok(None)
        }
    }
}

fn load_v2(db: &Connection, sessions: &mut Sessions, scan: &mut Scan) -> Result<()> {
    let mut stmt = db.prepare(
        "SELECT * FROM session_message WHERE type IN ('user','assistant','model-switched')
         ORDER BY session_id,seq",
    )?;
    stmt.column_index("data")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let key: String = row.get("session_id")?;
        let Some(session) = sessions.get_mut(&key) else {
            continue;
        };
        let Some(data) = read_json(row, "data", "session_message", scan)? else {
            continue;
        };
        let role: String = row.get("type")?;
        let model = model_name(&data["model"]);
        if role == "model-switched" {
            if !model.is_empty() {
                session.model = model;
            }
            continue;
        }
        if session.agent.is_empty() {
            session.agent = data["agent"].as_str().unwrap_or_default().to_owned();
        }
        let content = if role == "user" && data["text"].is_string() {
            Content::read(&data["text"])
        } else {
            if data["content"].is_null() && data["files"].is_null() && data["error"].is_null() {
                scan.warn("OpenCode session_message: missing text/content");
            }
            Content::read(&data["content"])
        };
        let time = row.optional("time_created")?;
        record(session, &role, content, time, &model);
    }
    Ok(())
}

struct LegacyMessage {
    id: String,
    role: String,
    model: String,
    time: i64,
    content: Content,
}

impl LegacyMessage {
    fn finish(self, session: &mut Session) {
        record(session, &self.role, self.content, self.time, &self.model);
    }
}

fn load_v1(db: &Connection, sessions: &mut Sessions, scan: &mut Scan) -> Result<()> {
    // Group by the message ID, not the part ID. A user message with no text
    // (e.g. only a file) must still start its own turn.
    let mut stmt = db.prepare(
        "SELECT m.id, m.session_id, m.time_created, m.data, p.data AS part_data
         FROM message m LEFT JOIN part p ON p.message_id=m.id
         ORDER BY m.session_id, m.time_created, m.id, p.id",
    )?;
    let mut rows = stmt.query([])?;
    let mut current: Option<(String, LegacyMessage)> = None;
    while let Some(row) = rows.next()? {
        let key: String = row.get("session_id")?;
        if !sessions
            .get(&key)
            .is_some_and(|s| s.source_table == "session")
        {
            continue;
        }
        let id: String = row.get("id")?;
        if !matches!(&current, Some((sid, msg)) if sid == &key && msg.id == id) {
            if let Some((sid, msg)) = current.take() {
                msg.finish(sessions.get_mut(&sid).expect("previous session"));
            }
            let Some(data) = read_json(row, "data", "message", scan)? else {
                continue;
            };
            let model = if data["model"].is_null() && data["modelID"].is_string() {
                model_name(&data)
            } else {
                model_name(&data["model"])
            };
            current = Some((
                key,
                LegacyMessage {
                    id,
                    role: data["role"].as_str().unwrap_or_default().to_owned(),
                    model,
                    time: row.optional("time_created")?,
                    content: Content::default(),
                },
            ));
        }
        if let Some(part) = read_json(row, "part_data", "part", scan)? {
            if let Some((_, msg)) = &mut current {
                msg.content.add(&part);
            }
        }
    }
    if let Some((sid, msg)) = current {
        msg.finish(sessions.get_mut(&sid).expect("last session"));
    }
    Ok(())
}

/// Update exactly one existing row. Never create a missing database or fall
/// back to a different table when the source has changed since indexing.
pub fn rename_opencode(session: &Session, title: &str) -> Result<()> {
    ensure!(
        session.tool == Tool::Oc,
        "Native rename requires an OpenCode session"
    );
    ensure!(
        !session.id.trim().is_empty() && !title.trim().is_empty(),
        "Missing session ID or title"
    );
    let sql = match session.source_table.as_str() {
        "session_v2" => "UPDATE session_v2 SET title=?1 WHERE id=?2",
        "session" => "UPDATE session SET title=?1 WHERE id=?2",
        _ => bail!("Unknown OpenCode session table"),
    };
    let mut db = Connection::open_with_flags(&session.path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.busy_timeout(Duration::from_secs(2))?;
    let tx = db.transaction()?;
    if session.source_table == "session" && has_table(&tx, "session_v2")? {
        let migrated: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM session_v2 WHERE id=?1)",
            [&session.id],
            |row| row.get(0),
        )?;
        ensure!(
            !migrated,
            "OpenCode session has migrated, refresh before renaming"
        );
    }
    let changed = tx.execute(sql, [title, &session.id])?;
    ensure!(
        changed == 1,
        "Expected to rename one OpenCode session, found {changed}"
    );
    tx.commit()?;
    Ok(())
}
