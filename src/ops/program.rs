use crate::{config::Config, model::Tool};
use anyhow::{bail, ensure, Context, Result};
use std::{
    env,
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Command,
};

fn runnable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(windows)]
    {
        path.is_file()
            && (path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                || batch(path))
    }
}

#[cfg(windows)]
pub(super) fn batch(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
}

fn candidate(path: PathBuf) -> Option<PathBuf> {
    #[cfg(windows)]
    if path.extension().is_none() {
        return ["exe", "cmd", "bat"]
            .into_iter()
            .map(|ext| path.with_extension(ext))
            .find(|p| runnable(p));
    }
    runnable(&path).then_some(path)
}

// Resolve before switching projects. Never implicitly search the session directory.
fn find(name: &str) -> Option<PathBuf> {
    let path = Path::new(name);
    if path.components().count() > 1 {
        return candidate(std::path::absolute(path).ok()?);
    }
    env::split_paths(&env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .find_map(|dir| candidate(dir.join(path)))
}

pub fn executable(cfg: &Config, tool: Tool) -> Option<PathBuf> {
    find(&cfg.binary(tool)).or_else(|| {
        if tool == Tool::Ag && !cfg.binaries.contains_key(tool.config_key()) {
            find("antigravity")
        } else {
            None
        }
    })
}

// Run known npm targets directly, avoiding cmd.exe parsing of user content.
// Only trust a sibling target referenced by the selected npm shim.
#[cfg(windows)]
fn npm_target(shim: &Path, tool: Tool) -> Option<Command> {
    let dir = shim.parent()?;
    let body = std::fs::read_to_string(shim).ok()?;
    let relative = match tool {
        Tool::Oc => r"node_modules\@opencode\cli\bin\opencode.exe",
        Tool::Cx => r"node_modules\@openai\codex\bin\codex.js",
        Tool::Cc => r"node_modules\@anthropic-ai\claude-code\cli.js",
        Tool::Ag => return None,
    };
    let target = dir.join(relative);
    if !body.contains(&format!(r#""%dp0%\{relative}""#)) || !target.is_file() {
        return None;
    }
    if relative.ends_with(".exe") {
        return Some(Command::new(target));
    }
    let node = candidate(dir.join("node.exe")).or_else(|| find("node.exe"))?;
    let mut cmd = Command::new(node);
    cmd.arg(target);
    Some(cmd)
}

pub(super) fn command(cfg: &Config, tool: Tool, print: bool) -> Result<Command> {
    let path = match executable(cfg, tool) {
        Some(path) => path,
        None if print => {
            let name = cfg.binary(tool);
            ensure!(!name.is_empty(), "Empty executable name");
            if Path::new(&name).components().count() > 1 {
                std::path::absolute(name)?
            } else {
                name.into()
            }
        }
        None => bail!(
            "{} executable not found. Check [binaries] and PATH.",
            tool.name()
        ),
    };
    #[cfg(windows)]
    if batch(&path) {
        if let Some(cmd) = npm_target(&path, tool) {
            return Ok(cmd);
        }
    }
    Ok(Command::new(path))
}

pub(super) fn open_directory(dir: &Path, print: bool) -> Result<Command> {
    #[cfg(windows)]
    let opener = env::var_os("SystemRoot")
        .map(PathBuf::from)
        .context("Missing SystemRoot")?
        .join("explorer.exe");
    #[cfg(target_os = "macos")]
    let opener = PathBuf::from("/usr/bin/open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let opener = find("xdg-open").unwrap_or_else(|| "xdg-open".into());
    ensure!(
        print || runnable(&opener),
        "No folder opener available. Project directory: {}",
        dir.display()
    );
    let mut cmd = Command::new(opener);
    cmd.arg(dir);
    Ok(cmd)
}

fn as_text(s: &OsStr) -> Result<&str> {
    let s = s.to_str().context("Command contains a non-Unicode path")?;
    ensure!(!s.contains('\0'), "Command argument contains a NUL byte");
    Ok(s)
}

fn printable(s: &OsStr) -> Result<String> {
    let text = as_text(s)?;
    ensure!(
        !text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t')),
        "Cannot print control characters in a command"
    );
    Ok(quote(text))
}

pub(super) fn validate(cmd: &Command) -> Result<()> {
    let args = std::iter::once(cmd.get_program()).chain(cmd.get_args());
    #[cfg(windows)]
    let batch = batch(cmd.get_program().as_ref());
    #[cfg(windows)]
    let mut is_program = true;
    let mut size = 0;
    for arg in args {
        let text = as_text(arg)?;
        #[cfg(windows)]
        {
            if batch {
                // Windows may return an 8.3 path such as RUNNER~1 for the
                // executable. Keep the stricter rules for user arguments.
                ensure!(
                    text.chars().all(|c| c.is_alphanumeric()
                        || " ._:/\\@=,-+".contains(c)
                        || (is_program && c == '~')),
                    "Unsafe batch arguments. Set [binaries] to a native executable or export to Markdown."
                );
            }
            is_program = false;
            // Include quoting and worst-case escaping for trailing slashes and quotes.
            size += text.encode_utf16().count() + text.matches(['"', '\\']).count() + 3;
        }
        #[cfg(unix)]
        {
            size += text.len() + 1;
        }
    }
    #[cfg(windows)]
    let limit = if batch { 7900 } else { 32_000 };
    #[cfg(unix)]
    let limit = 120 * 1024;
    ensure!(
        size <= limit,
        "Command too long. Select fewer turns or export the handoff to Markdown."
    );
    Ok(())
}

#[cfg(unix)]
fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(windows)]
fn quote(value: &str) -> String {
    // PowerShell treats typographic single quotes as string delimiters too.
    let mut quoted = String::from("'");
    for c in value.chars() {
        if matches!(c, '\'' | '\u{2018}'..='\u{201b}') {
            quoted.push('\'');
        }
        quoted.push(c);
    }
    quoted.push('\'');
    quoted
}

pub(super) fn render(cmd: &Command) -> Result<String> {
    let dir = cmd.get_current_dir().context("No working directory")?;
    let dir = printable(dir.as_os_str())?;
    let mut argv = printable(cmd.get_program())?;
    for arg in cmd.get_args() {
        argv.push(' ');
        argv.push_str(&printable(arg)?);
    }
    let mut set = String::new();
    #[cfg(windows)]
    let mut restore = String::new();
    for (key, value) in cmd.get_envs() {
        let key = as_text(key)?;
        let value = printable(value.context("Missing environment value")?)?;
        #[cfg(unix)]
        set.push_str(&format!("{key}={value} "));
        #[cfg(windows)]
        {
            set.push_str(&format!("$old_{key}=$env:{key}; $env:{key}={value}; "));
            restore.push_str(&format!("$env:{key}=$old_{key}; "));
        }
    }
    #[cfg(windows)]
    return Ok(format!("& {{ Push-Location -LiteralPath {dir} -ErrorAction Stop; try {{ {set}& {argv} }} finally {{ {restore}Pop-Location }} }}"));
    #[cfg(unix)]
    Ok(format!("(cd {dir} && {set}{argv})"))
}
