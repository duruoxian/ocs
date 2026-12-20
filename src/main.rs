use chrono::{DateTime, Datelike, Local, NaiveDateTime};
use clap::Parser;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::env;
use std::fs;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use unicode_width::UnicodeWidthStr;

const TOOLS: [(&str, &str, &str); 3] = [
    ("oc", "opencode", "opencode"),
    ("cc", "claude code", "claude"),
    ("cx", "codex", "codex"),
];
const SESSION_SQL: &str = "SELECT s.id, s.title, s.directory, s.time_created, s.time_updated, s.cost, s.tokens_input, s.tokens_output, s.tokens_reasoning, s.model, s.agent, s.summary_additions, s.summary_deletions, s.summary_files, p.id, p.name, p.worktree FROM session s LEFT JOIN project p ON p.id=s.project_id WHERE s.parent_id IS NULL AND s.time_archived IS NULL";
const CLAUDE_GRID: [&str; 16] = [
    "....##...#......",
    "....##..##......",
    "....##..##..##..",
    ".##..##.##.###..",
    "..##..#.#.###...",
    "...#########....",
    ".....######..###",
    "####.##########.",
    ".############...",
    ".....###########",
    "...#########....",
    "..##..#.#####...",
    ".....#.##.##.#..",
    "....#..##..#....",
    "....#..#...#....",
    ".......#........",
];
const OPENAI_GRID: [&str; 16] = [
    ".....####.......",
    "....##..#####...",
    "...##...##..##..",
    "..##..##.....##.",
    ".#.#.##..###..#.",
    "#..#.#.##..####.",
    "#..#.##..#...##.",
    "#..#......##..##",
    "##..##......#..#",
    ".##...#..#..#..#",
    ".####..##.#.#..#",
    ".#..###..##.#.#.",
    ".##.....##..##..",
    "..##..##...##...",
    "...#####..##....",
    ".......####.....",
];
const OPENCODE_LEFT: [&str; 4] = [
    "                   ",
    "█▀▀█ █▀▀█ █▀▀█ █▀▀▄",
    "█__█ █__█ █^^^ █__█",
    "▀▀▀▀ █▀▀▀ ▀▀▀▀ ▀~~▀",
];
const OPENCODE_RIGHT: [&str; 4] = [
    "             ▄     ",
    "█▀▀▀ █▀▀█ █▀▀█ █▀▀█",
    "█___ █__█ █__█ █^^^",
    "▀▀▀▀ ▀▀▀▀ ▀▀▀▀ ▀▀▀▀",
];

#[derive(Parser, Debug)]
#[command(
    name = "ocs",
    version,
    about = "Browse, search, and resume OpenCode, Claude Code, and Codex sessions"
)]
struct Args {
    #[arg(short = 'p', long = "project", value_name = "DIR")]
    project: Option<PathBuf>,
    #[arg(short, long)]
    list: bool,
    #[arg(long, num_args = 0..=1, default_missing_value = "1", value_name = "N")]
    last: Option<usize>,
    #[arg(long, value_name = "SESSION_ID")]
    show: Option<String>,
    #[arg(long, num_args = 1.., value_name = "SESSION_ID")]
    delete: Vec<String>,
    #[arg(long)]
    fork: bool,
    #[arg(long)]
    print_cmd: bool,
    #[arg(long, num_args = 1.., hide = true)]
    resume: Vec<String>,
    #[arg(long, hide = true)]
    copy: Option<String>,
    #[arg(long, hide = true)]
    rename: Option<String>,
    #[arg(long, num_args = 1.., hide = true)]
    dels: Vec<String>,
    #[arg(long, hide = true)]
    fzf_lines: bool,
    #[arg(long, hide = true, value_name = "QUERY")]
    fzf_filter: Option<String>,
    #[arg(long, hide = true)]
    fzf_header: bool,
    #[arg(long, hide = true)]
    under: Option<PathBuf>,
    #[arg(long, hide = true)]
    tool: Option<String>,
    #[arg(long, hide = true)]
    nav_right: Option<String>,
    #[arg(long, hide = true)]
    nav_left: bool,
    #[arg(long, hide = true)]
    click: Option<String>,
    #[arg(long, hide = true)]
    select_mouse: bool,
    #[arg(long, hide = true)]
    toggle_mouse: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Session {
    tool: String,
    id: String,
    title: String,
    directory: String,
    path: String,
    project_id: String,
    project_name: String,
    worktree: String,
    created: i64,
    updated: i64,
    msgs: usize,
    input: i64,
    output: i64,
    reasoning: i64,
    cost: f64,
    model: String,
    summary_additions: i64,
    summary_deletions: i64,
    summary_files: i64,
    texts: Vec<String>,
    reply: String,
    search: String,
}

impl Session {
    fn key(&self) -> String {
        format!("{}:{}", self.tool, self.id)
    }

    fn group_key(&self) -> String {
        if self.tool == "oc"
            && !self.worktree.is_empty()
            && self.worktree != "/"
            && !self.project_id.is_empty()
        {
            format!("p:{}", self.project_id)
        } else {
            format!("d:{}", self.group_path())
        }
    }

    fn group_path(&self) -> String {
        if self.tool == "oc"
            && !self.project_id.is_empty()
            && !self.worktree.is_empty()
            && self.worktree != "/"
        {
            self.worktree.clone()
        } else if !self.directory.is_empty() {
            self.directory.clone()
        } else if !self.worktree.is_empty() {
            self.worktree.clone()
        } else {
            "?".into()
        }
    }

    fn group_label(&self) -> String {
        if !self.project_name.is_empty() {
            self.project_name.clone()
        } else {
            Path::new(&self.group_path())
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(&self.group_path())
                .to_string()
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
struct UiState {
    view: String,
    key: String,
    expanded: BTreeSet<usize>,
}

fn home() -> PathBuf {
    env::var_os("USERPROFILE")
        .or_else(|| env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn data_db() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(p) = env::var_os("OPENCODE_DATA") {
        candidates.push(PathBuf::from(p).join("opencode.db"));
    }
    let data = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/share"));
    candidates.push(data.join("opencode/opencode.db"));
    candidates.into_iter().find(|p| p.is_file())
}

fn cc_root() -> PathBuf {
    env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".claude"))
}

fn cx_root() -> PathBuf {
    env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".codex"))
}

fn state_dir() -> PathBuf {
    env::temp_dir().join("ocs")
}

fn terminal_id() -> String {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetConsoleWindow() -> *mut std::ffi::c_void;
        }
        let hwnd = unsafe { GetConsoleWindow() } as usize;
        if hwnd != 0 {
            return format!("win-{hwnd:x}");
        }
        for name in ["WT_SESSION", "SESSIONNAME", "TERM_SESSION_ID"] {
            if let Ok(v) = env::var(name) {
                let cleaned: String = v
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .take(24)
                    .collect();
                if !cleaned.is_empty() {
                    return format!("env-{cleaned}");
                }
            }
        }
    }
    #[cfg(unix)]
    {
        if let Ok(p) = fs::canonicalize("/dev/tty") {
            if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                return name.to_string();
            }
        }
    }
    "default".into()
}

fn state_path(name: &str) -> PathBuf {
    state_dir().join(format!("{name}-{}", terminal_id()))
}

fn read_tool() -> Option<String> {
    fs::read_to_string(state_path("tool"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| TOOLS.iter().any(|(id, _, _)| id == s))
}

fn set_tool(tool: &str) {
    let _ = fs::create_dir_all(state_dir());
    let _ = fs::write(state_path("tool"), tool);
}

fn read_ui() -> UiState {
    fs::read(state_path("ui"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| UiState {
            view: "list".into(),
            ..UiState::default()
        })
}

fn write_ui(state: &UiState) {
    let _ = fs::create_dir_all(state_dir());
    if let Ok(b) = serde_json::to_vec(state) {
        let _ = fs::write(state_path("ui"), b);
    }
}

fn clean_text(v: &Value) -> String {
    let mut s = v.as_str().unwrap_or("").trim().to_string();
    if s.len() > 1 && s.starts_with('"') && s.ends_with('"') {
        if let Ok(inner) = serde_json::from_str::<String>(&s) {
            s = inner;
        }
    }
    s
}

fn flatten_content(v: &Value) -> String {
    if let Some(s) = v.as_str() {
        return s.to_string();
    }
    v.as_array()
        .map(|items| {
            items
                .iter()
                .filter(|o| {
                    matches!(
                        o.get("type").and_then(Value::as_str),
                        Some("text" | "input_text" | "output_text")
                    )
                })
                .filter_map(|o| o.get("text").and_then(Value::as_str))
                .filter(|s| !s.trim().is_empty())
                .collect::<Vec<_>>()
                .join("\n\n")
        })
        .unwrap_or_default()
}

fn pair_seq(seq: &[(String, String)]) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for (role, text) in seq {
        if role == "user" {
            pairs.push((text.clone(), String::new()));
        } else if role == "assistant" {
            if let Some(last) = pairs.last_mut() {
                if !last.1.is_empty() {
                    last.1.push_str("\n\n");
                }
                last.1.push_str(text);
            }
        }
    }
    pairs
}

fn messages_from_jsonl(
    path: &Path,
    tool: &str,
) -> (
    Vec<(String, String)>,
    String,
    String,
    i64,
    i64,
    usize,
    f64,
    String,
    i64,
    i64,
) {
    let mut seq = Vec::new();
    let (mut sid, mut cwd, mut model) = (String::new(), String::new(), String::new());
    let (mut created, mut updated, mut msgs) = (0_i64, 0_i64, 0_usize);
    let (mut input, mut output, mut cost) = (0_i64, 0_i64, 0.0_f64);
    let Ok(file) = fs::File::open(path) else {
        return (
            seq, sid, cwd, created, updated, msgs, cost, model, input, output,
        );
    };
    let reader = io::BufReader::new(file);
    for line in reader.lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let ts = v
            .get("timestamp")
            .and_then(Value::as_str)
            .map(parse_timestamp)
            .unwrap_or(0);
        if created == 0 && ts > 0 {
            created = ts;
        }
        updated = updated.max(ts);
        if tool == "cc" {
            match v.get("type").and_then(Value::as_str).unwrap_or("") {
                "summary" => {
                    if sid.is_empty() {
                        sid = v
                            .get("sessionId")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                    }
                }
                "user" | "assistant"
                    if v.get("isSidechain").and_then(Value::as_bool) != Some(true) =>
                {
                    let msg = v.get("message").unwrap_or(&Value::Null);
                    let role = msg.get("role").and_then(Value::as_str).unwrap_or("");
                    if sid.is_empty() {
                        sid = v
                            .get("sessionId")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                    }
                    if cwd.is_empty() {
                        cwd = v
                            .get("cwd")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                    }
                    if role == "assistant" {
                        if let Some(m) = msg.get("model").and_then(Value::as_str) {
                            if !m.is_empty() {
                                model = m.to_string();
                            }
                        }
                        cost += v.get("costUSD").and_then(Value::as_f64).unwrap_or(0.0);
                    }
                    msgs += 1;
                    let body = flatten_content(msg.get("content").unwrap_or(&Value::Null));
                    if !body.is_empty() {
                        seq.push((role.to_string(), body));
                    }
                }
                _ => {}
            }
        } else {
            let payload = v.get("payload").unwrap_or(&Value::Null);
            match v.get("type").and_then(Value::as_str).unwrap_or("") {
                "session_meta" => {
                    sid = payload
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    cwd = payload
                        .get("cwd")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                }
                "response_item"
                    if payload.get("type").and_then(Value::as_str) == Some("message") =>
                {
                    let role = payload.get("role").and_then(Value::as_str).unwrap_or("");
                    if role == "user" || role == "assistant" {
                        msgs += 1;
                        let body = flatten_content(payload.get("content").unwrap_or(&Value::Null));
                        if !body.is_empty() {
                            seq.push((role.to_string(), body));
                        }
                    }
                }
                "turn_context" => {
                    if let Some(m) = payload.get("model").and_then(Value::as_str) {
                        if !m.is_empty() {
                            model = m.to_string();
                        }
                    }
                }
                "event_msg"
                    if payload.get("type").and_then(Value::as_str) == Some("token_count") =>
                {
                    let tot = payload
                        .pointer("/info/total_token_usage")
                        .unwrap_or(&Value::Null);
                    input = tot
                        .get("input_tokens")
                        .and_then(Value::as_i64)
                        .unwrap_or(input);
                    output = tot
                        .get("output_tokens")
                        .and_then(Value::as_i64)
                        .unwrap_or(output);
                }
                _ => {}
            }
        }
    }
    if sid.is_empty() {
        sid = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
    }
    (
        seq, sid, cwd, created, updated, msgs, cost, model, input, output,
    )
}

fn parse_timestamp(s: &str) -> i64 {
    DateTime::parse_from_rfc3339(s)
        .map(|d| d.timestamp_millis())
        .or_else(|_| {
            NaiveDateTime::parse_from_str(s.get(..19).unwrap_or(s), "%Y-%m-%dT%H:%M:%S").map(|d| {
                d.and_local_timezone(Local)
                    .single()
                    .map(|v| v.timestamp_millis())
                    .unwrap_or(0)
            })
        })
        .unwrap_or(0)
}

fn walk_jsonl(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_dir()) {
            walk_jsonl(&path, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("jsonl") {
            out.push(path);
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct CachedSession {
    size: u64,
    modified_ns: u128,
    row: Session,
}

#[derive(Default, Serialize, Deserialize)]
struct FileCache {
    cc: HashMap<String, CachedSession>,
    cx: HashMap<String, CachedSession>,
}

fn file_stamp(path: &Path) -> Option<(u64, u128)> {
    let metadata = fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    Some((metadata.len(), modified.as_nanos()))
}

fn parse_jsonl_sessions(tool: &str) -> Vec<Session> {
    let root = if tool == "cc" {
        cc_root().join("projects")
    } else {
        cx_root().join("sessions")
    };
    let mut paths = Vec::new();
    walk_jsonl(&root, &mut paths);
    paths.sort();

    let cache_path = state_dir().join("filecache.json");
    let mut cache: FileCache = fs::read(&cache_path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let previous = if tool == "cc" {
        cache.cc.clone()
    } else {
        cache.cx.clone()
    };
    let mut fresh = HashMap::new();
    let mut sessions = Vec::new();
    for path in paths {
        let Some((size, modified_ns)) = file_stamp(&path) else {
            continue;
        };
        let name = path.to_string_lossy().into_owned();
        let cached = previous
            .get(&name)
            .filter(|e| e.size == size && e.modified_ns == modified_ns)
            .cloned();
        let row = if let Some(entry) = cached {
            entry.row
        } else {
            let (seq, id, cwd, created, updated, msgs, cost, model, input, output) =
                messages_from_jsonl(&path, tool);
            if seq.is_empty() || updated == 0 {
                continue;
            }
            let title = if tool == "cc" {
                read_cc_title(&path).unwrap_or_default()
            } else {
                String::new()
            };
            let texts: Vec<String> = seq
                .iter()
                .filter(|(r, _)| r == "user")
                .map(|(_, t)| t.clone())
                .collect();
            let reply = last_assistant_run(&seq);
            let title = if title.trim().is_empty() {
                texts
                    .first()
                    .map(|s| truncate(s, 30))
                    .unwrap_or_else(|| "(无标题)".into())
            } else {
                title
            };
            Session {
                tool: tool.into(),
                id,
                title,
                directory: cwd,
                path: name.clone(),
                created,
                updated,
                msgs,
                input,
                output,
                cost,
                model,
                texts: texts.clone(),
                reply: reply.clone(),
                search: build_search(&texts, &reply),
                ..Session::default()
            }
        };
        fresh.insert(
            name,
            CachedSession {
                size,
                modified_ns,
                row: row.clone(),
            },
        );
        sessions.push(row);
    }
    let unchanged = previous.len() == fresh.len()
        && fresh.iter().all(|(path, entry)| {
            previous
                .get(path)
                .is_some_and(|old| old.size == entry.size && old.modified_ns == entry.modified_ns)
        });
    if tool == "cc" {
        cache.cc = fresh;
    } else {
        cache.cx = fresh;
    }
    if !unchanged {
        let _ = fs::create_dir_all(&state_dir());
        if let Ok(data) = serde_json::to_vec(&cache) {
            let tmp = state_dir().join(format!("filecache.{}.tmp", std::process::id()));
            if fs::write(&tmp, data).is_ok() {
                let _ = fs::remove_file(&cache_path);
                let _ = fs::rename(tmp, cache_path);
            }
        }
    }
    sessions
}

fn read_cc_title(path: &Path) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    for line in io::BufReader::new(file).lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if v.get("type").and_then(Value::as_str) == Some("summary") {
            if let Some(s) = v.get("summary").and_then(Value::as_str) {
                if !s.is_empty() {
                    return Some(s.to_string());
                }
            }
        }
    }
    None
}

fn open_db_optional() -> Option<Connection> {
    let p = data_db()?;
    Connection::open_with_flags(p, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()
}

fn load_opencode(conn: &Connection) -> Vec<Session> {
    let mut stmt = match conn.prepare(SESSION_SQL) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let mapped = match stmt.query_map([], |r| {
        Ok(Session {
            tool: "oc".into(),
            id: r.get::<_, String>(0)?,
            title: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
            directory: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
            created: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
            updated: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
            cost: r.get::<_, Option<f64>>(5)?.unwrap_or(0.0),
            input: r.get::<_, Option<i64>>(6)?.unwrap_or(0),
            output: r.get::<_, Option<i64>>(7)?.unwrap_or(0),
            reasoning: r.get::<_, Option<i64>>(8)?.unwrap_or(0),
            model: r.get::<_, Option<String>>(9)?.unwrap_or_default(),
            summary_additions: r.get::<_, Option<i64>>(11)?.unwrap_or(0),
            summary_deletions: r.get::<_, Option<i64>>(12)?.unwrap_or(0),
            summary_files: r.get::<_, Option<i64>>(13)?.unwrap_or(0),
            project_id: r.get::<_, Option<String>>(14)?.unwrap_or_default(),
            project_name: r.get::<_, Option<String>>(15)?.unwrap_or_default(),
            worktree: r.get::<_, Option<String>>(16)?.unwrap_or_default(),
            ..Session::default()
        })
    }) {
        Ok(m) => m,
        Err(_) => return Vec::new(),
    };
    let mut rows: Vec<Session> = mapped.flatten().collect();
    let mut counts = HashMap::new();
    if let Ok(mut stmt) =
        conn.prepare("SELECT session_id,COUNT(*) FROM message GROUP BY session_id")
    {
        if let Ok(items) =
            stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, usize>(1)?)))
        {
            counts.extend(items.flatten());
        }
    }
    let user_texts = batch_oc_user_texts(conn);
    let replies = batch_oc_last_replies(conn);
    let models = batch_oc_models(conn);
    for row in &mut rows {
        row.msgs = counts.get(&row.id).copied().unwrap_or(0);
        row.model = normalize_model(&row.model);
        if row.model.is_empty() {
            row.model = models.get(&row.id).cloned().unwrap_or_default();
        }
        row.texts = user_texts.get(&row.id).cloned().unwrap_or_default();
        row.reply = replies.get(&row.id).cloned().unwrap_or_default();
        if is_fallback_title(&row.title) {
            row.title = row
                .texts
                .first()
                .map(|s| truncate(s, 30))
                .unwrap_or_else(|| "(无标题)".into());
        }
        row.search = build_search(&row.texts, &row.reply);
    }
    rows
}

fn batch_oc_user_texts(conn: &Connection) -> HashMap<String, Vec<String>> {
    let sql = "SELECT session_id,data FROM (SELECT m.session_id AS session_id,p.data AS data,ROW_NUMBER() OVER (PARTITION BY m.session_id ORDER BY m.time_created,p.id) rn FROM message m JOIN part p ON p.message_id=m.id WHERE m.session_id IN (SELECT id FROM session WHERE parent_id IS NULL AND time_archived IS NULL) AND json_extract(m.data,'$.role')='user' AND json_extract(p.data,'$.type')='text') WHERE rn<=60 ORDER BY session_id,rn";
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    if let Ok(mut stmt) = conn.prepare(sql) {
        if let Ok(rows) =
            stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        {
            for (sid, data) in rows.flatten() {
                if let Ok(value) = serde_json::from_str::<Value>(&data) {
                    let text = clean_text(value.get("text").unwrap_or(&Value::Null));
                    if !text.is_empty() {
                        out.entry(sid).or_default().push(text);
                    }
                }
            }
        }
    }
    out
}

fn batch_oc_last_replies(conn: &Connection) -> HashMap<String, String> {
    let sql = "SELECT session_id,data FROM (SELECT m.session_id AS session_id,p.data AS data,p.id AS part_id,DENSE_RANK() OVER (PARTITION BY m.session_id ORDER BY m.time_created DESC,m.id DESC) rn FROM message m JOIN part p ON p.message_id=m.id WHERE m.session_id IN (SELECT id FROM session WHERE parent_id IS NULL AND time_archived IS NULL) AND json_extract(m.data,'$.role')='assistant' AND json_extract(p.data,'$.type')='text') WHERE rn=1 ORDER BY session_id,part_id";
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    if let Ok(mut stmt) = conn.prepare(sql) {
        if let Ok(rows) =
            stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        {
            for (sid, data) in rows.flatten() {
                if let Ok(value) = serde_json::from_str::<Value>(&data) {
                    let text = clean_text(value.get("text").unwrap_or(&Value::Null));
                    if !text.is_empty() {
                        out.entry(sid).or_default().push(text);
                    }
                }
            }
        }
    }
    out.into_iter()
        .map(|(sid, texts)| (sid, texts.join("\n\n")))
        .collect()
}

fn batch_oc_models(conn: &Connection) -> HashMap<String, String> {
    let sql = "SELECT session_id,data FROM (SELECT m.session_id AS session_id,m.data AS data,ROW_NUMBER() OVER (PARTITION BY m.session_id ORDER BY m.time_created) rn FROM message m WHERE m.session_id IN (SELECT id FROM session WHERE parent_id IS NULL AND time_archived IS NULL) AND json_extract(m.data,'$.model') IS NOT NULL) WHERE rn=1";
    let mut out = HashMap::new();
    if let Ok(mut stmt) = conn.prepare(sql) {
        if let Ok(rows) =
            stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        {
            for (sid, data) in rows.flatten() {
                if let Ok(value) = serde_json::from_str::<Value>(&data) {
                    if let Some(model) = value.get("model") {
                        out.insert(sid, model_value(model));
                    }
                }
            }
        }
    }
    out
}

fn oc_messages(conn: &Connection, sid: &str, upto: Option<usize>) -> Vec<(String, String)> {
    let mut stmt = match conn.prepare("SELECT m.id,m.data,p.data FROM message m LEFT JOIN part p ON p.message_id=m.id AND json_extract(p.data,'$.type')='text' WHERE m.session_id=?1 ORDER BY m.time_created,m.id,p.id") { Ok(s) => s, Err(_) => return Vec::new() };
    let mut rows = match stmt.query([sid]) {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };
    let mut seq = Vec::new();
    let mut current_id = String::new();
    let mut role = String::new();
    let mut body = Vec::new();
    while let Ok(Some(row)) = rows.next() {
        let mid: String = row.get(0).unwrap_or_default();
        let data: String = row.get(1).unwrap_or_default();
        let part: Option<String> = row.get(2).ok().flatten();
        if !current_id.is_empty() && mid != current_id {
            let text = body.join("\n\n");
            if role == "user" || !text.is_empty() {
                seq.push((role.clone(), text));
            }
            if upto.is_some_and(|n| seq.iter().filter(|(r, _)| r == "user").count() > n) {
                break;
            }
            body.clear();
        }
        current_id = mid;
        let v: Value = serde_json::from_str(&data).unwrap_or(Value::Null);
        role = v
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if let Some(p) = part {
            if let Ok(pv) = serde_json::from_str::<Value>(&p) {
                let t = clean_text(pv.get("text").unwrap_or(&Value::Null));
                if !t.is_empty() {
                    body.push(t);
                }
            }
        }
    }
    let text = body.join("\n\n");
    if role == "user" || !text.is_empty() {
        seq.push((role, text));
    }
    seq
}

fn model_value(value: &Value) -> String {
    if let Some(raw) = value.as_str() {
        return normalize_model(raw);
    }
    let provider = value
        .get("providerID")
        .and_then(Value::as_str)
        .unwrap_or("?");
    let model = value
        .get("id")
        .or_else(|| value.get("modelID"))
        .and_then(Value::as_str)
        .unwrap_or("?");
    format!("{provider}/{model}")
}

fn normalize_model(raw: &str) -> String {
    if raw.starts_with('{') {
        if let Ok(value) = serde_json::from_str::<Value>(raw) {
            return model_value(&value);
        }
    }
    raw.to_string()
}

fn last_assistant_run(seq: &[(String, String)]) -> String {
    let mut replies: Vec<&str> = seq
        .iter()
        .rev()
        .take_while(|(role, _)| role == "assistant")
        .map(|(_, text)| text.as_str())
        .collect();
    replies.reverse();
    replies.join("\n\n")
}

fn is_fallback_title(s: &str) -> bool {
    let s = s.trim().to_lowercase();
    s.is_empty() || ["new session", "new chat", "新会话"].contains(&s.as_str())
}

fn build_search(texts: &[String], reply: &str) -> String {
    let mut parts: Vec<String> = texts
        .iter()
        .map(|s| oneline(s).chars().take(200).collect())
        .collect();
    if !reply.is_empty() {
        parts.push(oneline(reply).chars().take(200).collect());
    }
    parts.join(" ").chars().take(4000).collect()
}

fn load_all(under: Option<&Path>, tool: Option<&str>) -> Vec<Session> {
    let mut rows = Vec::new();
    if tool.is_none() || tool == Some("oc") {
        if let Some(c) = open_db_optional() {
            rows.extend(load_opencode(&c));
        }
    }
    if tool.is_none() || tool == Some("cc") {
        rows.extend(parse_jsonl_sessions("cc"));
    }
    if tool.is_none() || tool == Some("cx") {
        rows.extend(parse_jsonl_sessions("cx"));
    }
    if let Some(dir) = under {
        let target = normalize_path(&dir.to_string_lossy());
        rows.retain(|r| {
            let d = normalize_path(&r.directory);
            d == target || d.starts_with(&(target.trim_end_matches('/').to_string() + "/"))
        });
    }
    rows.sort_by(|a, b| b.updated.cmp(&a.updated));
    rows
}

fn normalize_path(s: &str) -> String {
    let mut path = s.replace('\\', "/").trim_end_matches('/').to_string();
    if path.is_empty() {
        path = "/".into();
    }
    if cfg!(windows) && path.ends_with(':') {
        path.push('/');
    }
    if cfg!(windows) {
        path.to_lowercase()
    } else {
        path
    }
}

fn split_key(key: &str) -> Option<(&str, &str)> {
    if let Some((t, id)) = key.split_once(':') {
        if TOOLS.iter().any(|(k, _, _)| *k == t) && !id.is_empty() {
            return Some((t, id));
        }
    }
    if key.starts_with("ses") {
        return Some(("oc", key));
    }
    None
}

fn find_session(key: &str) -> Option<Session> {
    let (tool, id) = split_key(key)?;
    let rows = load_all(None, Some(tool));
    let exact = rows.iter().find(|r| r.id == id).cloned();
    if exact.is_some() {
        return exact;
    }
    if tool == "oc" && id.len() >= 6 {
        let matches: Vec<_> = rows.into_iter().filter(|r| r.id.starts_with(id)).collect();
        if matches.len() == 1 {
            return matches.into_iter().next();
        }
        if matches.len() > 1 {
            eprintln!(
                "前缀 {id:?} 匹配多个会话，请使用更长的 ID：\n  {}",
                matches
                    .iter()
                    .map(|r| r.id.as_str())
                    .collect::<Vec<_>>()
                    .join("\n  ")
            );
        }
    }
    None
}

fn count_by_tool() -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for (tool, _, _) in TOOLS {
        counts.insert(tool.to_string(), 0);
    }
    if let Some(c) = open_db_optional() {
        if let Ok(n) = c.query_row(
            "SELECT COUNT(*) FROM session WHERE parent_id IS NULL AND time_archived IS NULL",
            [],
            |r| r.get::<_, usize>(0),
        ) {
            counts.insert("oc".into(), n);
        }
    }
    counts.insert("cc".into(), parse_jsonl_sessions("cc").len());
    counts.insert("cx".into(), parse_jsonl_sessions("cx").len());
    counts
}

fn default_tool() -> String {
    let counts = count_by_tool();
    let mut best = "oc";
    for tool in ["cc", "cx"] {
        if counts.get(tool).copied().unwrap_or(0) > counts.get(best).copied().unwrap_or(0) {
            best = tool;
        }
    }
    best.to_string()
}

fn current_tool() -> String {
    read_tool().unwrap_or_else(default_tool)
}

fn pairs_of(tool: &str, sid: &str) -> Vec<(String, String)> {
    if tool == "oc" {
        if let Some(c) = open_db_optional() {
            return pair_seq(&oc_messages(&c, sid, None));
        }
        return Vec::new();
    }
    let row = load_all(None, Some(tool)).into_iter().find(|r| r.id == sid);
    row.map(|r| pair_seq(&messages_from_jsonl(Path::new(&r.path), tool).0))
        .unwrap_or_default()
}

fn rel_time(ms: i64) -> String {
    let Some(dt) = DateTime::from_timestamp_millis(ms) else {
        return "未知".into();
    };
    let seconds = (Local::now().timestamp_millis() - ms).max(0) / 1000;
    if seconds < 60 {
        "刚刚".into()
    } else if seconds < 3600 {
        format!("{} 分钟前", seconds / 60)
    } else if seconds < 86400 {
        format!("{} 小时前", seconds / 3600)
    } else if seconds < 7 * 86400 {
        format!("{} 天前", seconds / 86400)
    } else if dt.with_timezone(&Local).year() == Local::now().year() {
        dt.with_timezone(&Local).format("%m-%d %H:%M").to_string()
    } else {
        dt.with_timezone(&Local).format("%Y-%m-%d").to_string()
    }
}

fn abs_time(ms: i64) -> String {
    DateTime::from_timestamp_millis(ms)
        .map(|d| {
            d.with_timezone(&Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|| "未知".into())
}

fn fmt_tok(n: i64) -> String {
    if n >= 10000 {
        format!("{}k", (n as f64 / 1000.0).round() as i64)
    } else if n >= 1000 {
        format!("{:.1}k", n as f64 / 1000.0)
    } else {
        n.to_string()
    }
}
fn oneline(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn truncate(s: &str, n: usize) -> String {
    let s = oneline(s);
    if UnicodeWidthStr::width(s.as_str()) <= n {
        return s;
    }
    let mut out = String::new();
    let mut width = 0;
    for ch in s.chars() {
        let w = UnicodeWidthStr::width(ch.encode_utf8(&mut [0; 4]));
        if width + w > n.saturating_sub(1) {
            break;
        }
        out.push(ch);
        width += w;
    }
    out.push('…');
    out
}
fn pad(s: &str, n: usize) -> String {
    format!(
        "{}{}",
        s,
        " ".repeat(n.saturating_sub(UnicodeWidthStr::width(s)))
    )
}
fn color(code: &str, s: &str) -> String {
    format!("\x1b[{code}m{s}\x1b[0m")
}
fn bold(s: &str) -> String {
    color("1", s)
}
fn dim(s: &str) -> String {
    color("2", s)
}
fn blue(s: &str) -> String {
    color("34", s)
}
fn amber(s: &str) -> String {
    color("38;2;224;175;104", s)
}

fn print_list(rows: &[Session]) {
    let mut last = String::new();
    let mut counts = HashMap::new();
    for r in rows {
        *counts.entry(r.group_key()).or_insert(0usize) += 1;
    }
    for r in rows {
        let key = r.group_key();
        if key != last {
            println!(
                "\n{} {}",
                bold(&amber(&format!("◆ {}", r.group_label()))),
                amber(&format!("— {} · {} 个会话", r.group_path(), counts[&key]))
            );
            last = key;
        }
        let total = r.input + r.output + r.reasoning;
        let mut stats = format!("{} 条消息", r.msgs);
        if total > 0 {
            stats.push_str(&format!(" · {} tokens", fmt_tok(total)));
        }
        if r.cost > 0.0 {
            stats.push_str(&format!(" · ${:.4}", r.cost));
        }
        println!(
            "  {}  {}  {}  {}",
            bold(&pad(&truncate(&r.title, 42), 44)),
            dim(&pad(&rel_time(r.updated), 10)),
            dim(&stats),
            dim(&format!("{}…", r.id.chars().take(20).collect::<String>()))
        );
    }
    println!("\n{}", dim(&format!("共 {} 个会话", rows.len())));
}

fn print_detail(key: &str, tool_filter: Option<&str>) {
    if let Some((tool, sid, idx)) = parse_msg_id(key) {
        let pairs = pairs_of(tool, sid);
        if let Some((q, a)) = pairs.get(idx) {
            println!(
                "第 {} / {} 条\n\n{}\n{}",
                idx + 1,
                pairs.len(),
                blue(&format!("提问│{q}")),
                color(
                    "35",
                    &format!(
                        "AI │{}",
                        if a.is_empty() {
                            "（没有文本回答）".to_string()
                        } else {
                            a.clone()
                        }
                    )
                )
            );
        } else {
            println!("（消息不存在）");
        }
        return;
    }
    if key == "@back" {
        println!("{}", dim("← 返回会话列表"));
        return;
    }
    if key == "@empty" {
        println!("{}", dim("（该工具还没有会话）"));
        return;
    }
    if let Some(tool) = key.strip_prefix("@tool:") {
        println!("{}", dim(&format!("点击或回车切换到 {}", tool_name(tool))));
        return;
    }
    if let Some(group) = key.strip_prefix('@') {
        let rows: Vec<_> = load_all(None, tool_filter)
            .into_iter()
            .filter(|r| r.group_key() == group)
            .collect();
        if let Some(first) = rows.first() {
            let total: i64 = rows.iter().map(|r| r.input + r.output + r.reasoning).sum();
            let cost: f64 = rows.iter().map(|r| r.cost).sum();
            println!(
                "{}\n{}   {}\n{}   {} 个 · 最近活跃 {}\n{}   共 {} tokens{}\n{}   {}",
                bold(&amber(&format!("◆ {}", first.group_label()))),
                dim("路径"),
                first.group_path(),
                dim("会话"),
                rows.len(),
                rel_time(first.updated),
                dim("统计"),
                fmt_tok(total),
                if cost > 0.0 {
                    format!(" · 共 ${cost:.4}")
                } else {
                    String::new()
                },
                dim("最新"),
                truncate(&first.title, 40)
            );
        }
        return;
    }
    let Some(r) = find_session(key) else {
        println!("找不到会话: {key}");
        return;
    };
    let model = if r.model.is_empty() { "—" } else { &r.model };
    let mut stats = format!(
        "{} 条消息 · 输入 {} tokens · 输出 {} tokens",
        r.msgs,
        fmt_tok(r.input),
        fmt_tok(r.output)
    );
    if r.reasoning > 0 {
        stats.push_str(&format!(" · 推理 {} tokens", fmt_tok(r.reasoning)));
    }
    if r.cost > 0.0 {
        stats.push_str(&format!(" · 费用 ${:.4}", r.cost));
    }
    println!(
        "{}\n{}   {}\n{}   {}  {}\n{}   {}\n{}   {}（{}）  创建 {}\n{}   {}",
        bold(&r.title),
        dim("会话"),
        r.key(),
        dim("项目"),
        r.group_label(),
        dim(&r.group_path()),
        dim("模型"),
        model,
        dim("活跃"),
        abs_time(r.updated),
        rel_time(r.updated),
        abs_time(r.created),
        dim("统计"),
        stats
    );
    if r.summary_files > 0 {
        println!(
            "{}   +{} -{} · {} 文件",
            dim("变更"),
            r.summary_additions,
            r.summary_deletions,
            r.summary_files
        );
    }
    println!("\n{}", blue("── 我提过的问题 ────────────────────"));
    for q in r.texts.iter().take(20) {
        println!("{} {}", blue("•"), truncate(q, 96));
    }
    if r.texts.is_empty() {
        println!("（没有文本消息）");
    }
    if !r.reply.is_empty() {
        println!(
            "{}",
            dim("（按 → 打开对话视图，点消息行展开/收起 AI 回答）")
        );
    }
    if r.texts.len() >= 20 {
        println!("{}", dim("（长会话仅列前 20 条提问，按 → 看完整对话）"));
    }
    println!(
        "\n{}",
        dim(&format!(
            "继续: ocs  |  {}",
            resume_args(&r, false).join(" ")
        ))
    );
}

fn parse_msg_id(key: &str) -> Option<(&str, &str, usize)> {
    let mut parts = key.splitn(4, ':');
    if parts.next()? != "m" {
        return None;
    }
    let tool = parts.next()?;
    let sid = parts.next()?;
    let idx = parts.next()?.parse().ok()?;
    if !TOOLS.iter().any(|(t, _, _)| *t == tool) {
        return None;
    }
    Some((tool, sid, idx))
}

fn resume_args(r: &Session, fork: bool) -> Vec<String> {
    match r.tool.as_str() {
        "oc" => {
            let mut a = vec!["opencode".into(), "--session".into(), r.id.clone()];
            if fork {
                a.push("--fork".into());
            }
            a
        }
        "cc" => vec!["claude".into(), "--resume".into(), r.id.clone()],
        _ => vec!["codex".into(), "resume".into(), r.id.clone()],
    }
}

fn launch_session(r: &Session, fork: bool, print_cmd: bool) -> i32 {
    let args = resume_args(r, fork && r.tool == "oc");
    let dir = [&r.directory, &r.worktree]
        .into_iter()
        .find(|d| !d.is_empty() && Path::new(d).is_dir())
        .map(String::as_str)
        .unwrap_or("");
    if print_cmd {
        if !dir.is_empty() {
            print!("cd {} && ", shell_quote(dir));
        }
        println!(
            "{}",
            args.iter()
                .map(|a| shell_quote(a))
                .collect::<Vec<_>>()
                .join(" ")
        );
        return 0;
    }
    let mut cmd = Command::new(&args[0]);
    cmd.args(&args[1..]);
    if !dir.is_empty() {
        cmd.current_dir(dir);
    }
    match cmd.status() {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            eprintln!("未找到 {} 命令或无法启动：{e}", args[0]);
            127
        }
    }
}

fn shell_quote(s: &str) -> String {
    #[cfg(windows)]
    {
        format!("\"{}\"", s.replace('"', "\"\""))
    }
    #[cfg(not(windows))]
    {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

fn delete_sessions(targets: &[Session]) -> usize {
    if targets.is_empty() {
        return 0;
    }
    println!("将删除:");
    for r in targets.iter().take(8) {
        println!(
            "  {} [{}] {}",
            truncate(&r.title, 44),
            r.tool,
            if r.path.is_empty() { &r.id } else { &r.path }
        );
    }
    if targets.len() > 8 {
        println!("  … 共 {} 个", targets.len());
    }
    print!("确认删除 {} 个会话? [y/N] ", targets.len());
    let _ = io::stdout().flush();
    let mut answer = String::new();
    if io::stdin().read_line(&mut answer).is_err()
        || !matches!(answer.trim().to_lowercase().as_str(), "y" | "yes")
    {
        println!("已取消");
        return 0;
    }
    let mut ok = 0;
    for r in targets {
        if r.tool == "oc" {
            match Command::new("opencode")
                .args(["session", "delete", &r.id])
                .status()
            {
                Ok(s) if s.success() => {
                    ok += 1;
                    println!("✓ 已删除 {}", r.id);
                }
                _ => println!("✗ 删除失败 {}", r.id),
            }
        } else {
            let root = if r.tool == "cc" {
                cc_root().join("projects")
            } else {
                cx_root().join("sessions")
            };
            let root = fs::canonicalize(root).ok();
            let path = fs::canonicalize(&r.path).ok();
            if let (Some(root), Some(path)) = (root, path) {
                if path.starts_with(&root) {
                    match fs::remove_file(&path) {
                        Ok(()) => {
                            ok += 1;
                            println!("✓ 已删除 {}", path.display());
                        }
                        Err(e) => println!("✗ 删除失败 {}: {e}", r.id),
                    }
                } else {
                    println!("✗ 路径不在会话目录内，拒绝删除 {}", path.display());
                }
            } else {
                println!("✗ 无法确认会话路径，拒绝删除 {}", r.id);
            }
        }
    }
    ok
}

fn rename_session(key: &str) {
    let Some(r) = find_session(key) else {
        return;
    };
    if r.tool != "oc" {
        println!("（{} 会话暂不支持重命名）", tool_name(&r.tool));
        return;
    }
    print!("新标题（回车确认，留空取消）[{}]: ", r.title);
    let _ = io::stdout().flush();
    let mut title = String::new();
    if io::stdin().read_line(&mut title).is_err() {
        return;
    }
    let title = title.trim();
    if title.is_empty() || title == r.title {
        return;
    }
    let Some(path) = data_db() else {
        return;
    };
    match Connection::open(path)
        .and_then(|c| c.execute("UPDATE session SET title=?1 WHERE id=?2", (title, &r.id)))
    {
        Ok(_) => println!("已重命名"),
        Err(e) => {
            eprintln!("✗ 重命名失败：{e}\n（opencode 可能正占用数据库，稍后再试；原标题未改动）")
        }
    }
}

fn copy_id(key: &str) {
    if key.starts_with('@') {
        return;
    }
    let key = if let Some((tool, sid, _)) = parse_msg_id(key) {
        format!("{tool}:{sid}")
    } else {
        key.to_string()
    };
    let Some(r) = find_session(&key) else {
        return;
    };
    #[cfg(windows)]
    {
        if let Ok(mut p) = Command::new("clip").stdin(Stdio::piped()).spawn() {
            if let Some(mut stdin) = p.stdin.take() {
                let mut bytes: Vec<u8> = Vec::new();
                for u in r.id.encode_utf16() {
                    bytes.extend_from_slice(&u.to_le_bytes());
                }
                let _ = stdin.write_all(&bytes);
            }
            let _ = p.wait();
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("pbcopy")
            .stdin(Stdio::piped())
            .spawn()
            .and_then(|mut p| {
                if let Some(mut i) = p.stdin.take() {
                    i.write_all(r.id.as_bytes())?;
                }
                p.wait()
            });
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut copied = false;
        if let Ok(mut child) = Command::new("wl-copy")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut input) = child.stdin.take() {
                let _ = input.write_all(r.id.as_bytes());
            }
            copied = true;
        }
        if !copied {
            copied = ["xclip", "xsel"]
                .iter()
                .find_map(|name| {
                    let mut cmd = Command::new(name);
                    if *name == "xclip" {
                        cmd.args(["-selection", "clipboard"]);
                    } else {
                        cmd.arg("-b");
                    }
                    let mut child = cmd
                        .stdin(Stdio::piped())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                        .ok()?;
                    if let Some(mut input) = child.stdin.take() {
                        let _ = input.write_all(r.id.as_bytes());
                    }
                    child.wait().ok().filter(|s| s.success())
                })
                .is_some();
        }
        if !copied {
            let encoded = base64_encode(r.id.as_bytes());
            print!("\x1b]52;c;{encoded}\x07");
            let _ = io::stdout().flush();
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in input.chunks(3) {
        let a = chunk[0] as u32;
        let b = *chunk.get(1).unwrap_or(&0) as u32;
        let c = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (a << 16) | (b << 8) | c;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn tool_name(id: &str) -> &str {
    TOOLS
        .iter()
        .find(|(t, _, _)| *t == id)
        .map(|(_, n, _)| *n)
        .unwrap_or(id)
}

fn items_for(under: Option<&Path>, tool: &str) -> (Vec<String>, usize) {
    let counts = count_by_tool();
    let mut items = Vec::new();
    let state = read_ui();
    if state.view != "msg" {
        for (t, name, _) in TOOLS {
            let n = counts.get(t).copied().unwrap_or(0);
            let label = format!("{name}  {n}");
            let display = if t == tool {
                blue(&bold(&format!("▸ {label}")))
            } else {
                dim(&format!("  {label}"))
            };
            items.push(format!("{display}\t@tool:{t}\t\t"));
        }
    }
    if state.view == "msg" && !state.key.is_empty() {
        if let Some(r) = find_session(&state.key) {
            items.push(format!(
                "{}\t@ses:{}\t\t",
                bold(&format!("◆ {}", truncate(&r.title, 60))),
                state.key
            ));
            items.push(format!("{}\t@back\t\t", dim("← 返回会话列表")));
            for (i, (q, a)) in pairs_of(&r.tool, &r.id).iter().enumerate() {
                let key = format!("m:{}:{}:{}", r.tool, r.id, i);
                items.push(format!(
                    "{}\t{}\t\t{}",
                    format!("{}{}", blue("提问│"), truncate(q, 160)),
                    key,
                    oneline(&format!("{q} {a}"))
                ));
                if state.expanded.contains(&i) {
                    items.push(format!(
                        "{}\t{}\t\t{}",
                        color("35", &format!("AI │{}", oneline(a))),
                        key,
                        oneline(a)
                    ));
                }
            }
            return (items, counts.get(tool).copied().unwrap_or(0));
        }
    }
    let rows = load_all(under, Some(tool));
    if rows.is_empty() {
        items.push("（该工具还没有会话——在终端里用它聊一次，回来就能看到）\t@empty\t\t".into());
        return (items, 0);
    }
    let width = 40usize;
    if under.is_some() {
        for r in &rows {
            items.push(fzf_line(r, width, ""));
        }
    } else {
        let mut groups: Vec<(String, Vec<&Session>)> = Vec::new();
        for r in &rows {
            let key = r.group_key();
            if groups.last().map(|g| g.0.as_str()) != Some(key.as_str()) {
                groups.push((key.clone(), Vec::new()));
            }
            groups.last_mut().unwrap().1.push(r);
        }
        for (_, group) in groups {
            let first = group[0];
            items.push(format!(
                "{}\t@{}\t\t",
                bold(&amber(&format!(
                    "◆ {}  {} · {} 个会话",
                    truncate(&first.group_label(), 16),
                    truncate(&first.group_path(), 35),
                    group.len()
                ))),
                first.group_key()
            ));
            for r in group {
                items.push(fzf_line(r, width, "  "));
            }
        }
    }
    (items, rows.len())
}

fn fuzzy_subsequence(query: &str, text: &str) -> bool {
    let mut chars = text.chars().flat_map(char::to_lowercase);
    query
        .chars()
        .flat_map(char::to_lowercase)
        .all(|wanted| chars.find(|ch| *ch == wanted).is_some())
}

fn fuzzy_matches(query: &str, text: &str) -> bool {
    query
        .split_whitespace()
        .all(|term| fuzzy_subsequence(term, text))
}

fn filter_fzf_items(items: &[String], query: &str) -> Vec<String> {
    if query.trim().is_empty() {
        return items.to_vec();
    }
    let mut out = Vec::new();
    let mut group_header: Option<&String> = None;
    for line in items {
        let fields: Vec<&str> = line.split('\t').collect();
        let display = fields.first().copied().unwrap_or("");
        let key = fields.get(1).copied().unwrap_or("");
        let body = fields.get(3).copied().unwrap_or("");
        if key.starts_with("@p:") || key.starts_with("@d:") {
            group_header = Some(line);
            continue;
        }
        let is_session = key.starts_with("oc:")
            || key.starts_with("cc:")
            || key.starts_with("cx:")
            || key.starts_with("m:");
        if is_session {
            if fuzzy_matches(query, &format!("{display} {body}")) {
                if let Some(header) = group_header.take() {
                    out.push(header.clone());
                }
                out.push(line.clone());
            }
        } else if fuzzy_matches(query, display) {
            if let Some(header) = group_header.take() {
                out.push(header.clone());
            }
            out.push(line.clone());
        }
    }
    out
}

fn fzf_line(r: &Session, width: usize, indent: &str) -> String {
    let title = pad(&truncate(&r.title, width), width + 1);
    format!(
        "{}{}\t{}\t{}\t{}",
        indent,
        color("38;2;198;198;204", &title),
        r.key(),
        dim(&pad(&rel_time(r.updated), 10)),
        r.search
    )
}

fn logo_half(art: &str, rgb: (u8, u8, u8), bold: bool) -> String {
    let mut out = String::new();
    let dark = (
        (rgb.0 as u16 * 25 + 10 * 75 + 50) / 100,
        (rgb.1 as u16 * 25 + 10 * 75 + 50) / 100,
        (rgb.2 as u16 * 25 + 10 * 75 + 50) / 100,
    );
    for ch in art.chars() {
        let weight = if bold { "\x1b[1m" } else { "" };
        let fg = format!("\x1b[38;2;{};{};{}m", rgb.0, rgb.1, rgb.2);
        let bg = format!("\x1b[48;2;{};{};{}m", dark.0, dark.1, dark.2);
        let dark_fg = format!("\x1b[38;2;{};{};{}m", dark.0, dark.1, dark.2);
        match ch {
            '_' => out.push_str(&format!("{weight}{fg}{bg} \x1b[0m")),
            '^' => out.push_str(&format!("{weight}{fg}{bg}▀\x1b[0m")),
            '~' => out.push_str(&format!("{dark_fg}▀\x1b[0m")),
            ',' => out.push_str(&format!("{dark_fg}▄\x1b[0m")),
            _ => out.push_str(&format!("{weight}{fg}{ch}\x1b[0m")),
        }
    }
    out
}

fn mark_lines(grid: &[&str], rgb: (u8, u8, u8)) -> Vec<String> {
    let fg = format!("\x1b[38;2;{};{};{}m", rgb.0, rgb.1, rgb.2);
    let mut lines = Vec::new();
    for y in (0..grid.len()).step_by(2) {
        let mut line = String::new();
        for (top, bottom) in grid[y].chars().zip(grid[y + 1].chars()) {
            match (top == '#', bottom == '#') {
                (true, true) => line.push_str(&format!("{fg}█\x1b[0m")),
                (true, false) => line.push_str(&format!("{fg}▀\x1b[0m")),
                (false, true) => line.push_str(&format!("{fg}▄\x1b[0m")),
                _ => line.push(' '),
            }
        }
        lines.push(line);
    }
    lines
}

fn tool_logo(tool: &str) -> Vec<String> {
    match tool {
        "cc" => mark_lines(&CLAUDE_GRID, (217, 119, 87))
            .into_iter()
            .map(|line| format!("   {line}"))
            .collect(),
        "cx" => mark_lines(&OPENAI_GRID, (238, 238, 238))
            .into_iter()
            .map(|line| format!("   {line}"))
            .collect(),
        _ => {
            let mut rows = vec![String::new(), String::new()];
            for (left, right) in OPENCODE_LEFT.iter().zip(OPENCODE_RIGHT) {
                rows.push(format!(
                    "{} {}",
                    logo_half(left, (128, 128, 128), false),
                    logo_half(right, (238, 238, 238), true)
                ));
            }
            rows.extend([String::new(), String::new()]);
            rows
        }
    }
}

fn header(tool: &str) -> String {
    let mut lines = tool_logo(tool);
    lines.extend([
        dim("GitHub github.com/duruoxian   ·   Open Coding Sessions"),
        "打字 过滤（含会话内容） · ↑↓ 选择 · 回车 继续 · 点击工具行切换".into(),
        "→ 对话视图 · ← 返回 · 点击消息行展开/收起回答".into(),
        "ctrl-r 重命名 · ctrl-d 删除 · esc 退出".into(),
        if cfg!(windows) {
            "ctrl-y 复制会话 ID · 拖动选中，右键复制".into()
        } else {
            "ctrl-y 复制会话 ID · 右键/F8 终端选字".into()
        },
    ]);
    lines.join("\n")
}

fn exe_cmd(args: &[&str]) -> String {
    let exe = env::current_exe().unwrap_or_else(|_| PathBuf::from("ocs"));
    let mut s = shell_quote(&exe.to_string_lossy());
    for a in args {
        s.push(' ');
        s.push_str(a);
    }
    s
}

fn mouse_state_path() -> PathBuf {
    state_path("mouse")
}

#[cfg(unix)]
fn write_terminal(sequence: &str) {
    if let Ok(mut tty) = fs::OpenOptions::new().write(true).open("/dev/tty") {
        let _ = tty.write_all(sequence.as_bytes());
    }
}

#[cfg(not(unix))]
fn write_terminal(_sequence: &str) {}

fn select_terminal_mouse() {
    let _ = fs::create_dir_all(state_dir());
    let _ = fs::write(mouse_state_path(), "select");
    write_terminal("\x1b[?1000l\x1b[?1002l\x1b[?1006l");
}

fn toggle_terminal_mouse() {
    let path = mouse_state_path();
    if path.exists() {
        let _ = fs::remove_file(path);
        write_terminal("\x1b[?1000h\x1b[?1002h\x1b[?1006h");
    } else {
        select_terminal_mouse();
    }
}

fn fzf_run(under: Option<&Path>, tool: &str) -> i32 {
    let (items, _) = items_for(under, tool);
    let mut cmd = Command::new("fzf");
    let reload = if let Some(p) = under {
        format!(
            "{} --fzf-filter {{q}} --under {}",
            exe_cmd(&[]),
            shell_quote(&p.to_string_lossy())
        )
    } else {
        format!("{} --fzf-filter {{q}}", exe_cmd(&[]))
    };
    let header_cmd = exe_cmd(&["--fzf-header"]);
    let preview = format!("{} --show {{2}} --tool {}", exe_cmd(&[]), shell_quote(tool));
    let switch = format!("+transform-header({header_cmd})+reload-sync({reload})");
    let binds = [
        format!("enter:execute({} --resume {{2}}){switch}", exe_cmd(&[])),
        format!(
            "ctrl-e:execute({} --fork --resume {{2}}){switch}",
            exe_cmd(&[])
        ),
        format!("ctrl-y:execute-silent({} --copy {{2}})", exe_cmd(&[])),
        format!(
            "ctrl-r:execute({} --rename {{2}})+reload-sync({reload})",
            exe_cmd(&[])
        ),
        format!(
            "ctrl-d:execute({} --dels {{+2}})+reload-sync({reload})",
            exe_cmd(&[])
        ),
        format!(
            "double-click:execute({} --resume {{2}}){switch}",
            exe_cmd(&[])
        ),
        format!(
            "right:execute-silent({} --nav-right {{2}})+reload-sync({reload})",
            exe_cmd(&[])
        ),
        format!(
            "left:execute-silent({} --nav-left)+reload-sync({reload})",
            exe_cmd(&[])
        ),
        format!(
            "left-click:execute-silent({} --click {{2}}){switch}",
            exe_cmd(&[])
        ),
        "ctrl-c:ignore".into(),
    ];
    cmd.args([
        "--ansi",
        "--layout=reverse",
        "--multi",
        "--marker=✓",
        "--wrap=word",
        "--track",
        "--delimiter=\t",
        "--with-nth=1,3",
        "--disabled",
        "--preview-window=right:50%:wrap:border-left",
        "--prompt=会话❯ ",
        "--info=inline-right:",
        "--no-separator",
        "--no-scrollbar",
        "--height=100%",
    ])
    .arg(format!("--preview={preview}"))
    .arg(format!("--header={}", header(tool)))
    .arg("--color=prompt:blue,pointer:blue,header:dim");
    for bind in binds {
        cmd.arg(format!("--bind={bind}"));
    }
    #[cfg(not(windows))]
    {
        cmd.arg(format!(
            "--bind=right-click:execute-silent({} --select-mouse)",
            exe_cmd(&[])
        ));
        cmd.arg(format!(
            "--bind=F8:execute-silent({} --toggle-mouse)",
            exe_cmd(&[])
        ));
    }
    cmd.arg(format!("--bind=change:reload-sync({reload})"));
    let mut child = match cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(c) => c,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            eprintln!("需要 fzf ≥ 0.68：请先安装，或改用 ocs -l 列表模式");
            return 127;
        }
        Err(e) => {
            eprintln!("无法启动 fzf：{e}");
            return 1;
        }
    };
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(items.join("\n").as_bytes());
    }
    child.wait().ok().and_then(|s| s.code()).unwrap_or(1)
}

fn cmd_resume(keys: &[String], fork: bool) -> i32 {
    let Some(raw) = keys.first() else {
        return 0;
    };
    if let Some(tool) = raw.strip_prefix("@tool:") {
        if TOOLS.iter().any(|(t, _, _)| *t == tool) {
            set_tool(tool);
        }
        return 0;
    }
    if raw.starts_with('@') {
        return 0;
    }
    let key = if let Some(k) = raw.strip_prefix("@ses:") {
        k.to_string()
    } else if let Some((tool, sid, _)) = parse_msg_id(raw) {
        format!("{tool}:{sid}")
    } else {
        raw.clone()
    };
    let Some(row) = find_session(&key) else {
        eprintln!("找不到会话: {key}");
        return 1;
    };
    if fork && row.tool != "oc" {
        println!(
            "（{} 会话暂不支持分叉，按原会话继续）",
            tool_name(&row.tool)
        );
    }
    launch_session(&row, fork && row.tool == "oc", false)
}

fn cmd_click(key: &str) {
    if let Some(tool) = key.strip_prefix("@tool:") {
        if TOOLS.iter().any(|(t, _, _)| *t == tool) {
            set_tool(tool);
        }
        return;
    }
    if key == "@back" {
        write_ui(&UiState {
            view: "list".into(),
            ..UiState::default()
        });
        return;
    }
    if let Some((tool, sid, idx)) = parse_msg_id(key) {
        let mut state = read_ui();
        let session_key = format!("{tool}:{sid}");
        if state.view == "msg" && state.key == session_key {
            if !state.expanded.remove(&idx) {
                state.expanded.insert(idx);
            }
            write_ui(&state);
        }
    }
}

fn nav_right(key: &str) {
    if let Some((tool, sid, idx)) = parse_msg_id(key) {
        cmd_click(&format!("m:{tool}:{sid}:{idx}"));
        return;
    }
    let key = key.strip_prefix("@ses:").unwrap_or(key);
    if split_key(key).is_some() {
        write_ui(&UiState {
            view: "msg".into(),
            key: key.to_string(),
            expanded: BTreeSet::new(),
        });
    }
}

fn cmd_delete_keys(keys: &[String], tool: Option<&str>) -> usize {
    let mut rows: HashMap<String, Session> = HashMap::new();
    for token in keys {
        if let Some(g) = token.strip_prefix('@') {
            if g.starts_with("ses:") {
                continue;
            }
            for row in load_all(None, tool) {
                if row.group_key() == g {
                    rows.insert(row.key(), row);
                }
            }
        } else if let Some(row) = find_session(token) {
            rows.insert(row.key(), row);
        }
    }
    let mut rows: Vec<_> = rows.into_values().collect();
    rows.sort_by(|a, b| b.updated.cmp(&a.updated));
    delete_sessions(&rows)
}

fn main_result() -> Result<i32, String> {
    let args = Args::parse();
    if args.select_mouse {
        select_terminal_mouse();
        return Ok(0);
    }
    if args.toggle_mouse {
        toggle_terminal_mouse();
        return Ok(0);
    }
    if let Some(key) = args.nav_right.as_deref() {
        nav_right(key);
        return Ok(0);
    }
    if args.nav_left {
        write_ui(&UiState {
            view: "list".into(),
            ..UiState::default()
        });
        return Ok(0);
    }
    if let Some(key) = args.click.as_deref() {
        cmd_click(key);
        return Ok(0);
    }
    if args.fzf_header {
        let mut output = io::stdout().lock();
        output
            .write_all(header(&current_tool()).as_bytes())
            .map_err(|e| e.to_string())?;
        output.write_all(b"\n").map_err(|e| e.to_string())?;
        return Ok(0);
    }
    if let Some(key) = args.show.as_deref() {
        print_detail(key, args.tool.as_deref());
        return Ok(0);
    }
    if !args.resume.is_empty() {
        return Ok(cmd_resume(&args.resume, args.fork));
    }
    if let Some(key) = args.copy.as_deref() {
        copy_id(key);
        return Ok(0);
    }
    if let Some(key) = args.rename.as_deref() {
        rename_session(key);
        return Ok(0);
    }
    if !args.dels.is_empty() {
        cmd_delete_keys(&args.dels, args.tool.as_deref());
        return Ok(0);
    }
    if let Some(query) = args.fzf_filter.as_deref() {
        let tool = args.tool.unwrap_or_else(current_tool);
        let (items, _) = items_for(args.under.as_deref(), &tool);
        let filtered = filter_fzf_items(&items, query);
        if !filtered.is_empty() {
            println!("{}", filtered.join("\n"));
        }
        return Ok(0);
    }
    if args.fzf_lines {
        let tool = args.tool.unwrap_or_else(current_tool);
        let (items, _) = items_for(args.under.as_deref(), &tool);
        println!("{}", items.join("\n"));
        return Ok(0);
    }

    if !args.delete.is_empty() {
        let mut targets = Vec::new();
        for token in &args.delete {
            let key = if token.contains(':') {
                token.clone()
            } else {
                format!("oc:{token}")
            };
            targets.push(find_session(&key).ok_or_else(|| format!("找不到会话: {token}"))?);
        }
        let count = delete_sessions(&targets);
        return Ok(if count == targets.len() { 0 } else { 1 });
    }
    if let Some(n) = args.last {
        let rows = load_all(None, None);
        if n == 0 || rows.len() < n {
            return Err(format!("目前只有 {} 个会话，没有第 {n} 个", rows.len()));
        }
        return Ok(launch_session(&rows[n - 1], args.fork, args.print_cmd));
    }
    let under = args.project.as_deref().map(|p| {
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            env::current_dir().unwrap_or_default().join(p)
        }
    });
    if args.list || !(io::stdin().is_terminal() && io::stdout().is_terminal()) {
        let rows = load_all(under.as_deref(), None);
        if rows.is_empty() {
            return Err("（没有找到任何会话）".into());
        }
        print_list(&rows);
        return Ok(0);
    }
    let _ = fs::create_dir_all(state_dir());
    let _ = fs::remove_file(state_path("ui"));
    let _ = fs::remove_file(mouse_state_path());
    let tool = current_tool();
    Ok(fzf_run(under.as_deref(), &tool))
}

fn main() {
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGTTOU, libc::SIG_IGN);
        libc::signal(libc::SIGTTIN, libc::SIG_IGN);
    }
    match main_result() {
        Ok(code) => std::process::exit(code),
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn session_keys_accept_prefixes() {
        assert_eq!(split_key("cc:abc"), Some(("cc", "abc")));
        assert_eq!(split_key("ses_123"), Some(("oc", "ses_123")));
        assert_eq!(split_key("unknown:abc"), None);
    }

    #[test]
    fn pair_sequence_attaches_assistant_turns_to_latest_question() {
        let input = vec![
            ("user".into(), "q1".into()),
            ("assistant".into(), "a1".into()),
            ("assistant".into(), "a2".into()),
            ("user".into(), "q2".into()),
        ];
        assert_eq!(
            pair_seq(&input),
            vec![
                ("q1".into(), "a1\n\na2".into()),
                ("q2".into(), String::new())
            ]
        );
    }

    #[test]
    fn truncate_respects_wide_characters() {
        assert_eq!(truncate("中文测试", 5), "中文…");
    }

    #[test]
    fn fzf_rows_keep_the_session_key_in_field_two() {
        let session = Session {
            tool: "cc".into(),
            id: "session-1".into(),
            title: "A title".into(),
            updated: 1_767_000_000_000,
            search: "hidden query text".into(),
            ..Session::default()
        };
        let line = fzf_line(&session, 20, "");
        let fields: Vec<&str> = line.split('\t').collect();
        assert_eq!(fields[1], "cc:session-1");
        assert_eq!(fields[3], "hidden query text");
        assert!(fuzzy_matches(
            "query text",
            &format!("{} {}", fields[0], fields[3])
        ));
        assert!(!fuzzy_matches(
            "not here",
            &format!("{} {}", fields[0], fields[3])
        ));
    }

    #[test]
    fn filtering_preserves_matching_groups_but_hides_unmatched_rows() {
        let items = vec![
            "Tool\t@tool:cc\t\t".to_string(),
            "◆ Project\t@p:project-1\t\t".to_string(),
            "Alpha\tcc:session-a\ttime\tfind me".to_string(),
            "Beta\tcc:session-b\ttime\tnothing here".to_string(),
            "◆ Other\t@d:/other\t\t".to_string(),
            "Gamma\tcx:session-c\ttime\tfind me too".to_string(),
        ];
        assert_eq!(
            filter_fzf_items(&items, "FINDME"),
            vec![
                items[1].clone(),
                items[2].clone(),
                items[4].clone(),
                items[5].clone()
            ]
        );
    }

    #[test]
    fn final_answer_includes_only_the_last_assistant_turn() {
        let seq = vec![
            ("user".into(), "q".into()),
            ("assistant".into(), "old".into()),
            ("user".into(), "q2".into()),
            ("assistant".into(), "new".into()),
            ("assistant".into(), "tail".into()),
        ];
        assert_eq!(last_assistant_run(&seq), "new\n\ntail");
    }

    #[test]
    fn opencode_model_json_is_formatted() {
        assert_eq!(
            normalize_model(r#"{"providerID":"openai","id":"gpt-x"}"#),
            "openai/gpt-x"
        );
    }

    #[test]
    fn codex_content_ignores_tool_blocks() {
        let value = json!([{"type":"input_text","text":"hello"},{"type":"tool_result","text":"secret"},{"type":"output_text","text":"world"}]);
        assert_eq!(flatten_content(&value), "hello\n\nworld");
    }

    #[test]
    fn opencode_messages_group_by_database_id() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE message (id TEXT, data TEXT, session_id TEXT, time_created INTEGER); CREATE TABLE part (id TEXT, message_id TEXT, data TEXT);") .unwrap();
        conn.execute(
            "INSERT INTO message VALUES ('m0', ?1, 's1', 0)",
            [r#"{"role":"user"}"#],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO message VALUES ('m1', ?1, 's1', 1)",
            [r#"{"role":"user"}"#],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO message VALUES ('m2', ?1, 's1', 2)",
            [r#"{"role":"assistant"}"#],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO part VALUES ('p1','m1',?1)",
            [r#"{"type":"text","text":"question"}"#],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO part VALUES ('p2','m2',?1)",
            [r#"{"type":"text","text":"answer"}"#],
        )
        .unwrap();
        assert_eq!(
            oc_messages(&conn, "s1", None),
            vec![
                ("user".into(), String::new()),
                ("user".into(), "question".into()),
                ("assistant".into(), "answer".into())
            ]
        );
    }

    #[test]
    fn loads_opencode_sessions_read_only_shape() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE project (id TEXT,name TEXT,worktree TEXT); CREATE TABLE session (id TEXT,title TEXT,directory TEXT,time_created INTEGER,time_updated INTEGER,cost REAL,tokens_input INTEGER,tokens_output INTEGER,tokens_reasoning INTEGER,model TEXT,agent TEXT,summary_additions INTEGER,summary_deletions INTEGER,summary_files INTEGER,project_id TEXT,parent_id TEXT,time_archived INTEGER); CREATE TABLE message (id TEXT,data TEXT,session_id TEXT,time_created INTEGER); CREATE TABLE part (id TEXT,message_id TEXT,data TEXT);").unwrap();
        conn.execute(
            "INSERT INTO project VALUES ('p1','Sample','/work/sample')",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO session VALUES ('s1','new session','/work/sample',1000,2000,0.5,10,20,3,?1,'agent',2,1,1,'p1',NULL,NULL)", [r#"{"providerID":"openai","id":"gpt-x"}"#]).unwrap();
        conn.execute(
            "INSERT INTO message VALUES ('m1',?1,'s1',1000)",
            [r#"{"role":"user"}"#],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO message VALUES ('m2',?1,'s1',2000)",
            [r#"{"role":"assistant"}"#],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO part VALUES ('p1','m1',?1)",
            [r#"{"type":"text","text":"question"}"#],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO part VALUES ('p2','m2',?1)",
            [r#"{"type":"text","text":"answer"}"#],
        )
        .unwrap();
        let rows = load_opencode(&conn);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "question");
        assert_eq!(rows[0].model, "openai/gpt-x");
        assert_eq!(rows[0].texts, vec!["question"]);
        assert_eq!(rows[0].reply, "answer");
        assert_eq!(rows[0].msgs, 2);
        assert_eq!(rows[0].group_key(), "p:p1");
    }

    #[test]
    fn parses_claude_jsonl_messages_and_metadata() {
        let path = env::temp_dir().join(format!(
            "ocs-test-{}-{}.jsonl",
            std::process::id(),
            Local::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        let contents = concat!(
            "{\"type\":\"summary\",\"summary\":\"A title\",\"sessionId\":\"session-1\"}\n",
            "{\"type\":\"user\",\"sessionId\":\"session-1\",\"cwd\":\"/tmp/project\",\"timestamp\":\"2026-01-02T03:04:05Z\",\"message\":{\"role\":\"user\",\"content\":\"hello\"}}\n",
            "{bad json}\n",
            "{\"type\":\"assistant\",\"timestamp\":\"2026-01-02T03:05:05Z\",\"message\":{\"role\":\"assistant\",\"model\":\"model-x\",\"content\":[{\"type\":\"text\",\"text\":\"world\"}]},\"costUSD\":0.01}\n"
        );
        fs::write(&path, contents).unwrap();
        let (seq, id, cwd, created, updated, msgs, cost, model, _, _) =
            messages_from_jsonl(&path, "cc");
        let _ = fs::remove_file(&path);
        assert_eq!(id, "session-1");
        assert_eq!(cwd, "/tmp/project");
        assert_eq!(
            seq,
            vec![
                ("user".into(), "hello".into()),
                ("assistant".into(), "world".into())
            ]
        );
        assert!(created > 0 && updated > created);
        assert_eq!(msgs, 2);
        assert!((cost - 0.01).abs() < f64::EPSILON);
        assert_eq!(model, "model-x");
    }
}
