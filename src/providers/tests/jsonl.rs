use super::*;

const CLAUDE: &str = r#"
{"type":"summary","summary":"Test session","sessionId":"cc-1"}
{"type":"user","cwd":"/repo","timestamp":"2026-02-01T01:00:00Z","message":{"role":"user","content":"你好"}}
{private invalid line}
{"type":"assistant","timestamp":"2026-02-01T01:00:01Z","message":{"id":"a1","model":"m1","content":[{"type":"thinking","thinking":"hidden"},{"type":"tool_use","name":"read","input":{"path":"hidden"}}],"usage":{"input_tokens":100,"output_tokens":1,"cache_read_input_tokens":50,"cache_creation_input_tokens":40}},"costUSD":0.25}
{"type":"assistant","message":{"id":"a1","content":[{"type":"text","text":"first"}],"usage":{"input_tokens":100,"output_tokens":8}}}
{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"hidden"}]}}
{"type":"assistant","timestamp":"2026-02-01T01:00:03Z","message":{"role":"assistant","model":"m2","content":"second","usage":{"input_tokens":5,"output_tokens":4,"cache_read_input_tokens":3,"cache_creation_input_tokens":2}},"costUSD":0.125}
{"type":"assistant","isSidechain":true,"timestamp":"2030-02-01T01:00:04Z","message":{"model":"bad","content":"hidden","usage":{"input_tokens":1000}}}
"#;

#[test]
fn claude_aggregates_usage_once_per_message_and_skips_tool_results() {
    let scan = transcript(Tool::Cc, CLAUDE);
    assert_eq!(scan.warnings.len(), 1);
    assert!(!scan.warnings[0].contains("private"));
    let s = &scan.sessions[0];
    assert_eq!(s.id, "cc-1");
    assert_eq!(s.title, "Test session");
    assert_eq!(s.directory, "/repo");
    assert_eq!(s.updated - s.created, 3000);
    assert_eq!(s.model, "m2");
    assert_eq!(s.turns.len(), 1);
    assert_eq!(s.turns[0].user, "你好");
    assert_eq!(s.turns[0].assistant, "first\n\nsecond");
    assert!(s.turns[0].details.contains("read"));
    assert!(!s.turns[0].details.contains("hidden"));
    assert_eq!((s.usage.input, s.usage.output), (105, 12));
    assert_eq!((s.usage.cache_read, s.usage.cache_write), (53, 42));
    assert_eq!(s.usage.cost, 0.375);
}

#[test]
fn claude_skips_subagent_paths_and_sidechain_only_sessions() {
    let dir = tempdir().unwrap();
    for file in ["subagents/s.jsonl", "agent-xyz.jsonl"] {
        let path = dir.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, CLAUDE).unwrap();
        let scan = provider(Tool::Cc).scan(&path).unwrap();
        assert!(scan.sessions.is_empty());
        assert!(scan.warnings.is_empty());
    }
    let scan = transcript(
        Tool::Cc,
        r#"{"type":"user","isSidechain":true,"message":{"content":"hidden"}}"#,
    );
    assert!(scan.sessions.is_empty());
}

#[test]
fn claude_uses_latest_custom_title_and_keeps_large_messages() {
    let large_text = "文".repeat(9000);
    let data = format!(
        "{CLAUDE}\n{}\n{}\n{}",
        r#"{"type":"custom-title","customTitle":"new title"}"#,
        r#"{"type":"summary","summary":"auto summary"}"#,
        serde_json::json!({"type":"user","message":{"content":large_text}})
    );
    let scan = transcript(Tool::Cc, &data);
    let s = &scan.sessions[0];
    assert_eq!(s.title, "new title");
    assert_eq!(s.turns[1].user, large_text);
}

const CODEX: &str = r##"
{"type":"session_meta","payload":{"id":"cx-1","cwd":"/src","timestamp":"2026-02-01T01:00:00.001Z"}}
{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"# AGENTS.md instructions for /src"}]}}
{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>hidden</environment_context>"}]}}
{"type":"response_item","payload":{"type":"message","role":"developer","content":"hidden"}}
{"type":"turn_context","payload":{"model":"test-model"}}
{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Question"}]}}
{"type":"event_msg","payload":{"type":"user_message","message":"Question"}}
{"type":"event_msg","payload":{"type":"agent_message","message":"Reply"}}
{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Reply"},{"type":"tool_result","text":"hidden"}]}}
{"type":"response_item","payload":{"type":"reasoning","encrypted_content":"hidden"}}
{"type":"response_item","payload":{"type":"function_call","name":"lookup","arguments":"hidden"}}
{"type":"response_item","payload":{"type":"function_call_output","output":"hidden"}}
{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":6,"output_tokens":4}}}}
{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Tail"}]}}
{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":7,"output_tokens":5,"cached_input_tokens":3,"reasoning_output_tokens":2}}}}
{"type":"event_msg","timestamp":"2026-02-01T01:00:02.001Z","payload":{"type":"token_count","info":null}}
"##;

#[test]
fn codex_deduplicates_message_events_and_uses_last_token_snapshot() {
    let scan = transcript(Tool::Cx, CODEX);
    assert!(scan.warnings.is_empty());
    let s = &scan.sessions[0];
    assert_eq!(s.id, "cx-1");
    assert_eq!(s.title, "Question");
    assert_eq!(s.directory, "/src");
    assert_eq!(s.model, "test-model");
    assert_eq!(s.updated - s.created, 2000);
    assert_eq!(s.turns.len(), 1);
    assert_eq!(s.turns[0].assistant, "Reply\n\nTail");
    assert!(s.turns[0].details.contains("lookup"));
    assert!(!s.turns[0].details.contains("hidden"));
    assert_eq!(
        (
            s.usage.input,
            s.usage.output,
            s.usage.reasoning,
            s.usage.cache_read
        ),
        (7, 5, 2, 3)
    );
}

#[test]
fn codex_preserves_user_blocks_and_distinct_assistant_suffixes() {
    let scan = transcript(
        Tool::Cx,
        r#"
        {"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>env</environment_context>"},{"type":"input_text","text":"actual question"}]}}
        {"type":"event_msg","payload":{"type":"agent_message","message":"example"}}
        {"type":"response_item","payload":{"type":"message","role":"assistant","content":"ample"}}
    "#,
    );
    let turn = &scan.sessions[0].turns[0];
    assert_eq!(turn.user, "actual question");
    assert_eq!(turn.assistant, "example\n\nample");
}

#[test]
fn codex_supports_event_only_logs_and_ignores_subagent_metadata() {
    let events = r#"
        {"type":"event_msg","payload":{"type":"user_message","message":"question"}}
        {"type":"event_msg","payload":{"type":"agent_message","message":"result"}}
    "#;
    let scan = transcript(Tool::Cx, events);
    assert_eq!(scan.sessions[0].id, "fixture");
    assert_eq!(scan.sessions[0].turns[0].assistant, "result");
    let meta = r#"{"type":"session_meta","payload":{"source":{"subagent":{"thread_spawn":{}}}}}"#;
    assert!(transcript(Tool::Cx, &format!("{meta}\n{events}"))
        .sessions
        .is_empty());
}
