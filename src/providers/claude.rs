use super::{jsonl, record, Content, Scan, SessionProvider};
use crate::model::{Tool, Usage};
use anyhow::Result;
use serde_json::Value;
use std::{collections::HashMap, path::Path};

pub(super) struct Claude;

impl SessionProvider for Claude {
    fn scan(&self, path: &Path) -> Result<Scan> {
        let mut scan = Scan::new("Claude Code JSONL");
        if path.ancestors().any(|p| {
            p.file_name()
                .is_some_and(|s| s.eq_ignore_ascii_case("subagents"))
        }) || path
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.starts_with("agent-"))
        {
            return Ok(scan);
        }
        let mut session = jsonl::session(Tool::Cc, path);
        let mut custom_title = String::new();
        // Streaming chunks of one assistant message repeat its usage counters.
        let mut usage_by_message = HashMap::<String, Usage>::new();
        jsonl::read(Tool::Cc, path, &mut scan, |v, time| {
            if v["isSidechain"] == true {
                return;
            }
            let kind = v["type"].as_str().unwrap_or_default();
            match kind {
                "summary" => {
                    if let Some(title) = v["summary"].as_str() {
                        title.clone_into(&mut session.title);
                    }
                }
                "custom-title" => {
                    if let Some(title) = v["customTitle"].as_str() {
                        title.clone_into(&mut custom_title);
                    }
                }
                "user" | "assistant" => {
                    if v["isMeta"] == true {
                        return;
                    }
                    let msg = &v["message"];
                    let role = msg["role"].as_str().unwrap_or(kind);
                    let model = msg["model"].as_str().unwrap_or_default();
                    if role == "assistant" {
                        if !model.is_empty() && model != "<synthetic>" {
                            model.clone_into(&mut session.model);
                        }
                        if let Some(id) = msg["id"].as_str().filter(|id| !id.is_empty()) {
                            update_usage(usage_by_message.entry(id.to_owned()).or_default(), v);
                        } else {
                            let mut usage = Usage::default();
                            update_usage(&mut usage, v);
                            add_usage(&mut session.usage, usage);
                        }
                    }
                    let content = Content::read(&msg["content"]);
                    // A Claude tool_result is often wrapped in a user envelope.
                    // It belongs to the current tool loop, not a new question.
                    if !content.text.is_empty() || !content.details.is_empty() {
                        record(&mut session, role, content, time, model);
                    }
                }
                _ => return,
            }
            jsonl::observe_time(&mut session, time);
            if session.id.is_empty() {
                session.id = v["sessionId"].as_str().unwrap_or_default().to_owned();
            }
            if session.directory.is_empty() {
                session.directory = v["cwd"].as_str().unwrap_or_default().to_owned();
            }
        })?;
        if !custom_title.trim().is_empty() {
            session.title = custom_title;
        }
        for usage in usage_by_message.into_values() {
            add_usage(&mut session.usage, usage);
        }
        jsonl::finish(&mut scan, session);
        Ok(scan)
    }
}

fn update_usage(usage: &mut Usage, record: &Value) {
    let tokens = &record["message"]["usage"];
    usage.input = tokens["input_tokens"].as_i64().unwrap_or(usage.input);
    usage.output = tokens["output_tokens"].as_i64().unwrap_or(usage.output);
    usage.cache_read = tokens["cache_read_input_tokens"]
        .as_i64()
        .unwrap_or(usage.cache_read);
    usage.cache_write = tokens["cache_creation_input_tokens"]
        .as_i64()
        .unwrap_or(usage.cache_write);
    usage.reasoning = tokens["reasoning_tokens"]
        .as_i64()
        .unwrap_or(usage.reasoning);
    usage.cost = record["costUSD"].as_f64().unwrap_or(usage.cost);
}

fn add_usage(total: &mut Usage, usage: Usage) {
    total.input = total.input.saturating_add(usage.input);
    total.output = total.output.saturating_add(usage.output);
    total.cache_read = total.cache_read.saturating_add(usage.cache_read);
    total.cache_write = total.cache_write.saturating_add(usage.cache_write);
    total.reasoning = total.reasoning.saturating_add(usage.reasoning);
    total.cost += usage.cost;
}
