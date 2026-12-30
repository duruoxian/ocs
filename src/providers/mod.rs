//! Adapters for one native SQLite database or one JSONL transcript at a time.
//! Discovery, change detection and indexing belong to the caller.
mod antigravity;
mod claude;
mod codex;
mod jsonl;
mod opencode;
mod sqlite;
#[cfg(test)]
mod tests;

use crate::model::{Session, Tool, Turn};
use anyhow::Result;
use chrono::{DateTime, NaiveDateTime};
use serde_json::Value;
use std::path::Path;

pub use opencode::rename_opencode;

pub trait SessionProvider: Send + Sync {
    fn scan(&self, path: &Path) -> Result<Scan>;
}

pub fn provider(tool: Tool) -> &'static dyn SessionProvider {
    match tool {
        Tool::Oc => &opencode::OpenCode,
        Tool::Cc => &claude::Claude,
        Tool::Cx => &codex::Codex,
        Tool::Ag => &antigravity::Antigravity,
    }
}

#[derive(Debug, Default)]
pub struct Scan {
    pub sessions: Vec<Session>,
    pub warnings: Vec<String>,
    pub schema: String,
    // Only set for JSONL with one unambiguous native identity. A filename
    // fallback is useful for reading old transcripts, never for deletion.
    pub(crate) transcript_id: Option<String>,
}

impl Scan {
    fn new(schema: &str) -> Self {
        Self {
            schema: schema.to_owned(),
            ..Self::default()
        }
    }

    // Corrupt records should not echo transcript text or flood the diagnostics.
    fn warn(&mut self, message: impl Into<String>) {
        const MAX_WARNINGS: usize = 10;
        match self.warnings.len() {
            n if n < MAX_WARNINGS => self.warnings.push(message.into()),
            MAX_WARNINGS => self.warnings.push("Further warnings omitted".into()),
            _ => {}
        }
    }

    fn push(&mut self, mut session: Session) {
        if session.id.trim().is_empty() {
            self.warn("Missing session ID");
            return;
        }
        if session.title.trim().is_empty() {
            session.title = session
                .turns
                .iter()
                .map(|turn| turn.user.trim())
                .find(|s| !s.is_empty())
                .map(|s| {
                    s.lines()
                        .next()
                        .unwrap_or_default()
                        .chars()
                        .take(120)
                        .collect()
                })
                .unwrap_or_else(|| session.id.clone());
        }
        if session.created == 0 {
            session.created = session.turns.first().map_or(0, |t| t.time);
        }
        if session.updated == 0 {
            session.updated = session
                .turns
                .last()
                .map_or(0, |t| t.time)
                .max(session.created);
        }
        if session.model.is_empty() {
            if let Some(turn) = session.turns.iter().rev().find(|t| !t.model.is_empty()) {
                session.model.clone_from(&turn.model);
            }
        }
        self.sessions.push(session);
    }
}

fn timestamp(raw: &str) -> i64 {
    let raw = raw.trim();
    DateTime::parse_from_rfc3339(raw)
        .or_else(|_| DateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S%.f%:z"))
        .map(|dt| dt.timestamp_millis())
        .or_else(|_| {
            NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S%.f")
                .or_else(|_| NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S%.f"))
                .map(|dt| dt.and_utc().timestamp_millis())
        })
        .unwrap_or_default()
}

fn append(target: &mut String, text: &str) {
    if !text.trim().is_empty() {
        if !target.is_empty() {
            target.push_str("\n\n");
        }
        target.push_str(text);
    }
}

#[derive(Default)]
struct Content {
    text: String,
    details: String,
}

impl Content {
    fn read(value: &Value) -> Self {
        let mut content = Self::default();
        content.add(value);
        content
    }

    // Keep visible text in the transcript. Include only short annotations for tool
    // calls and reasoning, never the tool arguments, results or encrypted fields.
    fn add(&mut self, block: &Value) {
        match block {
            Value::String(s) => append(&mut self.text, s),
            Value::Array(parts) => {
                for part in parts {
                    self.add(part);
                }
            }
            Value::Object(_) => match block["type"].as_str().unwrap_or("") {
                "text" | "input_text" | "output_text" | "" => {
                    if let Some(text) = block["text"].as_str() {
                        append(&mut self.text, text);
                    }
                }
                "tool" | "tool_use" | "tool-call" | "function_call" | "custom_tool_call" => {
                    let name = block["name"]
                        .as_str()
                        .or_else(|| block["tool"].as_str())
                        .or_else(|| block["toolName"].as_str())
                        .unwrap_or("?");
                    append(&mut self.details, &format!("Tool: {name}"));
                }
                "thinking" | "redacted_thinking" | "reasoning" => {
                    append(&mut self.details, "Thinking");
                }
                _ => {}
            },
            _ => {}
        }
    }
}

/// A tool loop may emit several assistant messages between two user prompts.
fn record(session: &mut Session, role: &str, content: Content, time: i64, model: &str) {
    match role {
        "user" => {
            session.turns.push(Turn {
                user: content.text,
                details: content.details,
                time,
                model: model.to_owned(),
                ..Turn::default()
            });
        }
        "assistant" => {
            if session.turns.is_empty() {
                session.turns.push(Turn {
                    time,
                    ..Turn::default()
                });
            }
            let turn = session.turns.last_mut().expect("turn was just initialized");
            if !content.text.is_empty() && time > 0 {
                turn.reply_time = time;
            }
            append(&mut turn.assistant, &content.text);
            append(&mut turn.details, &content.details);
            if !model.is_empty() {
                model.clone_into(&mut turn.model);
            }
        }
        _ => return,
    }
    session.msg_count += 1;
}
