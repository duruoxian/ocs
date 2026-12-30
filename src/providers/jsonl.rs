use super::{timestamp, Scan};
use crate::model::{Session, Tool};
use anyhow::{Context, Result};
use serde_json::Value;
use std::{
    fs::File,
    io::{BufRead, BufReader},
    path::Path,
};

pub(super) fn session(tool: Tool, path: &Path) -> Session {
    Session {
        tool,
        path: path.to_owned(),
        ..Session::default()
    }
}

pub(super) fn observe_time(session: &mut Session, time: i64) {
    if time > 0 && (session.created == 0 || time < session.created) {
        session.created = time;
    }
    session.updated = session.updated.max(time);
}

pub(super) fn finish(scan: &mut Scan, mut session: Session) {
    if session.turns.is_empty() {
        return;
    }
    if session.id.is_empty() {
        session.id = session
            .path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
    }
    scan.push(session);
}

/// Read bytes so an interrupted append or invalid UTF-8 on one line cannot hide
/// later records. Any actual I/O failure still fails the scan.
pub(super) fn read(
    tool: Tool,
    path: &Path,
    scan: &mut Scan,
    mut visit: impl FnMut(&Value, i64),
) -> Result<()> {
    let mut reader = BufReader::new(File::open(path).context("Cannot open JSONL transcript")?);
    let mut line = Vec::new();
    let mut number = 0;
    let mut identity: Option<String> = None;
    let mut verifiable = true;
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        number += 1;
        let bytes = line.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&line);
        if bytes.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
            verifiable = false;
            scan.warn(format!("Invalid JSON on line {number}"));
            continue;
        };
        if !value["type"].is_string() {
            verifiable = false;
            scan.warn(format!("Missing JSONL record type on line {number}"));
            continue;
        }
        // Inspect native IDs even on records skipped by the conversation parser.
        let native = if value["type"] == "session_meta" {
            Some((Tool::Cx, &value["payload"]["id"]))
        } else {
            value.get("sessionId").map(|id| (Tool::Cc, id))
        };
        if let Some((source, id)) = native {
            let id = id.as_str().unwrap_or_default();
            if source != tool || id.is_empty() || identity.as_deref().is_some_and(|old| old != id) {
                if verifiable {
                    scan.warn(format!("Ambiguous transcript identity on line {number}"));
                }
                verifiable = false;
            } else if identity.is_none() {
                identity = Some(id.to_owned());
            }
        }
        let raw_time = value["timestamp"]
            .as_str()
            .or_else(|| value["payload"]["timestamp"].as_str());
        let time = raw_time.map_or(0, timestamp);
        if time == 0 && raw_time.is_some_and(|s| !s.is_empty()) {
            scan.warn(format!("Unrecognized timestamp on line {number}"));
        }
        visit(&value, time);
    }
    if verifiable {
        scan.transcript_id = identity;
    }
    Ok(())
}
