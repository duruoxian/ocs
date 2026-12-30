use super::program;
use crate::{
    config::Config,
    model::{Session, Tool},
};
use anyhow::{ensure, Context, Result};
use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

pub(super) fn check_id(id: &str) -> Result<()> {
    ensure!(
        !id.is_empty()
            && !id.starts_with('-')
            && id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')),
        "Invalid session ID"
    );
    Ok(())
}

fn directory(s: &Session, print: bool) -> Result<PathBuf> {
    let mut paths = [&s.directory, &s.worktree]
        .into_iter()
        .filter(|d| !d.is_empty());
    let dir = paths
        .clone()
        .find(|d| Path::new(d).is_dir())
        .or_else(|| if print { paths.next() } else { None })
        .context("Session project directory unavailable. Export the session to Markdown.")?;
    Ok(std::path::absolute(dir)?)
}

fn template(args: &[String], key: &str, value: &str) -> Result<Vec<String>> {
    ensure!(
        args.iter().any(|a| a.contains(key)),
        "Antigravity requires a configured {key} argument. Export to Markdown or set ag_resume/ag_prompt."
    );
    Ok(args.iter().map(|a| a.replace(key, value)).collect())
}

fn resume_args(cfg: &Config, s: &Session, fork: bool) -> Result<Vec<String>> {
    check_id(&s.id)?;
    let mut args = Vec::new();
    match s.tool {
        Tool::Oc => {
            // OpenCode 2.x only exposes interactive --fork on the mini UI.
            if s.source_table == "session_v2" && fork {
                args.push("mini".into());
            }
            args.extend(["--session".into(), s.id.clone()]);
            if fork {
                args.push("--fork".into());
            }
        }
        Tool::Cc => {
            args.extend(["--resume".into(), s.id.clone()]);
            if fork {
                args.push("--fork-session".into());
            }
        }
        Tool::Cx => args.extend([if fork { "fork" } else { "resume" }.into(), s.id.clone()]),
        Tool::Ag => {
            ensure!(
                !fork,
                "Antigravity fork is unavailable. Use handoff instead."
            );
            args = template(&cfg.ag_resume, "{id}", &s.id)?;
        }
    }
    Ok(args)
}

fn prompt_args(cfg: &Config, tool: Tool, prompt: &str) -> Result<Vec<String>> {
    ensure!(!prompt.trim().is_empty(), "Handoff prompt is empty");
    Ok(match tool {
        Tool::Oc => vec!["--prompt".into(), prompt.into()],
        Tool::Cc | Tool::Cx => vec!["--".into(), prompt.into()],
        Tool::Ag => template(&cfg.ag_prompt, "{prompt}", prompt)?,
    })
}

pub(super) fn configure_data(cmd: &mut Command, cfg: &Config, tool: Tool) -> Result<bool> {
    let custom = cfg
        .paths
        .get(tool.config_key())
        .is_some_and(|p| !p.is_empty());
    // Resolve relative overrides before the child changes its working directory.
    let vars: &[&str] = match tool {
        Tool::Oc => &["OPENCODE_DATA", "OPENCODE_DB"],
        Tool::Cc => &["CLAUDE_CONFIG_DIR"],
        Tool::Cx => &["CODEX_HOME"],
        Tool::Ag => &["ANTIGRAVITY_DATA"],
    };
    let inherited = vars.iter().any(|key| {
        env::var_os(key)
            .is_some_and(|v| !v.is_empty() && (tool == Tool::Oc || Path::new(&v).is_relative()))
    });
    if !custom && !inherited {
        return Ok(false);
    }
    let source = std::path::absolute(cfg.source(tool))?;
    let root = source.parent().context("Invalid data source")?;
    match tool {
        Tool::Oc => cmd.env("OPENCODE_DB", &source),
        Tool::Cc => cmd.env("CLAUDE_CONFIG_DIR", root),
        Tool::Cx => cmd.env("CODEX_HOME", root),
        Tool::Ag => cmd.env("ANTIGRAVITY_DATA", root),
    };
    Ok(true)
}

fn cli(cfg: &Config, tool: Tool, print: bool, args: Vec<String>, legacy: bool) -> Result<Command> {
    // Unix Command can replace an argument containing NUL before get_args()
    // exposes it. Check the original strings for both launch and --print-cmd.
    ensure!(
        !args.iter().any(|arg| arg.contains('\0')),
        "Command argument contains a NUL byte"
    );
    let mut cmd = program::command(cfg, tool, print)?;
    cmd.args(args);
    if configure_data(&mut cmd, cfg, tool)? && tool == Tool::Oc && !legacy {
        // A pre-existing background service can be attached to another database.
        cmd.arg("--standalone");
    }
    Ok(cmd)
}

fn run(mut cmd: Command, dir: &Path, print: bool, open: bool) -> Result<i32> {
    cmd.current_dir(dir);
    program::validate(&cmd)?;
    if print {
        println!("{}", program::render(&cmd)?);
        return Ok(0);
    }
    ensure!(
        dir.is_dir(),
        "Project directory unavailable: {}",
        dir.display()
    );
    let result = cmd
        .status()
        .with_context(|| format!("Could not start {:?}", cmd.get_program()))?;
    // Explorer can delegate to a running instance and return a nonzero code.
    if open && cfg!(windows) && result.code() == Some(1) {
        return Ok(0);
    }
    Ok(result.code().unwrap_or(1))
}

fn folder(dir: &Path, args: &[String], print: bool) -> Result<i32> {
    ensure!(
        args.is_empty(),
        "Cannot apply an Antigravity preset to the folder opener"
    );
    run(program::open_directory(dir, print)?, dir, print, true)
}

pub fn resume(cfg: &Config, s: &Session, fork: bool, preset: &str, print: bool) -> Result<i32> {
    let extra = cfg.preset(s.tool, preset)?;
    let dir = directory(s, print)?;
    if s.tool == Tool::Ag && !fork && cfg.ag_resume.is_empty() {
        return folder(&dir, &extra, print);
    }
    let mut args = resume_args(cfg, s, fork)?;
    args.extend(extra);
    let cmd = cli(cfg, s.tool, print, args, s.source_table == "session")?;
    run(cmd, &dir, print, false)
}

pub fn new_session(cfg: &Config, tool: Tool, dir: &str, preset: &str, print: bool) -> Result<i32> {
    ensure!(!dir.is_empty(), "A project directory is required");
    let dir = std::path::absolute(dir)?;
    let args = cfg.preset(tool, preset)?;
    if tool == Tool::Ag
        && !cfg.binaries.contains_key(tool.config_key())
        && program::executable(cfg, tool).is_none()
    {
        return folder(&dir, &args, print);
    }
    run(cli(cfg, tool, print, args, false)?, &dir, print, false)
}

pub fn send(
    cfg: &Config,
    tool: Tool,
    s: &Session,
    prompt: &str,
    preset: &str,
    print: bool,
) -> Result<i32> {
    let mut args = cfg.preset(tool, preset)?;
    args.extend(prompt_args(cfg, tool, prompt)?);
    let dir = directory(s, print)?;
    let cmd = cli(cfg, tool, print, args, false)?;
    #[cfg(windows)]
    if program::batch(Path::new(cmd.get_program())) {
        anyhow::bail!("Handoff requires a native executable or supported npm shim. Export to Markdown instead.");
    }
    run(cmd, &dir, print, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interactive_resume_and_fork_use_native_argv() -> Result<()> {
        let cfg = Config::default();
        let mut s = Session {
            tool: Tool::Oc,
            id: "ses_42".into(),
            ..Default::default()
        };
        assert_eq!(resume_args(&cfg, &s, false)?, ["--session", "ses_42"]);
        assert_eq!(
            resume_args(&cfg, &s, true)?,
            ["--session", "ses_42", "--fork"]
        );
        s.source_table = "session_v2".into();
        assert_eq!(
            resume_args(&cfg, &s, true)?,
            ["mini", "--session", "ses_42", "--fork"]
        );
        s.tool = Tool::Cc;
        assert_eq!(
            resume_args(&cfg, &s, true)?,
            ["--resume", "ses_42", "--fork-session"]
        );
        s.tool = Tool::Cx;
        assert_eq!(resume_args(&cfg, &s, false)?, ["resume", "ses_42"]);
        assert_eq!(resume_args(&cfg, &s, true)?, ["fork", "ses_42"]);
        s.tool = Tool::Ag;
        assert!(resume_args(&cfg, &s, true).is_err());
        let cfg = Config {
            ag_resume: vec!["open".into(), "--id={id}".into()],
            ..cfg
        };
        assert_eq!(resume_args(&cfg, &s, false)?, ["open", "--id=ses_42"]);
        for id in ["", "-x", "../x", "a\nb", "a && b"] {
            assert!(check_id(id).is_err());
        }
        Ok(())
    }

    #[test]
    fn prompt_is_one_literal_argument() -> Result<()> {
        let cfg = Config::default();
        let text = "-foo\n' \" ^ $HOME & %PATH% 😁";
        for t in [Tool::Cc, Tool::Cx] {
            assert_eq!(prompt_args(&cfg, t, text)?, ["--", text]);
        }
        assert_eq!(prompt_args(&cfg, Tool::Oc, text)?, ["--prompt", text]);
        assert!(prompt_args(&cfg, Tool::Ag, text).is_err());
        let cfg = Config {
            ag_prompt: vec!["chat".into(), "{prompt}".into()],
            ..cfg
        };
        assert_eq!(prompt_args(&cfg, Tool::Ag, text)?, ["chat", text]);
        let mut cmd = Command::new("test");
        cmd.arg("a".repeat(150_000));
        assert!(program::validate(&cmd).is_err());
        Ok(())
    }

    #[test]
    fn rejects_nul_before_constructing_the_command() -> Result<()> {
        let cfg = Config::default();
        for print in [false, true] {
            let args = prompt_args(&cfg, Tool::Cc, "x\0y")?;
            let err = cli(&cfg, Tool::Cc, print, args, false).unwrap_err();
            assert!(err.to_string().contains("NUL byte"));
        }
        Ok(())
    }
}
