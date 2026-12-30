use super::{launch, program};
use crate::{
    config::Config,
    model::{Session, Tool},
    providers,
};
use anyhow::{bail, ensure, Context, Result};
use rusqlite::{Connection, OpenFlags};
use std::{
    fs,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
};

/// Only remove a file that still belongs to the confirmed session. The index is
/// a cache, so neither the cached path nor the cached session ID alone suffices.
pub fn delete(cfg: &Config, s: &Session) -> Result<()> {
    ensure!(
        s.tool != Tool::Ag,
        "Antigravity deletion is unsupported. Use the official client."
    );
    launch::check_id(&s.id)?;
    let path = checked_source(cfg, s)?;
    let identity = file_identity(&path)?;
    if s.tool == Tool::Oc {
        return opencode(cfg, s, &path, identity);
    }

    let before = path.metadata()?;
    let scan = providers::provider(s.tool).scan(&path)?;
    ensure!(
        scan.transcript_id.as_deref() == Some(s.id.as_str()),
        "Cannot verify a unique native session ID in this transcript"
    );
    ensure!(
        matches!(scan.sessions.as_slice(), [row] if row.id == s.id && row.tool == s.tool),
        "Transcript does not match the selected session"
    );
    ensure!(
        checked_source(cfg, s)? == path && file_identity(&path)? == identity,
        "Transcript was replaced during verification"
    );
    let after = path.metadata()?;
    ensure!(
        before.len() == after.len() && before.modified()? == after.modified()?,
        "Transcript changed during verification. Refresh and try again."
    );
    fs::remove_file(path).context("Could not delete transcript")
}

fn plain_path(path: &Path) -> Result<PathBuf> {
    ensure!(
        !path.as_os_str().is_empty() && !path.components().any(|c| c == Component::ParentDir),
        "Invalid session path"
    );
    let path = std::path::absolute(path)?;
    for p in path.ancestors() {
        let meta = p.symlink_metadata()?;
        ensure!(
            !meta.is_symlink(),
            "Refusing to follow a link during deletion"
        );
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            const REPARSE_POINT: u32 = 0x400;
            ensure!(
                meta.file_attributes() & REPARSE_POINT == 0,
                "Refusing to follow a Windows reparse point"
            );
            ensure!(
                !p.file_name()
                    .is_some_and(|n| n.to_string_lossy().contains(':')),
                "Alternate data stream not allowed"
            );
        }
    }
    Ok(path.canonicalize()?)
}

fn checked_source(cfg: &Config, s: &Session) -> Result<PathBuf> {
    let root = plain_path(&cfg.source(s.tool))?;
    let path = plain_path(&s.path)?;
    ensure!(path.is_file(), "Session source must be a regular file");
    match s.tool {
        Tool::Oc => ensure!(
            root == path,
            "OpenCode source differs from configured database"
        ),
        Tool::Cc | Tool::Cx => ensure!(
            root.is_dir()
                && path.starts_with(&root)
                && path.extension().is_some_and(|e| e == "jsonl"),
            "Expected a JSONL file inside the configured session directory"
        ),
        Tool::Ag => bail!("Antigravity deletion is unsupported"),
    }
    Ok(path)
}

#[cfg(unix)]
fn file_identity(path: &Path) -> Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let info = path.metadata()?;
    ensure!(info.nlink() == 1, "Refusing to delete a hard-linked source");
    Ok((info.dev(), info.ino()))
}

#[cfg(windows)]
fn file_identity(path: &Path) -> Result<(u64, u64)> {
    use std::os::windows::io::{AsRawHandle, RawHandle};
    // MetadataExt::number_of_links and file_index require unstable Rust.
    #[repr(C)]
    #[derive(Default)]
    struct ByHandleFileInformation {
        attributes: u32,
        times: [u32; 6],
        volume: u32,
        size: [u32; 2],
        links: u32,
        index_high: u32,
        index_low: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandle(file: RawHandle, info: *mut ByHandleFileInformation) -> i32;
    }
    let file = fs::File::open(path)?;
    let mut info = ByHandleFileInformation::default();
    // SAFETY: the handle stays open and info is a writable BY_HANDLE_FILE_INFORMATION.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    ensure!(info.links == 1, "Refusing to delete a hard-linked source");
    Ok((
        info.volume.into(),
        (u64::from(info.index_high) << 32) | u64::from(info.index_low),
    ))
}

fn oc_command(cfg: &Config) -> Result<Command> {
    let mut cmd = program::command(cfg, Tool::Oc, false)?;
    launch::configure_data(&mut cmd, cfg, Tool::Oc)?;
    cmd.stdin(Stdio::null());
    Ok(cmd)
}

fn opencode(cfg: &Config, s: &Session, path: &Path, identity: (u64, u64)) -> Result<()> {
    let (probe, query) = match s.source_table.as_str() {
        "session_v2" => (
            &["debug", "paths", "db"][..],
            "SELECT EXISTS(SELECT 1 FROM session_v2 WHERE id=?1)",
        ),
        "session" => (
            &["db", "path"][..],
            "SELECT EXISTS(SELECT 1 FROM session WHERE id=?1)",
        ),
        _ => bail!("Unknown OpenCode session table"),
    };
    let mut check = oc_command(cfg)?;
    check.args(probe);
    program::validate(&check)?;
    let output = check
        .output()
        .context("Could not query OpenCode database path")?;
    ensure!(
        output.status.success(),
        "Could not verify the OpenCode CLI database"
    );
    let db = Path::new(std::str::from_utf8(&output.stdout)?.trim_end_matches(['\r', '\n']));
    ensure!(
        db.is_absolute() && plain_path(db)? == path,
        "OpenCode CLI uses a different database"
    );

    let mut cmd = oc_command(cfg)?;
    ensure!(
        cmd.get_program() == check.get_program(),
        "OpenCode executable changed"
    );
    cmd.args(["session", "delete"]);
    if s.source_table == "session_v2" {
        cmd.arg("--standalone");
    }
    cmd.arg(&s.id);
    program::validate(&cmd)?;
    ensure!(
        checked_source(cfg, s)? == path && file_identity(path)? == identity,
        "OpenCode database was replaced"
    );
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let present: bool = conn.query_row(query, [&s.id], |r| r.get(0))?;
    ensure!(present, "Session no longer present. Refresh and try again.");
    drop(conn);

    let status = cmd
        .status()
        .context("Could not run opencode session delete")?;
    ensure!(status.success(), "OpenCode deletion failed ({status})");
    Ok(())
}
