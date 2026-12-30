pub use crate::search::Hit;
use crate::{
    config::{self, Config},
    grouping,
    model::{Session, Tool},
    ops, providers, search,
    stats::Stats,
    store::index::{Index, Report},
};
use anyhow::{bail, ensure, Context, Result};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fs::OpenOptions,
    io::Write,
    path::Path,
};

#[derive(Debug)]
pub enum Action {
    Refresh,
    Rename(usize, String),
    Pin(usize),
    Tags(usize, Vec<String>),
    Note(usize, String),
    Delete(Vec<usize>),
    Copy(String),
    Export(usize, String),
    Resume(usize, bool, String),
    New(Tool, String, String),
    Handoff(usize, Option<Tool>, usize, bool, Option<String>),
}

pub struct Browser {
    pub cfg: Config,
    index: Index,
    pub sessions: Vec<Session>,
    pub warnings: Vec<String>,
    pub reports: BTreeMap<Tool, Report>,
    pub tab: Option<Tool>,
    pub current: bool,
    pub zh: bool,
    pub color: bool,
    pub theme: String,
    tools: Vec<Tool>,
    project: Option<String>,
    cwd: String,
}

impl Browser {
    pub fn open(
        cfg: Config,
        tools: Vec<Tool>,
        project: Option<&Path>,
        current: bool,
    ) -> Result<Self> {
        let mut browser = Self {
            index: Index::open(&config::index_path(), &config::meta_path())?,
            sessions: vec![],
            warnings: vec![],
            reports: BTreeMap::new(),
            tab: cfg.ui.tab()?,
            current,
            zh: cfg.ui.zh(),
            color: env::var_os("NO_COLOR").is_none() && cfg.ui.theme != "plain",
            theme: cfg.ui.theme.clone(),
            tools,
            project: project
                .map(std::path::absolute)
                .transpose()?
                .map(|p| p.display().to_string()),
            cwd: grouping::focus_dir(&env::current_dir()?, cfg.ui.group_by_git_root),
            cfg,
        };
        browser.refresh()?;
        Ok(browser)
    }

    fn refresh(&mut self) -> Result<()> {
        self.warnings.clear();
        self.reports.clear();
        let mut ready = Vec::new();
        for &tool in &self.tools {
            let report = match self.index.sync(&self.cfg, tool) {
                Ok(report) => {
                    ready.push(tool);
                    report
                }
                Err(err) => Report {
                    schema: "error".into(),
                    warnings: vec![format!("{err:#}")],
                    ..Default::default()
                },
            };
            self.warnings.extend(
                report
                    .warnings
                    .iter()
                    .map(|w| format!("{}: {w}", tool.name())),
            );
            self.reports.insert(tool, report);
        }
        self.sessions = self.index.summaries(&ready)?;
        if let Some(dir) = &self.project {
            self.sessions.retain(|s| {
                grouping::under(&s.directory, dir)
                    || s.workspaces.iter().any(|p| grouping::under(p, dir))
            });
        }
        grouping::assign(&mut self.sessions, self.cfg.ui.group_by_git_root);
        Ok(())
    }

    pub fn ranked(&self, query: &str) -> Result<Vec<Hit>> {
        search::search(
            &self.index,
            &self.sessions,
            self.tab,
            self.current.then_some(self.cwd.as_str()),
            query,
        )
    }

    pub fn search(&self, query: &str) -> Result<Vec<Hit>> {
        Ok(grouping::grouped(
            &self.sessions,
            self.ranked(query)?,
            |h| h.index,
        ))
    }

    pub fn row(&self, i: usize) -> Result<&Session> {
        self.sessions.get(i).context("Session no longer available")
    }

    pub fn load(&self, i: usize) -> Result<Session> {
        let mut s = self.row(i)?.clone();
        s.turns = self.index.turns(&s.key())?;
        Ok(s)
    }

    pub fn presets(&self, tool: Tool) -> Vec<String> {
        let mut names = vec!["default".into()];
        if let Some(map) = self.cfg.presets.get(tool.config_key()) {
            names.extend(map.keys().filter(|n| *n != "default").cloned());
        }
        names
    }

    pub fn stats(&self, indices: &[usize], period: &str) -> String {
        Stats::from_rows(indices.iter().filter_map(|i| self.sessions.get(*i)), period)
            .render(self.zh)
    }

    fn tr(&self, zh: &str, en: &str) -> String {
        if self.zh { zh } else { en }.to_owned()
    }

    pub fn act(&mut self, action: Action) -> Result<String> {
        let code = match action {
            Action::Refresh => {
                self.refresh()?;
                return Ok(self.tr("已刷新", "Refreshed"));
            }
            Action::Delete(indices) => {
                let targets: BTreeSet<_> = indices.into_iter().collect();
                ensure!(!targets.is_empty(), "Empty selection");
                for &i in &targets {
                    let s = self.row(i)?;
                    ensure!(
                        self.tab.is_none_or(|tool| s.tool == tool),
                        "Selection outside active tool"
                    );
                    ensure!(s.tool != Tool::Ag, "Antigravity deletion is unsupported");
                }
                let mut errors = Vec::new();
                for &i in &targets {
                    let s = self.row(i)?;
                    if let Err(e) =
                        ops::delete(&self.cfg, s).and_then(|_| self.index.invalidate(&s.path))
                    {
                        errors.push(format!("{}: {e:#}", s.key()));
                    }
                }
                self.refresh()?;
                ensure!(errors.is_empty(), "{}", errors.join(" | "));
                return Ok(format!(
                    "{} {}",
                    self.tr("已删除", "Deleted"),
                    targets.len()
                ));
            }
            Action::Rename(i, title) if self.row(i)?.tool == Tool::Oc => {
                let s = self.row(i)?;
                ensure!(
                    s.path == self.cfg.source(Tool::Oc),
                    "OpenCode source changed. Refresh first."
                );
                providers::rename_opencode(s, &title)?;
                self.index.invalidate(&s.path)?;
                self.refresh()?;
                return Ok(self.tr("已重命名", "Renamed"));
            }
            Action::Rename(i, _) | Action::Pin(i) | Action::Tags(i, _) | Action::Note(i, _) => {
                let s = self.row(i)?;
                let mut meta = s.meta.clone();
                match action {
                    Action::Rename(_, value) => {
                        ensure!(!value.trim().is_empty(), "Empty title");
                        meta.custom_title = value;
                    }
                    Action::Pin(_) => meta.pinned = !meta.pinned,
                    Action::Tags(_, value) => meta.tags = value,
                    Action::Note(_, value) => meta.note = value,
                    _ => unreachable!(),
                }
                self.index.meta.save(&s.key(), &meta)?;
                let s = &mut self.sessions[i];
                if !meta.custom_title.is_empty() {
                    s.title.clone_from(&meta.custom_title);
                }
                s.meta = meta;
                return Ok(self.tr("已保存", "Saved"));
            }
            Action::Copy(text) => {
                ops::copy(&text)?;
                return Ok(self.tr("已复制", "Copied"));
            }
            Action::Export(i, path) => {
                export_file(Path::new(&path), &ops::markdown(&self.load(i)?))?;
                return Ok(format!("{} {path}", self.tr("已导出", "Exported")));
            }
            Action::New(tool, dir, preset) => {
                ops::new_session(&self.cfg, tool, &dir, &preset, false)?
            }
            Action::Resume(i, fork, preset) => {
                ops::resume(&self.cfg, self.row(i)?, fork, &preset, false)?
            }
            Action::Handoff(i, target, recent, changes, path) => {
                let s = self.load(i)?;
                let prompt = ops::handoff(&s, recent, changes);
                if let Some(tool) = target {
                    ops::send(&self.cfg, tool, &s, &prompt, "default", false)?
                } else if let Some(path) = path {
                    export_file(Path::new(&path), &prompt)?;
                    return Ok(format!("{} {path}", self.tr("已导出", "Exported")));
                } else {
                    ops::copy(&prompt)?;
                    return Ok(self.tr("已复制接力内容", "Handoff copied"));
                }
            }
        };
        self.refresh()?;
        if code != 0 {
            bail!("CLI exit code {code}");
        }
        Ok(self.tr("已返回", "Session closed"))
    }
}

/// Refuse to overwrite a transcript, symlink or any other existing file.
pub fn export_file(path: &Path, text: &str) -> Result<()> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .with_context(|| path.display().to_string())?;
    file.write_all(text.as_bytes())?;
    Ok(())
}
