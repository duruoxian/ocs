use serde::{Deserialize, Serialize};
use std::{path::PathBuf, str::FromStr};

#[derive(
    Clone, Copy, Debug, Default, Eq, PartialEq, Hash, Ord, PartialOrd, Deserialize, Serialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    #[default]
    Oc,
    Cc,
    Cx,
    Ag,
}

impl Tool {
    pub const ALL: [Self; 4] = [Self::Oc, Self::Cc, Self::Cx, Self::Ag];

    pub fn id(self) -> &'static str {
        match self {
            Self::Oc => "oc",
            Self::Cc => "cc",
            Self::Cx => "cx",
            Self::Ag => "ag",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Oc => "OpenCode",
            Self::Cc => "Claude Code",
            Self::Cx => "Codex",
            Self::Ag => "Antigravity",
        }
    }

    pub fn config_key(self) -> &'static str {
        match self {
            Self::Oc => "opencode",
            Self::Cc => "claude",
            Self::Cx => "codex",
            Self::Ag => "antigravity",
        }
    }
}

impl FromStr for Tool {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let name = s.to_ascii_lowercase();
        Self::ALL
            .into_iter()
            .find(|t| name == t.id() || name == t.config_key())
            .ok_or_else(|| format!("Unknown tool {s:?} (oc, cc, cx, ag)"))
    }
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct Usage {
    pub input: i64,
    pub output: i64,
    pub reasoning: i64,
    pub cache_read: i64,
    pub cache_write: i64,
    pub cost: f64,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct Turn {
    pub user: String,
    pub assistant: String,
    pub details: String,
    pub model: String,
    pub time: i64,
    #[serde(default)]
    pub reply_time: i64,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct Meta {
    pub custom_title: String,
    pub pinned: bool,
    pub tags: Vec<String>,
    pub note: String,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub tool: Tool,
    pub id: String,
    pub title: String,
    pub directory: String,
    pub workspaces: Vec<String>,
    pub worktree: String,
    pub project_name: String,
    pub path: PathBuf,
    pub source_table: String,
    pub model: String,
    pub agent: String,
    pub created: i64,
    pub updated: i64,
    pub additions: i64,
    pub deletions: i64,
    pub files: i64,
    pub usage: Usage,
    pub msg_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub turns: Vec<Turn>,
    #[serde(default)]
    pub meta: Meta,
    pub group: String,
}

impl Session {
    pub fn key(&self) -> String {
        format!("{}:{}", self.tool.id(), self.id)
    }
}
