use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};
use tempfile::TempDir;

struct Fixture(TempDir);

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = &dir.path().canonicalize().unwrap();
        fs::create_dir_all(root.join("projects/sample")).unwrap();
        fs::create_dir_all(root.join("sessions")).unwrap();
        fs::write(
            root.join("config.toml"),
            "[ui]\nlang='en'\n[presets.claude]\nfast=['--model','test model']\n",
        )
        .unwrap();
        let cc = json!({"type":"user","sessionId":"abc","cwd":root,"timestamp":"2026-01-01T10:25:00Z","message":{"content":"shared question"}});
        fs::write(root.join("projects/sample/abc.jsonl"), cc.to_string()).unwrap();
        let meta = json!({"type":"session_meta","payload":{"cwd":root,"id":"abc"}});
        let cx = json!({"type":"response_item","timestamp":"2026-01-01T10:30:00Z","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"shared question from Codex"}]}});
        fs::write(root.join("sessions/abc.jsonl"), format!("{meta}\n{cx}\n")).unwrap();
        let oc = Connection::open(root.join("opencode.db")).unwrap();
        oc.execute_batch("CREATE TABLE session_v2(id TEXT,title TEXT,directory TEXT,time_updated INTEGER,tokens_input INTEGER);
            CREATE TABLE session_message(session_id TEXT,seq INTEGER,type TEXT,data TEXT);
            INSERT INTO session_message VALUES ('one',1,'user','{\"text\":\"First question\"}'),('one',2,'assistant','{\"content\":[{\"type\":\"text\",\"text\":\"Earlier response\"}]}'),('one',3,'user','{\"text\":\"Next question\"}'),('one',4,'assistant','{\"content\":\"找到最后一轮\"}');").unwrap();
        oc.execute(
            "INSERT INTO session_v2 VALUES('one',NULL,?1,1767278400000,380)",
            [root.to_str().unwrap()],
        )
        .unwrap();
        Self(dir)
    }

    fn cmd(&self) -> Command {
        let root = &self.0.path().canonicalize().unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_ocs"));
        cmd.current_dir(root)
            .env("OCS_CONFIG", root.join("config.toml"));
        for k in [
            "OPENCODE_DATA",
            "CLAUDE_CONFIG_DIR",
            "CODEX_HOME",
            "ANTIGRAVITY_DATA",
            "OCS_DATA_DIR",
            "OCS_CACHE_DIR",
        ] {
            cmd.env(k, root);
        }
        cmd
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.cmd().args(args).output().unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }
    fn json(&self, args: &[&str]) -> Value {
        serde_json::from_str(&self.ok(args)).unwrap()
    }
}

#[test]
fn cli_outputs_ranked_hits_complete_transcripts_and_statistics() {
    let f = Fixture::new();
    let list = f.json(&[".", "-l", "--json"]);
    assert_eq!(list.as_array().unwrap().len(), 3);
    assert_eq!(list[0]["key"], "oc:one");
    assert!(list[0].get("turns").is_none());
    let hits = f.json(&["search", "最后一轮", "--json"]);
    assert_eq!(hits[0]["matched_turn"], 2);
    let tsv = f.ok(&["-l", "--tool", "cc", "--format", "tsv"]);
    assert!(tsv.starts_with("cc:abc\t"));
    assert_eq!(tsv.lines().count(), 1);
    assert_eq!(
        f.json(&["--show", "one", "--json"])["turns"][0]["assistant"],
        "Earlier response"
    );
    assert!(f.ok(&["export", "oc:one"]).contains("找到最后一轮"));
    let handoff = f.ok(&["handoff", "oc:one", "--recent", "1"]);
    assert!(handoff.contains("Next question") && !handoff.contains("Earlier response"));
    let stats = f.json(&["stats", "--period", "week", "--json"]);
    assert_eq!(stats["total"]["input"], 380);
    assert_eq!(stats["total"]["sessions"], 3);
    assert!(f
        .ok(&["--last", "--fork", "--print-cmd"])
        .contains("--fork"));
    let planned = f.ok(&[
        "--resume",
        "cc:abc",
        "--preset",
        "fast",
        "--fork",
        "--print-cmd",
    ]);
    assert!(planned.contains("test model") && planned.contains("--fork-session"));
    assert!(f
        .ok(&["--resume", "cx:abc", "--fork", "--print-cmd"])
        .contains("fork"));
    assert!(f.ok(&["completions", "bash"]).contains("ocs"));
}

#[test]
fn handoff_uses_the_target_preset() {
    let f = Fixture::new();
    let planned = f.ok(&[
        "handoff",
        "oc:one",
        "--to",
        "cc",
        "--preset",
        "fast",
        "--print-cmd",
    ]);
    assert!(planned.contains("test model") && planned.contains("Next question"));
}

#[test]
fn empty_config_path_preserves_opencode_db_override() {
    let f = Fixture::new();
    let root = f.0.path();
    fs::write(root.join("config.toml"), "[paths]\nopencode = ''\n").unwrap();
    let out = f
        .cmd()
        .env_remove("OPENCODE_DATA")
        .env("OPENCODE_DB", root.join("opencode.db"))
        .env("XDG_DATA_HOME", root.join("unused"))
        .args(["--tool", "oc", "-l", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap()[0]["key"],
        "oc:one"
    );
}

#[test]
fn doctor_reports_incompatible_schema_without_losing_other_sources() {
    let f = Fixture::new();
    let health = f.json(&["doctor", "--json"]);
    assert_eq!(health["providers"][0]["sessions"], 1);
    Connection::open(f.0.path().join("opencode.db"))
        .unwrap()
        .execute("DROP TABLE session_v2", [])
        .unwrap();
    let out = f.cmd().args(["doctor", "--json"]).output().unwrap();
    assert!(!out.status.success());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(report["providers"][0]["warnings"][0]
        .as_str()
        .unwrap()
        .contains("schema"));
    assert_eq!(report["providers"][1]["sessions"], 1);
    assert!(f
        .json(&["search", "最后一轮", "--json"])
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn delete_is_exact_and_scoped_and_export_never_overwrites() {
    let f = Fixture::new();
    let path = f.0.path().join("projects/sample/abc.jsonl");
    let before = fs::read(&path).unwrap();
    for args in [
        &["--tool", "cc", "--delete", "cx:abc"][..],
        &["--delete", "cc:ab"],
        &["--delete", "cc:abc"],
        &["export", "cc:abc", "-o", path.to_str().unwrap()],
    ] {
        let out = f.cmd().args(args).output().unwrap();
        assert!(!out.status.success());
        assert_eq!(fs::read(&path).unwrap(), before);
    }
    let mut child = f
        .cmd()
        .args(["--tool", "cc", "--delete", "cc:abc"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"yes\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!path.exists());
    assert!(f.0.path().join("sessions/abc.jsonl").exists());
    assert_eq!(f.json(&["search", "shared", "--json"])[0]["key"], "cx:abc");
}
