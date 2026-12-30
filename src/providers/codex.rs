use super::{jsonl, record, Content, Scan, SessionProvider};
use crate::model::{Tool, Usage};
use anyhow::Result;
use serde_json::Value;
use std::path::Path;

pub(super) struct Codex;

impl SessionProvider for Codex {
    fn scan(&self, path: &Path) -> Result<Scan> {
        let mut scan = Scan::new("Codex JSONL");
        let mut session = jsonl::session(Tool::Cx, path);
        let mut subagent = false;
        let mut last_message = None;
        jsonl::read(Tool::Cx, path, &mut scan, |value, time| {
            if subagent {
                return;
            }
            let payload = &value["payload"];
            let kind = payload["type"].as_str().unwrap_or_default();
            jsonl::observe_time(&mut session, time);
            let (role, content, from_event) = match value["type"].as_str().unwrap_or_default() {
                "session_meta" => {
                    session.id = payload["id"].as_str().unwrap_or_default().to_owned();
                    session.directory = payload["cwd"].as_str().unwrap_or_default().to_owned();
                    subagent =
                        !payload["source"]["subagent"].is_null() || payload["source"] == "subagent";
                    return;
                }
                "turn_context" => {
                    if let Some(model) = payload["model"].as_str().filter(|s| !s.is_empty()) {
                        model.clone_into(&mut session.model);
                        if let Some(turn) = session.turns.last_mut() {
                            if turn.model.is_empty() {
                                model.clone_into(&mut turn.model);
                            }
                        }
                    }
                    if session.directory.is_empty() {
                        session.directory = payload["cwd"].as_str().unwrap_or_default().to_owned();
                    }
                    return;
                }
                "response_item" if kind == "message" => {
                    let role = payload["role"].as_str().unwrap_or_default();
                    if !matches!(role, "user" | "assistant") {
                        return;
                    }
                    (role, message_content(role, &payload["content"]), false)
                }
                "response_item"
                    if matches!(kind, "function_call" | "custom_tool_call" | "reasoning") =>
                {
                    if let Some(turn) = session.turns.last_mut() {
                        super::append(&mut turn.details, &Content::read(payload).details);
                    }
                    return;
                }
                "event_msg" if kind == "token_count" => {
                    update_usage(&mut session.usage, &payload["info"]["total_token_usage"]);
                    return;
                }
                "event_msg" if matches!(kind, "user_message" | "agent_message") => {
                    let role = if kind == "user_message" {
                        "user"
                    } else {
                        "assistant"
                    };
                    (role, Content::read(&payload["message"]), true)
                }
                _ => return,
            };
            if content.text.is_empty() || (role == "user" && is_context(&content.text)) {
                return;
            }
            // The same message can be logged as both response_item and
            // event_msg, in either order. Preserve repeated user turns.
            let user = role == "user";
            if last_message == Some((user, !from_event, content.text.len()))
                && session.turns.last().is_some_and(|turn| {
                    if user {
                        turn.user == content.text
                    } else {
                        turn.assistant.ends_with(&content.text)
                    }
                })
            {
                last_message = None;
                return;
            }
            last_message = Some((user, from_event, content.text.len()));
            let model = session.model.clone();
            record(&mut session, role, content, time, &model);
        })?;
        if !subagent {
            jsonl::finish(&mut scan, session);
        }
        Ok(scan)
    }
}

fn message_content(role: &str, raw: &Value) -> Content {
    // A single user envelope can contain both injected context and a prompt.
    if let ("user", Some(parts)) = (role, raw.as_array()) {
        let mut result = Content::default();
        for part in parts {
            if !part["text"].as_str().is_some_and(is_context) {
                result.add(part);
            }
        }
        return result;
    }
    Content::read(raw)
}

fn is_context(text: &str) -> bool {
    let text = text.trim_start();
    [
        "<environment_context>",
        "# AGENTS.md instructions for ",
        "<turn_aborted>",
        "<permissions instructions>",
    ]
    .iter()
    .any(|prefix| text.starts_with(prefix))
}

fn update_usage(usage: &mut Usage, totals: &Value) {
    // These are cumulative snapshots. An empty event after compaction must not
    // zero the totals, and repeated events must not double the count.
    usage.input = totals["input_tokens"].as_i64().unwrap_or(usage.input);
    usage.output = totals["output_tokens"].as_i64().unwrap_or(usage.output);
    usage.cache_read = totals["cached_input_tokens"]
        .as_i64()
        .unwrap_or(usage.cache_read);
    usage.reasoning = totals["reasoning_output_tokens"]
        .as_i64()
        .unwrap_or(usage.reasoning);
}
