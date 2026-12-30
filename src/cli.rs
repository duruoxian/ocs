use anyhow::{bail, ensure, Context, Result};
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use clap_complete::Shell;
use ocs::{
    browser::{export_file, Action, Browser, Hit},
    config::{self, Config},
    model::{Session, Tool},
    ops,
    stats::Stats,
    ui,
};
use serde::Serialize;
use std::{
    io::{self, IsTerminal, Write},
    path::PathBuf,
};

#[derive(Parser)]
#[command(version, about, subcommand_precedence_over_arg = true)]
#[command(group(clap::ArgGroup::new("action").args(["list","last","show","delete","resume"])))]
struct Args {
    /// Focus the current project, including the Git root when enabled.
    #[arg(value_parser=["."],value_name=".")]
    current: Option<String>,
    /// Only include this directory and its descendants.
    #[arg(short, long, global = true, value_name = "DIR")]
    project: Option<PathBuf>,
    /// Initial tab or source filter (oc, cc, cx, ag).
    #[arg(long, global = true)]
    tool: Option<Tool>,
    /// Print a non-interactive session list.
    #[arg(short, long)]
    list: bool,
    /// Resume the Nth most recent session (default 1).
    #[arg(long,num_args=0..=1,default_missing_value="1",value_name="N")]
    last: Option<usize>,
    /// Display a session and its full history.
    #[arg(long, value_name = "KEY")]
    show: Option<String>,
    /// Resume one session in its project directory.
    #[arg(long, value_name = "KEY")]
    resume: Option<String>,
    /// Confirm deletion of exact session keys.
    #[arg(long,num_args=1..,value_name="KEY")]
    delete: Vec<String>,
    /// Fork instead of resuming.
    #[arg(long)]
    fork: bool,
    /// Display a launch command without running it.
    #[arg(long, global = true)]
    print_cmd: bool,
    /// Select a named launch preset.
    #[arg(long, global = true, default_value = "default")]
    preset: String,
    /// Emit JSON (equivalent to --format json).
    #[arg(long, global = true, conflicts_with = "format")]
    json: bool,
    #[arg(long, global = true, value_enum)]
    format: Option<Format>,
    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Clone, Copy, ValueEnum, PartialEq)]
enum Format {
    Text,
    Json,
    Tsv,
}

#[derive(Subcommand)]
enum Cmd {
    /// Report data locations, schemas, warnings and installed commands.
    Doctor,
    /// Match titles and full turns. Filters: tool:ag dir:repo tag:bug >7d.
    Search {
        #[arg(required=true,num_args=1..)]
        query: Vec<String>,
    },
    /// Write a transcript as Markdown (or JSON with --json).
    Export {
        key: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Aggregate recorded token counts and costs by last activity.
    Stats {
        #[arg(long,default_value="day",value_parser=["day","week","month"])]
        period: String,
    },
    /// Generate shell completion scripts.
    Completions { shell: Shell },
    /// Start an empty session in DIR.
    New {
        tool: Tool,
        #[arg(default_value = ".")]
        dir: String,
    },
    /// Export context or explicitly launch a target CLI with that context.
    Handoff {
        key: String,
        #[arg(long, conflicts_with = "output")]
        to: Option<Tool>,
        /// Use N recent turns, or 0 for all requests and the last reply.
        #[arg(long, default_value_t = 5)]
        recent: usize,
        #[arg(long)]
        changes: bool,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
}

fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

fn json(value: &impl Serialize) -> Result<()> {
    let mut out = io::stdout().lock();
    serde_json::to_writer(&mut out, value)?;
    writeln!(out)?;
    Ok(())
}

fn split_key(key: &str, filter: Option<Tool>) -> Result<(Tool, &str)> {
    let (tool, id) = if let Some((t, id)) = key.split_once(':') {
        (t.parse::<Tool>().map_err(anyhow::Error::msg)?, id)
    } else {
        (filter.unwrap_or(Tool::Oc), key)
    };
    ensure!(!id.is_empty(), "Missing session ID");
    ensure!(
        filter.is_none_or(|t| t == tool),
        "Session outside --tool filter: {key}"
    );
    Ok((tool, id))
}

// Operations on known session keys should not index unrelated tools.
fn sources(args: &Args, interactive: bool) -> Result<Vec<Tool>> {
    if interactive {
        return Ok(Tool::ALL.to_vec());
    }
    let key = match &args.command {
        Some(Cmd::Export { key, .. } | Cmd::Handoff { key, .. }) => Some(key),
        _ => args.resume.as_ref().or(args.show.as_ref()),
    };
    let mut tools = std::collections::BTreeSet::new();
    for key in key.into_iter().chain(&args.delete) {
        tools.insert(split_key(key, args.tool)?.0);
    }
    if tools.is_empty() {
        return Ok(args.tool.map_or_else(|| Tool::ALL.to_vec(), |t| vec![t]));
    }
    Ok(tools.into_iter().collect())
}

fn resolve(b: &Browser, key: &str, exact: bool) -> Result<usize> {
    let (tool, id) = split_key(key, b.tab)?;
    let mut prefixes = Vec::new();
    for hit in b.ranked("")? {
        let s = &b.sessions[hit.index];
        if s.tool != tool {
            continue;
        }
        if s.id == id {
            return Ok(hit.index);
        }
        if !exact && s.id.starts_with(id) {
            prefixes.push(hit.index);
        }
    }
    ensure!(prefixes.len() <= 1, "Ambiguous session prefix: {key}");
    prefixes
        .first()
        .copied()
        .with_context(|| format!("Session not found: {key}"))
}

#[derive(Serialize)]
struct Row<'a> {
    key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    matched_turn: Option<usize>,
    #[serde(flatten)]
    session: &'a Session,
}

fn list(b: &Browser, hits: &[Hit], format: Format) -> Result<()> {
    if format == Format::Json {
        let rows: Vec<_> = hits
            .iter()
            .map(|h| {
                let session = &b.sessions[h.index];
                Row {
                    key: session.key(),
                    matched_turn: h.turn.map(|n| n + 1),
                    session,
                }
            })
            .collect();
        return json(&rows);
    }
    let mut out = io::stdout().lock();
    let mut last = None;
    for hit in hits {
        let s = &b.sessions[hit.index];
        if format == Format::Tsv {
            writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}\t{}",
                clean(&s.key()),
                s.updated,
                clean(&s.title),
                clean(&s.directory),
                clean(&s.model),
                hit.turn.map(|t| (t + 1).to_string()).unwrap_or_default()
            )?;
            continue;
        }
        if last != Some(&s.group) {
            writeln!(out, "{}", clean(&s.group))?;
            last = Some(&s.group);
        }
        let date = chrono::DateTime::from_timestamp_millis(s.updated)
            .filter(|_| s.updated > 0)
            .map(|t| {
                t.with_timezone(&chrono::Local)
                    .format("%Y-%m-%d %H:%M")
                    .to_string()
            })
            .unwrap_or_else(|| "-".into());
        let pin = if s.meta.pinned { "★" } else { " " };
        let turn = hit
            .turn
            .map(|n| format!("  #{}", n + 1))
            .unwrap_or_default();
        writeln!(
            out,
            " {pin} {date}  {}  {}{turn}",
            clean(&s.key()),
            clean(&s.title)
        )?;
    }
    if hits.is_empty() && format == Format::Text {
        writeln!(
            out,
            "{}",
            if b.zh {
                "没有找到会话，可运行 ocs doctor 检查数据源"
            } else {
                "No sessions found. Run ocs doctor to check sources."
            }
        )?;
    }
    Ok(())
}

fn doctor(b: &Browser, format: Format) -> Result<i32> {
    let mut entries = vec![];
    for (&tool, r) in &b.reports {
        let count = b.sessions.iter().filter(|s| s.tool == tool).count();
        let source = b.cfg.source(tool);
        let exe = ops::executable(&b.cfg, tool);
        if format == Format::Json {
            entries.push(serde_json::json!({"tool":tool,"path":source,"binary":exe,"schema":r.schema,"sessions":count,"files":r.files,"scanned":r.scanned,"wal":r.wal,"warnings":r.warnings}));
        } else {
            println!(
                "{}  {}  · {count} sessions · {} sources · {} rescanned · WAL {}",
                tool.name(),
                r.schema,
                r.files,
                r.scanned,
                if r.wal { "active" } else { "—" }
            );
            println!(
                "  {}\n  CLI  {}",
                source.display(),
                exe.map(|p| p.display().to_string())
                    .unwrap_or_else(|| "not found".into())
            );
            for w in &r.warnings {
                println!("  ! {}", clean(w));
            }
        }
    }
    if format == Format::Json {
        json(
            &serde_json::json!({"providers":entries,"config":config::config_path(),"index":config::index_path(),"metadata":config::meta_path()}),
        )?;
    } else {
        println!(
            "Config  {}\nIndex   {}\nMeta    {}",
            config::config_path().display(),
            config::index_path().display(),
            config::meta_path().display()
        );
    }
    Ok(i32::from(!b.warnings.is_empty()))
}

fn emit(output: &Option<PathBuf>, text: &str) -> Result<()> {
    if let Some(path) = output {
        export_file(path, text)
    } else {
        writeln!(io::stdout().lock(), "{}", text.trim_end())?;
        Ok(())
    }
}

pub fn run() -> Result<i32> {
    let args = Args::parse();
    if let Some(Cmd::Completions { shell }) = args.command {
        clap_complete::generate(shell, &mut Args::command(), "ocs", &mut io::stdout());
        return Ok(0);
    }
    let cfg = Config::read()?;
    let format = if args.json {
        Format::Json
    } else {
        args.format.unwrap_or(Format::Text)
    };
    let action = args.show.is_some()
        || args.resume.is_some()
        || args.last.is_some()
        || !args.delete.is_empty()
        || args.list;
    ensure!(!action || args.command.is_none(), "Choose one command");
    ensure!(
        !args.fork || args.last.is_some() || args.resume.is_some(),
        "--fork requires --last or --resume"
    );
    ensure!(
        !args.print_cmd
            || args.last.is_some()
            || args.resume.is_some()
            || matches!(
                args.command,
                Some(Cmd::New { .. } | Cmd::Handoff { to: Some(_), .. })
            ),
        "--print-cmd requires a launch action"
    );
    if let Some(Cmd::New { tool, dir }) = &args.command {
        return ops::new_session(&cfg, *tool, dir, &args.preset, args.print_cmd);
    }
    let interactive = !action
        && args.command.is_none()
        && !args.json
        && args.format.is_none()
        && io::stdin().is_terminal()
        && io::stdout().is_terminal();
    let tools = sources(&args, interactive)?;
    let mut b = Browser::open(cfg, tools, args.project.as_deref(), args.current.is_some())?;
    if !interactive || args.tool.is_some() {
        b.tab = args.tool;
    }
    if interactive {
        ui::run(&mut b)?;
        return Ok(0);
    }
    if matches!(args.command, Some(Cmd::Doctor)) {
        return doctor(&b, format);
    }
    for w in &b.warnings {
        eprintln!("ocs: {}", clean(w));
    }
    match &args.command {
        Some(Cmd::Search { query }) => {
            let q = query.join(" ");
            let hits = if format == Format::Text {
                b.search(&q)?
            } else {
                b.ranked(&q)?
            };
            list(&b, &hits, format)?;
        }
        Some(Cmd::Stats { period }) => {
            let hits = b.ranked("")?;
            let stats = Stats::from_rows(hits.iter().map(|h| &b.sessions[h.index]), period);
            if format == Format::Json {
                json(&stats)?
            } else {
                println!("{}", stats.render(b.zh));
            }
        }
        Some(Cmd::Export { key, output }) => {
            let session = b.load(resolve(&b, key, false)?)?;
            let text = if format == Format::Json {
                serde_json::to_string_pretty(&session)?
            } else {
                ops::markdown(&session)
            };
            emit(output, &text)?;
        }
        Some(Cmd::Handoff {
            key,
            to,
            recent,
            changes,
            output,
        }) => {
            let session = b.load(resolve(&b, key, false)?)?;
            let prompt = ops::handoff(&session, *recent, *changes);
            if let Some(t) = to {
                return ops::send(&b.cfg, *t, &session, &prompt, &args.preset, args.print_cmd);
            }
            emit(output, &prompt)?;
        }
        Some(_) => unreachable!(),
        None => {
            if let Some(key) = &args.show {
                let s = b.load(resolve(&b, key, false)?)?;
                if format == Format::Json {
                    json(&s)?;
                } else {
                    let u = &s.usage;
                    println!("{} · {} messages · {} in / {} out · cache {} / {} · reasoning {} · USD {:.4}",clean(&s.key()),s.msg_count,u.input,u.output,u.cache_read,u.cache_write,u.reasoning,u.cost);
                    if !s.workspaces.is_empty() {
                        println!("{}", clean(&s.workspaces.join(" | ")));
                    }
                    print!("{}", ops::markdown(&s));
                }
            } else if !args.delete.is_empty() {
                let targets = args
                    .delete
                    .iter()
                    .map(|key| resolve(&b, key, true))
                    .collect::<Result<Vec<_>>>()?;
                if targets.iter().any(|&i| b.sessions[i].tool == Tool::Oc) {
                    eprintln!(
                        "{}",
                        if b.zh {
                            "OpenCode 官方删除命令也会删除所选会话的子会话。"
                        } else {
                            "OpenCode also deletes child sessions of each selected session."
                        }
                    );
                }
                for &i in &targets {
                    let s = &b.sessions[i];
                    ensure!(s.tool != Tool::Ag, "Antigravity deletion is unsupported");
                    eprintln!(
                        "{}  {}  {}",
                        clean(&s.key()),
                        clean(&s.title),
                        clean(&s.directory)
                    );
                }
                eprint!(
                    "{} [y/N] ",
                    if b.zh {
                        "确认删除以上会话？"
                    } else {
                        "Delete these sessions?"
                    }
                );
                io::stderr().flush()?;
                let mut reply = String::new();
                io::stdin().read_line(&mut reply)?;
                if !matches!(reply.trim().to_lowercase().as_str(), "y" | "yes") {
                    bail!("Cancelled");
                }
                println!("{}", b.act(Action::Delete(targets))?);
            } else if args.resume.is_some() || args.last.is_some() {
                let idx = if let Some(n) = args.last {
                    ensure!(n > 0, "N must be positive");
                    let mut hits = b.ranked("")?;
                    hits.sort_by_key(|h| h.index);
                    hits.get(n - 1)
                        .context("Session number out of range")?
                        .index
                } else {
                    resolve(&b, args.resume.as_deref().unwrap(), false)?
                };
                return ops::resume(&b.cfg, b.row(idx)?, args.fork, &args.preset, args.print_cmd);
            } else {
                let hits = if format == Format::Text {
                    b.search("")?
                } else {
                    b.ranked("")?
                };
                list(&b, &hits, format)?;
            }
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parser_is_consistent() {
        Args::command().debug_assert();
    }
}
