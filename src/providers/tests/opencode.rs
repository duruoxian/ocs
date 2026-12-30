use super::*;

const V2: &str = r#"
    CREATE TABLE session_v2(
        id TEXT, title TEXT, directory TEXT, project_id TEXT, parent_id TEXT, time_archived INTEGER,
        model TEXT, agent TEXT, time_created INTEGER, time_updated INTEGER, cost REAL,
        tokens_input INTEGER, tokens_output INTEGER, tokens_reasoning INTEGER, tokens_cache_read INTEGER,
        tokens_cache_write INTEGER, summary_additions INTEGER, summary_deletions INTEGER, summary_files INTEGER
    );
    CREATE TABLE session_message(id TEXT, session_id TEXT, type TEXT, seq INTEGER, time_created INTEGER, data TEXT);
    INSERT INTO session_v2 VALUES
        ('shared',NULL,'/proj/src','p',NULL,NULL,'{"id":"model","providerID":"org"}','build',1,9,0.125,11,12,13,14,15,16,17,18);
    INSERT INTO session_v2(id,parent_id,time_archived) VALUES ('child','shared',NULL),('archived',NULL,23);
    INSERT INTO session_message VALUES
        ('m4','shared','assistant',4,5,'{"content":[{"type":"text","text":"answer"},{"type":"tool","name":"read","state":{"result":"hidden"}}]}'),
        ('m2','shared','user',2,7,'{"text":"第一问","files":[]}'),
        ('m1','shared','system',1,3,'{"text":"hidden"}'),
        ('m3','shared','assistant',3,6,'{"content":[{"type":"reasoning","text":"hidden"},{"type":"text","text":"thinking aloud"}]}'),
        ('m5','shared','idle',5,7,'{}'),
        ('m6','shared','user',6,8,'{"text":"第二问"}'),
        ('m7','shared','assistant',7,9,'{"model":{"providerID":"test","modelID":"m2"},"content":"second"}');
"#;

const V1: &str = r#"
    CREATE TABLE project(id TEXT,name TEXT,worktree TEXT);
    INSERT INTO project VALUES('p','Project','/proj');
    CREATE TABLE session(id TEXT, title TEXT, directory TEXT, project_id TEXT, parent_id TEXT, time_archived INTEGER);
    INSERT INTO session VALUES
        ('legacy','new session','/proj/sub','p',NULL,NULL),('shared','old','/proj','p',NULL,NULL),
        ('archived','old archived','/proj','p',NULL,NULL),('child','old child','/proj','p',NULL,NULL),
        ('old-hidden','hidden',NULL,NULL,NULL,2),('old-child','hidden',NULL,NULL,'legacy',NULL);
    CREATE TABLE message(id TEXT,session_id TEXT,time_created INTEGER,data TEXT);
    CREATE TABLE part(id TEXT,message_id TEXT,data TEXT);
    INSERT INTO message VALUES
        ('m0','legacy',1,'{"role":"user"}'),
        ('m1','legacy',2,'{"role":"user"}'),
        ('m2','legacy',3,'{"id":"m2","role":"assistant","modelID":"x","providerID":"org"}'),
        ('m3','shared',4,'{"role":"user"}');
    INSERT INTO part VALUES
        ('p2','m1','{"type":"text","text":"continued"}'),
        ('p1','m1','{"type":"text","text":"legacy question"}'),
        ('p3','m2','{"type":"text","text":"legacy answer"}'),
        ('p4','m3','{"type":"text","text":"superseded"}');
"#;

#[test]
fn v2_reads_wal_and_seq_order_and_filters_non_chat_events() {
    let (_dir, path, db) = database(V2);
    let scan = provider(Tool::Oc).scan(&path).unwrap();
    assert!(scan.schema.contains("session_v2"));
    assert!(scan.warnings.is_empty());
    assert_eq!(scan.sessions.len(), 1);
    let s = &scan.sessions[0];
    assert_eq!(s.path, path);
    assert_eq!(s.source_table, "session_v2");
    assert_eq!(s.title, "第一问");
    assert_eq!(s.model, "org/model");
    assert_eq!(s.agent, "build");
    assert_eq!((s.created, s.updated, s.msg_count), (1, 9, 5));
    assert_eq!((s.additions, s.deletions, s.files), (16, 17, 18));
    assert_eq!(
        (s.usage.input, s.usage.output, s.usage.reasoning),
        (11, 12, 13)
    );
    assert_eq!(
        (s.usage.cache_read, s.usage.cache_write, s.usage.cost),
        (14, 15, 0.125)
    );
    assert_eq!(s.turns.len(), 2);
    assert_eq!(s.turns[0].time, 7);
    assert_eq!(s.turns[0].assistant, "thinking aloud\n\nanswer");
    assert!(s.turns[0].details.contains("read"));
    assert!(!s.turns[0].details.contains("hidden"));
    assert_eq!(s.turns[1].user, "第二问");
    assert_eq!(s.turns[1].assistant, "second");
    assert_eq!(s.turns[1].model, "test/m2");
    db.execute("INSERT INTO session_v2(id,title) VALUES('new','WAL')", [])
        .unwrap();
    assert_eq!(provider(Tool::Oc).scan(&path).unwrap().sessions.len(), 2);
}

#[test]
fn v1_preserves_empty_user_turns_and_groups_sorted_parts() {
    let (_dir, path, _db) = database(V1);
    let scan = provider(Tool::Oc).scan(&path).unwrap();
    assert!(scan.schema.contains("v1"));
    assert_eq!(scan.sessions.len(), 4);
    let s = scan.sessions.iter().find(|s| s.id == "legacy").unwrap();
    assert_eq!(s.title, "legacy question");
    assert_eq!(s.model, "org/x");
    assert_eq!(s.worktree, "/proj");
    assert_eq!(s.project_name, "Project");
    assert_eq!(s.turns.len(), 2);
    assert!(s.turns[0].user.is_empty());
    assert_eq!(s.turns[1].user, "legacy question\n\ncontinued");
    assert_eq!(s.turns[1].assistant, "legacy answer");
}

#[test]
fn v2_shadows_v1_and_renaming_only_touches_the_source_table() {
    let (_dir, path, db) = database(V1);
    let old = provider(Tool::Oc)
        .scan(&path)
        .unwrap()
        .sessions
        .into_iter()
        .find(|s| s.id == "shared")
        .unwrap();
    db.execute_batch(V2).unwrap();
    assert!(rename_opencode(&old, "stale legacy target").is_err());
    let scan = provider(Tool::Oc).scan(&path).unwrap();
    assert_eq!(scan.sessions.len(), 2);
    let legacy = scan.sessions.iter().find(|s| s.id == "legacy").unwrap();
    let shared = scan.sessions.iter().find(|s| s.id == "shared").unwrap();
    assert_eq!(shared.turns.len(), 2);
    assert_eq!(shared.project_name, "Project");
    rename_opencode(shared, "title's 新").unwrap();
    rename_opencode(legacy, "updated").unwrap();
    let title = |sql| db.query_row(sql, [], |r| r.get::<_, String>(0)).unwrap();
    assert_eq!(title("SELECT title FROM session WHERE id='shared'"), "old");
    assert_eq!(
        title("SELECT title FROM session_v2 WHERE id='shared'"),
        "title's 新"
    );
    assert_eq!(
        title("SELECT title FROM session WHERE id='legacy'"),
        "updated"
    );
}

#[test]
fn malformed_legacy_schema_does_not_hide_v2_sessions() {
    let (_dir, path, db) = database(V2);
    db.execute_batch("CREATE TABLE session(obsolete TEXT)")
        .unwrap();
    let scan = provider(Tool::Oc).scan(&path).unwrap();
    assert_eq!(scan.sessions.len(), 1);
    assert_eq!(scan.sessions[0].title, "第一问");
    assert!(scan.warnings.iter().any(|w| w.contains("v1")));
}

#[test]
fn rename_rejects_stale_invalid_or_ambiguous_targets() {
    let (_dir, path, db) = database(V2);
    let mut session = provider(Tool::Oc).scan(&path).unwrap().sessions.remove(0);
    db.execute("INSERT INTO session_v2(id) VALUES('shared')", [])
        .unwrap();
    assert!(rename_opencode(&session, "duplicate").is_err());
    session.id = "stale".into();
    assert!(rename_opencode(&session, "missing").is_err());
    session.source_table = "session_v2; DROP TABLE session_v2".into();
    assert!(rename_opencode(&session, "bad").is_err());
    session.source_table = "session_v2".into();
    session.tool = Tool::Ag;
    assert!(rename_opencode(&session, "wrong tool").is_err());
    assert_eq!(
        db.query_row("SELECT COUNT(title) FROM session_v2", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn schema_errors_are_visible_and_bad_json_does_not_hide_later_rows() {
    let (_dir, path, db) = database("CREATE TABLE unrelated(id TEXT)");
    assert!(provider(Tool::Oc).scan(&path).is_err());
    db.execute_batch(V2).unwrap();
    db.execute(
        "INSERT INTO session_message VALUES('bad','shared','assistant',1,1,'private broken JSON')",
        [],
    )
    .unwrap();
    let scan = provider(Tool::Oc).scan(&path).unwrap();
    assert_eq!(scan.warnings.len(), 1);
    assert!(!scan.warnings[0].contains("private"));
    assert_eq!(scan.sessions[0].turns.len(), 2);
    db.execute_batch("DROP TABLE session_message").unwrap();
    let scan = provider(Tool::Oc).scan(&path).unwrap();
    assert!(scan.warnings[0].contains("session_message"));
    db.execute_batch("CREATE TABLE session_message(session_id TEXT)")
        .unwrap();
    assert!(provider(Tool::Oc).scan(&path).is_err());
}
