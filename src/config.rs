use crate::model::Tool;
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::{collections::BTreeMap, env, fs, path::PathBuf};

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ui {
    pub lang: String,
    pub default_tab: String,
    pub group_by_git_root: bool,
    pub theme: String,
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            lang: "auto".into(),
            default_tab: "all".into(),
            group_by_git_root: true,
            theme: "default".into(),
        }
    }
}

impl Ui {
    pub fn zh(&self) -> bool {
        match self.lang.as_str() {
            "zh" => true,
            "en" => false,
            _ => ["LC_ALL", "LC_MESSAGES", "LANG"]
                .into_iter()
                .filter_map(|key| env::var(key).ok())
                .find(|v| !v.is_empty())
                .map(|v| v.to_ascii_lowercase().starts_with("zh"))
                .unwrap_or_else(|| sys_locale::get_locale().is_some_and(|l| l.starts_with("zh"))),
        }
    }

    pub fn tab(&self) -> Result<Option<Tool>> {
        match self.default_tab.as_str() {
            "all" => Ok(None),
            t => Ok(Some(t.parse().map_err(anyhow::Error::msg)?)),
        }
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub ui: Ui,
    pub paths: BTreeMap<String, String>,
    pub binaries: BTreeMap<String, String>,
    pub presets: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    pub ag_resume: Vec<String>,
    pub ag_prompt: Vec<String>,
}

fn home() -> PathBuf {
    env::home_dir().unwrap_or_default()
}

fn variable(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn xdg(kind: &str, fallback: &str) -> PathBuf {
    variable(&format!("XDG_{kind}_HOME")).unwrap_or_else(|| home().join(fallback))
}

pub fn config_path() -> PathBuf {
    variable("OCS_CONFIG").unwrap_or_else(|| xdg("CONFIG", ".config").join("ocs/config.toml"))
}

pub fn index_path() -> PathBuf {
    variable("OCS_CACHE_DIR")
        .unwrap_or_else(|| xdg("CACHE", ".cache").join("ocs"))
        .join("index.db")
}

pub fn meta_path() -> PathBuf {
    variable("OCS_DATA_DIR")
        .unwrap_or_else(|| xdg("DATA", ".local/share").join("ocs"))
        .join("meta.db")
}

impl Config {
    pub fn read() -> Result<Self> {
        let path = config_path();
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e).with_context(|| path.display().to_string()),
        };
        let cfg: Self = toml::from_str(&text).with_context(|| path.display().to_string())?;
        cfg.ui.tab()?;
        if !matches!(cfg.ui.lang.as_str(), "zh" | "en" | "auto") {
            bail!("ui.lang must be zh, en or auto")
        }
        if !matches!(cfg.ui.theme.as_str(), "default" | "light" | "plain") {
            bail!("ui.theme must be default, light or plain")
        }
        for key in cfg
            .paths
            .keys()
            .chain(cfg.binaries.keys())
            .chain(cfg.presets.keys())
        {
            if !Tool::ALL.iter().any(|tool| tool.config_key() == key) {
                bail!("Unknown tool in config: {key}")
            }
        }
        Ok(cfg)
    }

    /// Configuration always points to the tool's data root, not the ocs index.
    pub fn source(&self, tool: Tool) -> PathBuf {
        if tool == Tool::Oc
            && self.paths.get("opencode").is_none_or(String::is_empty)
            && variable("OPENCODE_DATA").is_none()
        {
            if let Some(db) = variable("OPENCODE_DB") {
                return db;
            }
        }
        let (key, suffix) = match tool {
            Tool::Oc => ("OPENCODE_DATA", "opencode.db"),
            Tool::Cc => ("CLAUDE_CONFIG_DIR", "projects"),
            Tool::Cx => ("CODEX_HOME", "sessions"),
            Tool::Ag => ("ANTIGRAVITY_DATA", "conversation_summaries.db"),
        };
        let root = self
            .paths
            .get(tool.config_key())
            .filter(|p| !p.is_empty())
            .map(|p| {
                p.strip_prefix("~/")
                    .map(|s| home().join(s))
                    .unwrap_or_else(|| PathBuf::from(p))
            })
            .or_else(|| variable(key))
            .unwrap_or_else(|| match tool {
                Tool::Oc => xdg("DATA", ".local/share").join("opencode"),
                Tool::Cc => home().join(".claude"),
                Tool::Cx => home().join(".codex"),
                Tool::Ag => {
                    let ag = home().join(".gemini/antigravity");
                    let cli = home().join(".gemini/antigravity-cli");
                    if !ag.join(suffix).exists() && cli.join(suffix).exists() {
                        cli
                    } else {
                        ag
                    }
                }
            });
        if root.file_name().is_some_and(|n| n == suffix)
            || (matches!(tool, Tool::Oc | Tool::Ag) && root.is_file())
        {
            root
        } else {
            root.join(suffix)
        }
    }

    pub fn binary(&self, tool: Tool) -> String {
        self.binaries
            .get(tool.config_key())
            .cloned()
            .unwrap_or_else(|| {
                if tool == Tool::Ag {
                    "agy"
                } else {
                    tool.config_key()
                }
                .to_owned()
            })
    }

    pub fn preset(&self, tool: Tool, name: &str) -> Result<Vec<String>> {
        match self
            .presets
            .get(tool.config_key())
            .and_then(|m| m.get(name))
        {
            Some(args) => Ok(args.clone()),
            None if name == "default" => Ok(Vec::new()),
            _ => bail!("Unknown {} preset: {name}", tool.name()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_roots_tabs_and_argv() {
        let c: Config = toml::from_str(
            r#"
            [ui]
            default_tab = "ag"
            [paths]
            claude = "test roots/claude"
            [presets.codex]
            local = ["--model", "hello world"]
        "#,
        )
        .unwrap();
        assert_eq!(c.ui.tab().unwrap(), Some(Tool::Ag));
        assert_eq!(
            c.source(Tool::Cc),
            PathBuf::from("test roots/claude/projects")
        );
        assert_eq!(
            c.preset(Tool::Cx, "local").unwrap(),
            ["--model", "hello world"]
        );
        assert!(c.preset(Tool::Cx, "missing").is_err());
    }
}
