use super::*;
use crate::{
    config::Config,
    model::{Session, Tool},
};
use anyhow::Result;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const CLAUDE: &str = r#"{"type":"user","sessionId":"test","message":{"content":"Hello"}}"#;
const CODEX: &str = r#"{"type":"session_meta","payload":{"id":"test"}}
{"type":"event_msg","payload":{"type":"user_message","message":"Hello"}}"#;

fn fixture(dir: &Path, tool: Tool) -> Result<(Config, Session)> {
    // On macOS the system temp directory may be reached via /var -> /private/var.
    #[cfg(unix)]
    let dir = &dir.canonicalize()?;
    let mut cfg = Config::default();
    cfg.paths
        .insert(tool.config_key().into(), dir.display().to_string());
    let root = cfg.source(tool);
    let path = if matches!(tool, Tool::Cc | Tool::Cx) {
        fs::create_dir_all(root.join("project"))?;
        let path = root.join("project/test.jsonl");
        fs::write(&path, if tool == Tool::Cc { CLAUDE } else { CODEX })?;
        path
    } else {
        root
    };
    Ok((
        cfg,
        Session {
            tool,
            id: "test".into(),
            directory: dir.display().to_string(),
            path,
            ..Session::default()
        },
    ))
}

#[test]
fn delete_rechecks_file_identity_and_provider() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for tool in [Tool::Cc, Tool::Cx] {
        let (cfg, mut s) = fixture(dir.path(), tool)?;
        let text = fs::read_to_string(&s.path)?;
        fs::write(&s.path, text.replace("test", "other"))?;
        assert!(delete(&cfg, &s).is_err());
        assert!(s.path.exists());
        fs::write(&s.path, &text)?;
        let sibling = s.path.with_file_name("hard-link.jsonl");
        fs::hard_link(&s.path, &sibling)?;
        assert!(delete(&cfg, &s).is_err());
        fs::remove_file(sibling)?;
        assert!(s.path.exists());
        let original = s.path.clone();
        for bad in [
            dir.path().join("outside.jsonl"),
            original.with_extension("txt"),
        ] {
            fs::write(&bad, &text)?;
            s.path = bad;
            assert!(delete(&cfg, &s).is_err() && s.path.exists());
        }
        s.path = original;
        delete(&cfg, &s)?;
        assert!(!s.path.exists());
    }
    let (cfg, s) = fixture(dir.path(), Tool::Ag)?;
    fs::write(&s.path, "placeholder")?;
    assert!(delete(&cfg, &s).is_err() && s.path.exists());
    Ok(())
}

#[test]
fn delete_requires_one_native_identity_even_when_filename_matches() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for tool in [Tool::Cc, Tool::Cx] {
        let (cfg, s) = fixture(dir.path(), tool)?;
        let (original, missing) = if tool == Tool::Cc {
            (CLAUDE, CLAUDE.replace(r#""sessionId":"test","#, ""))
        } else {
            (CODEX, CODEX.lines().nth(1).unwrap().to_owned())
        };
        let other = original.replace("test", "other");
        for contents in [
            missing,
            format!("{original}\n{other}\n{original}"),
            format!("{original}\n{{"),
            format!("{CLAUDE}\n{CODEX}"),
        ] {
            fs::write(&s.path, &contents)?;
            assert!(delete(&cfg, &s).is_err());
            assert_eq!(fs::read_to_string(&s.path)?, contents);
        }
    }
    Ok(())
}

#[test]
fn refuses_wrong_tool_subagents_and_traversal() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (cfg, mut s) = fixture(dir.path(), Tool::Cc)?;
    for bad in [
        CODEX,
        r#"{"type":"unknown"}"#,
        r#"{"type":"user","isSidechain":true,"message":{"content":"Hello"}}"#,
    ] {
        fs::write(&s.path, bad)?;
        assert!(delete(&cfg, &s).is_err() && s.path.exists());
    }
    fs::write(&s.path, CLAUDE)?;
    s.path = cfg.source(Tool::Cc).join("project/../project/test.jsonl");
    assert!(delete(&cfg, &s).is_err() && s.path.exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn refuses_symlinks_even_when_destination_is_inside_root() -> Result<()> {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir()?;
    let (cfg, mut s) = fixture(dir.path(), Tool::Cc)?;
    let file = s.path.clone();
    s.path = file.with_file_name("symbolic.jsonl");
    symlink(&file, &s.path)?;
    assert!(delete(&cfg, &s).is_err() && file.exists());
    let folder = cfg.source(Tool::Cc).join("alias");
    symlink(file.parent().unwrap(), &folder)?;
    s.path = folder.join("test.jsonl");
    assert!(delete(&cfg, &s).is_err() && file.exists());
    Ok(())
}

#[test]
fn rendering_uses_shell_literals_and_protects_project_paths() -> Result<()> {
    let mut cmd = Command::new("example");
    cmd.current_dir("dir & $a [x]").arg("a'b & %c% ^ $v \"D\"");
    let output = program::render(&cmd)?;
    cmd.arg("unsafe\x1b]52;c;");
    assert!(program::render(&cmd).is_err());
    #[cfg(windows)]
    {
        assert!(output.contains("Push-Location -LiteralPath 'dir & $a [x]'"));
        assert!(output.contains("& 'example' 'a''b & %c% ^ $v \"D\"'"));
        assert!(program::validate(Command::new("a.cmd").arg("abc%PATH%")).is_err());
        program::validate(Command::new(r"C:\Users\RUNNER~1\mock.cmd").arg("resume"))?;
        assert!(program::validate(Command::new("a.cmd").arg("abc~1")).is_err());
    }
    #[cfg(unix)]
    assert_eq!(
        output,
        r#"(cd 'dir & $a [x]' && 'example' 'a'\''b & %c% ^ $v "D"')"#
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn resolves_npm_shims_without_sending_prompts_through_cmd() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut cfg, s) = fixture(dir.path(), Tool::Oc)?;
    let shim = dir.path().join("opencode.cmd");
    cfg.binaries
        .insert("opencode".into(), shim.display().to_string());
    let relative = r"node_modules\@opencode\cli\bin\opencode.exe";
    let target = dir.path().join(relative);
    fs::create_dir_all(target.parent().unwrap())?;
    fs::write(&shim, format!(r#""%dp0%\{relative}" %*"#))?;
    assert!(send(&cfg, Tool::Oc, &s, "prompt", "default", true).is_err());
    fs::write(&target, b"placeholder")?;
    assert_eq!(executable(&cfg, Tool::Oc), Some(shim));
    let cmd = program::command(&cfg, Tool::Oc, false)?;
    assert_eq!(cmd.get_program(), target.as_os_str());
    assert_eq!(
        send(&cfg, Tool::Oc, &s, "🌱 & %PATH%\n'$v’", "default", true)?,
        0
    );
    Ok(())
}

#[test]
fn rejects_missing_project_unsupported_targets_and_long_prompts() -> Result<()> {
    let cfg = Config::default();
    let mut s = Session {
        tool: Tool::Cx,
        id: "test".into(),
        ..Session::default()
    };
    assert!(resume(&cfg, &s, false, "default", true).is_err());
    s.directory = ".".into();
    assert!(send(&cfg, Tool::Ag, &s, "prompt", "default", true).is_err());
    let oversized = "会话".repeat(150_000);
    assert!(send(&cfg, Tool::Cx, &s, &oversized, "default", true).is_err());
    Ok(())
}

fn mock_cli(dir: &Path) -> Result<PathBuf> {
    #[cfg(windows)]
    let (file, content) = (
        "mock.cmd",
        r#"@echo off
setlocal EnableDelayedExpansion
if "%1"=="debug" (
  if exist "%~dp0other.db" (
    echo %~dp0other.db
    exit /b 0
  )
  echo(!OPENCODE_DB!
  exit /b 0
)
if "%1"=="session" (
  echo %*>"%~dp0args"
  exit /b 0
)
echo %*>args
exit /b 23
"#,
    );
    #[cfg(unix)]
    let (file, content) = (
        "mock",
        r#"#!/bin/sh
if [ "$1" = debug ]; then
  other="$(dirname "$0")/other.db"
  if [ -f "$other" ]; then echo "$other"; else echo "$OPENCODE_DB"; fi
  exit 0
fi
if [ "$1" = session ]; then echo "$*" > "$(dirname "$0")/args"; exit 0; fi
echo "$*" > args
exit 23
"#,
    );
    let path = dir.join(file);
    fs::write(&path, content)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(path)
}

#[test]
fn launches_only_the_configured_mock_with_preset_in_project() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut cfg, s) = fixture(dir.path(), Tool::Cx)?;
    let path = mock_cli(dir.path())?;
    cfg.binaries
        .insert("codex".into(), path.display().to_string());
    cfg.presets
        .entry("codex".into())
        .or_default()
        .insert("local".into(), vec!["--model".into(), "example".into()]);
    assert_eq!(executable(&cfg, Tool::Cx), Some(path));
    assert_eq!(resume(&cfg, &s, true, "local", true)?, 0);
    let output = dir.path().join("args");
    assert!(!output.exists());
    assert_eq!(resume(&cfg, &s, true, "local", false)?, 23);
    assert_eq!(
        fs::read_to_string(&output)?.trim(),
        "fork test --model example"
    );
    assert_eq!(
        new_session(&cfg, Tool::Cx, &s.directory, "local", false)?,
        23
    );
    assert_eq!(fs::read_to_string(&output)?.trim(), "--model example");
    assert!(new_session(&cfg, Tool::Cx, &s.directory, "missing", false).is_err());
    Ok(())
}

#[test]
fn opencode_requires_matching_db_and_selected_row_before_invocation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut cfg, mut s) = fixture(dir.path(), Tool::Oc)?;
    let bin = mock_cli(dir.path())?;
    cfg.binaries
        .insert("opencode".into(), bin.display().to_string());
    s.source_table = "session_v2".into();
    let db = rusqlite::Connection::open(&s.path)?;
    db.execute_batch("CREATE TABLE session_v2(id TEXT); INSERT INTO session_v2 VALUES ('test');")?;
    let output = dir.path().join("args");
    s.id = "not-found".into();
    assert!(delete(&cfg, &s).is_err());
    s.id = "test".into();
    let other = dir.path().join("other.db");
    fs::write(&other, "invalid")?;
    s.path = other;
    assert!(delete(&cfg, &s).is_err());
    assert!(!output.exists());
    s.path = cfg.source(Tool::Oc);
    assert!(delete(&cfg, &s).is_err());
    assert!(!output.exists());
    fs::remove_file(dir.path().join("other.db"))?;
    delete(&cfg, &s)?;
    assert_eq!(
        fs::read_to_string(&output)?.trim(),
        "session delete --standalone test"
    );
    // Only the mock CLI was invoked. ocs never directly deletes database rows.
    assert_eq!(
        db.query_row("SELECT count(*) FROM session_v2", [], |r| r
            .get::<_, i64>(0))?,
        1
    );
    Ok(())
}
