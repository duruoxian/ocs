use super::index::Index;
use crate::{
    config::Config,
    model::{Meta, Tool},
};
use rusqlite::Connection;
use std::fs;

#[test]
fn wal_only_updates_replace_hits_and_preserve_independent_metadata() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut cfg = Config::default();
    cfg.paths
        .insert("opencode".into(), dir.path().display().to_string());
    let db = Connection::open(cfg.source(Tool::Oc))?;
    db.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
        CREATE TABLE session_v2(id TEXT,title TEXT,time_updated INTEGER);
        CREATE TABLE session_message(session_id TEXT,seq INTEGER,type TEXT,data TEXT);
        INSERT INTO session_v2 VALUES('abc','A',10);
        INSERT INTO session_message VALUES('abc',1,'user','{\"text\":\"question\"}');
        PRAGMA wal_checkpoint(TRUNCATE);",
    )?;
    let mut idx = Index::open(&dir.path().join("i"), &dir.path().join("m"))?;
    assert_eq!(idx.sync(&cfg, Tool::Oc)?.scanned, 1);
    assert_eq!(idx.sync(&cfg, Tool::Oc)?.scanned, 0);
    let before = fs::read(cfg.source(Tool::Oc))?;
    let text = format!("{} 匹配这一段 \"quoted\"", "z".repeat(5000));
    db.execute(
        "INSERT INTO session_message VALUES ('abc',2,'user',?1)",
        [serde_json::json!({"text":text}).to_string()],
    )?;
    assert_eq!(before, fs::read(cfg.source(Tool::Oc))?);
    let report = idx.sync(&cfg, Tool::Oc)?;
    assert!(report.wal && report.scanned == 1, "{report:?}");
    for term in ["匹配这一段", "匹配", "配", "\"quoted\""] {
        assert_eq!(
            idx.matches(term, std::iter::once("oc:abc".into()))?
                .get("oc:abc"),
            Some(&1)
        );
    }
    assert!(idx
        .matches("匹配", std::iter::once("cc:abc".into()))?
        .is_empty());
    assert_eq!(idx.turns("oc:abc")?[1].user, text);
    let m = Meta {
        custom_title: "alias".into(),
        pinned: true,
        tags: vec!["中文".into()],
        note: "note".into(),
    };
    idx.meta.save("oc:abc", &m)?;
    let mut rebuilt = Index::open(&dir.path().join("new-index"), &dir.path().join("m"))?;
    rebuilt.sync(&cfg, Tool::Oc)?;
    let rows = rebuilt.summaries(&[Tool::Oc])?;
    assert_eq!(rows[0].title, "alias");
    assert!(rows[0].meta.pinned && rows[0].turns.is_empty());
    db.execute_batch("DELETE FROM session_v2")?;
    idx.sync(&cfg, Tool::Oc)?;
    assert!(idx.matches("匹配这一段", std::iter::empty())?.is_empty());
    assert!(idx.summaries(&[Tool::Oc])?.is_empty());
    Ok(())
}

#[test]
fn jsonl_scan_skips_agents_tracks_changes_and_drops_removed_files() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut cfg = Config::default();
    cfg.paths
        .insert("claude".into(), dir.path().display().to_string());
    let root = cfg.source(Tool::Cc);
    fs::create_dir_all(root.join("x/subagents"))?;
    let file = root.join("x/one.jsonl");
    let question =
        r#"{"type":"user","sessionId":"one","message":{"role":"user","content":"hello world"}}"#;
    fs::write(&file, question)?;
    fs::write(root.join("x/subagents/other.jsonl"), question)?;
    let mut idx = Index::open(&dir.path().join("i"), &dir.path().join("m"))?;
    assert_eq!(idx.sync(&cfg, Tool::Cc)?.files, 1);
    assert_eq!(idx.sync(&cfg, Tool::Cc)?.scanned, 0);
    fs::write(&file, question.replace("hello world", "new question"))?;
    assert_eq!(idx.sync(&cfg, Tool::Cc)?.scanned, 1);
    assert!(idx.matches("hello", std::iter::empty())?.is_empty());
    assert_eq!(idx.matches("new question", std::iter::empty())?.len(), 1);
    fs::remove_file(file)?;
    idx.sync(&cfg, Tool::Cc)?;
    assert!(idx.matches("new question", std::iter::empty())?.is_empty());
    Ok(())
}

#[test]
fn upgrading_existing_turn_cache_recovers_reply_time_once() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut cfg = Config::default();
    cfg.paths
        .insert("claude".into(), dir.path().display().to_string());
    let root = cfg.source(Tool::Cc);
    fs::create_dir_all(&root)?;
    fs::write(
        root.join("demo.jsonl"),
        r#"{"type":"user","sessionId":"demo","timestamp":"2026-01-01T00:00:00Z","message":{"content":"hello world"}}
{"type":"assistant","timestamp":"2026-01-01T00:00:02Z","message":{"content":"hello back"}}"#,
    )?;
    let (cache, meta) = (dir.path().join("i"), dir.path().join("m"));
    let mut idx = Index::open(&cache, &meta)?;
    idx.sync(&cfg, Tool::Cc)?;
    drop(idx);
    Connection::open(&cache)?.execute_batch("ALTER TABLE turns DROP COLUMN reply_ms;")?;
    let mut idx = Index::open(&cache, &meta)?;
    assert_eq!(idx.sync(&cfg, Tool::Cc)?.scanned, 1);
    let turn = &idx.turns("cc:demo")?[0];
    assert_eq!(turn.reply_time - turn.time, 2000);
    assert_eq!(idx.matches("hello back", std::iter::empty())?.len(), 1);
    assert_eq!(idx.sync(&cfg, Tool::Cc)?.scanned, 0);
    Ok(())
}
