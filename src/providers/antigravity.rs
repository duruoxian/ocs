use super::{
    record,
    sqlite::{has_column, has_table, open, OptionalColumn},
    timestamp, Content, Scan, SessionProvider,
};
use crate::model::{Session, Tool};
use anyhow::{ensure, Context, Result};
use percent_encoding::percent_decode_str;
use rusqlite::Connection;
use std::{collections::BTreeMap, path::Path};

pub(super) struct Antigravity;

struct Summary {
    session: Session,
    preview: String,
    archived: bool,
    active: bool,
}

impl SessionProvider for Antigravity {
    fn scan(&self, path: &Path) -> Result<Scan> {
        let mut db = open(path)?;
        let tx = db.transaction()?;
        ensure!(
            has_table(&tx, "conversation_summaries")?,
            "Missing Antigravity conversation_summaries"
        );
        let mut scan = Scan::new("conversation_summaries");
        let mut summaries = BTreeMap::new();
        let mut stmt = tx.prepare("SELECT * FROM conversation_summaries")?;
        stmt.column_index("conversation_id")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            if !row.optional::<String>("parent_conversation_id")?.is_empty()
                || row.optional::<i64>("nesting_depth")? > 0
            {
                continue;
            }
            let id: String = row.get("conversation_id")?;
            let uris: String = row.optional("workspace_uris")?;
            let workspaces = parse_workspaces(&uris, &mut scan);
            let raw_time: String = row.optional("last_modified_time")?;
            let updated = timestamp(&raw_time);
            if !raw_time.is_empty() && updated == 0 {
                scan.warn("Invalid Antigravity last_modified_time");
            }
            let session = Session {
                tool: Tool::Ag,
                id: id.clone(),
                source_table: "conversation_summaries".to_owned(),
                path: path.to_owned(),
                title: row.optional("title")?,
                directory: workspaces.first().cloned().unwrap_or_default(),
                workspaces,
                agent: row.optional("agent_name")?,
                updated,
                ..Session::default()
            };
            summaries.insert(
                id,
                Summary {
                    session,
                    preview: row.optional("preview")?,
                    archived: false,
                    active: false,
                },
            );
        }
        if has_table(&tx, "conversations_fts")? {
            scan.schema.push_str(" + conversations_fts");
            read_chunks(&tx, &mut summaries, &mut scan).context("Antigravity conversations_fts")?;
        } else {
            scan.warn("Missing conversations_fts, only Antigravity summaries available");
        }
        for mut summary in summaries.into_values() {
            if summary.archived && !summary.active {
                continue;
            }
            if summary.session.turns.is_empty() && !summary.preview.trim().is_empty() {
                record(
                    &mut summary.session,
                    "user",
                    Content {
                        text: summary.preview,
                        ..Content::default()
                    },
                    0,
                    "",
                );
            }
            scan.push(summary.session);
        }
        Ok(scan)
    }
}

fn parse_workspaces(raw: &str, scan: &mut Scan) -> Vec<String> {
    if raw.trim().is_empty() || raw == "null" {
        return Vec::new();
    }
    let Ok(uris) = serde_json::from_str::<Vec<String>>(raw) else {
        scan.warn("Invalid Antigravity workspace_uris");
        return Vec::new();
    };
    let mut workspaces = Vec::new();
    for uri in uris {
        let Some(raw) = uri.strip_prefix("file://") else {
            continue;
        };
        let Ok(decoded) = percent_decode_str(raw).decode_utf8() else {
            scan.warn("Invalid UTF-8 in Antigravity workspace URI");
            continue;
        };
        let path = decoded
            .strip_prefix("localhost")
            .filter(|s| s.starts_with('/'))
            .unwrap_or(&decoded);
        let drive = path.strip_prefix('/').unwrap_or(path);
        let path = if drive
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
            && drive.as_bytes().get(1) == Some(&b':')
        {
            let mut normalized = drive.to_owned();
            normalized[..1].make_ascii_uppercase();
            normalized
        } else if path.starts_with('/') {
            path.to_owned()
        } else if !path.is_empty() {
            format!("//{path}")
        } else {
            continue;
        };
        if !path.contains('\0') && !workspaces.contains(&path) {
            workspaces.push(path);
        }
    }
    workspaces
}

fn read_chunks(
    db: &Connection,
    summaries: &mut BTreeMap<String, Summary>,
    scan: &mut Scan,
) -> Result<()> {
    let has = |name| has_column(db, "conversations_fts", name);
    let archived = if has("archived")? {
        "(CAST(archived AS INTEGER) != 0 OR lower(archived) = 'true')"
    } else {
        "0"
    };
    // Some versions store JSON offsets as SQLite blobs, others omit them.
    let offsets = if has("user_step_byte_offsets")? && has("agent_step_byte_offsets")? {
        "CAST(user_step_byte_offsets AS TEXT), CAST(agent_step_byte_offsets AS TEXT)"
    } else {
        "NULL, NULL"
    };
    let order = if has("chunk_index")? {
        "ORDER BY CAST(chunk_index AS INTEGER)"
    } else {
        ""
    };
    let mut stmt = db.prepare(&format!(
        "SELECT conversation_id, {archived}, user_body, agent_body, {offsets}
         FROM conversations_fts {order}"
    ))?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let Some(summary) = summaries.get_mut(&id) else {
            continue;
        };
        if row.get::<_, Option<i64>>(1)?.unwrap_or_default() != 0 {
            summary.archived = true;
            continue;
        }
        summary.active = true;
        let user: String = row.get::<_, Option<String>>(2)?.unwrap_or_default();
        let agent: String = row.get::<_, Option<String>>(3)?.unwrap_or_default();
        let user_offsets: Option<String> = row.get(4)?;
        let agent_offsets: Option<String> = row.get(5)?;
        let mut steps = Vec::new();
        if !split_steps(&mut steps, "user", &user, user_offsets.as_deref())
            || !split_steps(&mut steps, "assistant", &agent, agent_offsets.as_deref())
        {
            if user_offsets.as_deref().is_some_and(|s| !s.is_empty())
                || agent_offsets.as_deref().is_some_and(|s| !s.is_empty())
            {
                scan.warn("Invalid Antigravity step offsets, using full chunk");
            }
            steps.clear();
            steps.push((0, "user", user.as_str()));
            steps.push((1, "assistant", agent.as_str()));
        }
        steps.sort_by_key(|s| s.0);
        for (_, role, text) in steps {
            if !text.trim().is_empty() {
                record(
                    &mut summary.session,
                    role,
                    Content {
                        text: text.trim_end().to_owned(),
                        ..Content::default()
                    },
                    0,
                    "",
                );
            }
        }
    }
    Ok(())
}

// Each entry is [step number, byte offset within this role's UTF-8 body].
// A chunk can contain many interleaved user and assistant messages.
fn split_steps<'a>(
    out: &mut Vec<(usize, &'static str, &'a str)>,
    role: &'static str,
    body: &'a str,
    raw: Option<&str>,
) -> bool {
    if body.is_empty() {
        return true;
    }
    let Ok(offsets) = serde_json::from_str::<Vec<(usize, usize)>>(raw.unwrap_or_default()) else {
        return false;
    };
    if !matches!(offsets.first(), Some((_, 0))) {
        return false;
    }
    for (i, &(step, start)) in offsets.iter().enumerate() {
        let end = offsets.get(i + 1).map_or(body.len(), |next| next.1);
        let Some(text) = body.get(start..end) else {
            return false;
        };
        out.push((step, role, text));
    }
    true
}
