use super::*;

const SUMMARIES: &str = r#"
    CREATE TABLE conversation_summaries(
        conversation_id TEXT, title TEXT, preview TEXT, last_modified_time DATETIME,
        workspace_uris TEXT, agent_name TEXT, parent_conversation_id TEXT, nesting_depth INTEGER
    );
    INSERT INTO conversation_summaries VALUES
      ('top',NULL,'preview','2026-01-01 08:00:00.1234567+08:00','["file:///d%3A/Work%20Dir/%E9%A1%B9%E7%9B%AE","file:///tmp/x","file://server/share"]','agent','',0),
      ('child','nested',NULL,NULL,NULL,NULL,'top',0),
      ('nested','nested',NULL,NULL,NULL,NULL,NULL,1),
      ('old','old','hidden',NULL,'',NULL,'',NULL);
"#;

const FTS: &str = r#"
    CREATE VIRTUAL TABLE conversations_fts USING fts5(
        conversation_id UNINDEXED, chunk_index UNINDEXED, archived UNINDEXED, user_body, agent_body,
        user_step_byte_offsets UNINDEXED, agent_step_byte_offsets UNINDEXED);
    INSERT INTO conversations_fts VALUES
        ('old',0,1,'hidden','hidden',NULL,NULL),
        ('top',0,1,'hidden','hidden',NULL,NULL),
        ('top',2,0,'last question','last reply',NULL,NULL),
        ('top',1,0,'问题一问题二','alpha beta gamma',CAST('[[0,0],[3,9]]' AS BLOB),CAST('[[1,0],[2,6],[4,11]]' AS BLOB)),
        ('child',1,0,'hidden','hidden',NULL,NULL);
"#;

#[test]
fn antigravity_decodes_paths_and_orders_visible_utf8_steps() {
    let (_dir, path, db) = database(SUMMARIES);
    db.execute_batch(FTS).unwrap();
    let scan = provider(Tool::Ag).scan(&path).unwrap();
    assert!(scan.warnings.is_empty(), "{:?}", scan.warnings);
    assert!(scan.schema.contains("conversations_fts"));
    assert_eq!(scan.sessions.len(), 1);
    let s = &scan.sessions[0];
    assert_eq!(s.id, "top");
    assert_eq!(s.title, "问题一");
    assert_eq!(s.directory, "D:/Work Dir/项目");
    assert_eq!(
        s.workspaces,
        ["D:/Work Dir/项目", "/tmp/x", "//server/share"]
    );
    assert_eq!(s.agent, "agent");
    assert_eq!(s.updated, 1_767_225_600_123);
    assert_eq!(s.turns.len(), 3);
    assert_eq!(s.turns[0].user, "问题一");
    assert_eq!(s.turns[0].assistant, "alpha\n\nbeta");
    assert_eq!(s.turns[1].user, "问题二");
    assert_eq!(s.turns[1].assistant, "gamma");
    assert_eq!(s.turns[2].user, "last question");
    assert_eq!(s.turns[2].assistant, "last reply");
    assert!(rename_opencode(s, "bad").is_err());
}

#[test]
fn antigravity_recovers_full_text_when_byte_offsets_split_unicode() {
    let (_dir, path, db) = database(SUMMARIES);
    db.execute_batch(FTS).unwrap();
    db.execute(
        "UPDATE conversations_fts SET user_step_byte_offsets='[[0,0],[1,1]]' WHERE chunk_index=1",
        [],
    )
    .unwrap();
    let scan = provider(Tool::Ag).scan(&path).unwrap();
    assert!(scan.warnings.iter().any(|w| w.contains("offsets")));
    assert_eq!(scan.sessions[0].turns[0].user, "问题一问题二");
    assert_eq!(scan.sessions[0].turns[0].assistant, "alpha beta gamma");
}

#[test]
fn antigravity_supports_summaries_and_simple_chunk_tables() {
    let (_dir, path, db) = database(SUMMARIES);
    let scan = provider(Tool::Ag).scan(&path).unwrap();
    assert!(scan.warnings[0].contains("conversations_fts"));
    assert_eq!(scan.sessions.len(), 2);
    let top = scan.sessions.iter().find(|s| s.id == "top").unwrap();
    assert_eq!(top.turns[0].user, "preview");
    db.execute_batch(
        "CREATE TABLE conversations_fts(conversation_id TEXT, chunk_index INTEGER, archived INTEGER, user_body TEXT, agent_body TEXT);
         INSERT INTO conversations_fts VALUES ('old',0,1,NULL,NULL),('top',0,0,'hello','world');
         UPDATE conversation_summaries SET workspace_uris='malformed' WHERE conversation_id='top';"
    ).unwrap();
    let scan = provider(Tool::Ag).scan(&path).unwrap();
    assert!(scan.warnings[0].contains("workspace_uris"));
    assert_eq!(scan.sessions.len(), 1);
    assert_eq!(scan.sessions[0].turns[0].assistant, "world");
}
