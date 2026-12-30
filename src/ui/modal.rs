use super::{
    app::Areas,
    input::Editor,
    list_pane::visible_start,
    preview_pane::{code_blocks, wrap},
    stats_view::Stats,
    theme::{clean, clip, tr, Theme},
};
use crate::{
    browser::{Action, Browser},
    model::Tool,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    layout::Rect,
    style::Modifier,
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear},
    Frame,
};

pub(super) enum Field {
    Rename(usize),
    Tags(usize),
    Note(usize),
    File(usize, usize, bool),
    Export(usize),
}

impl Field {
    fn label(&self, zh: bool) -> &'static str {
        match self {
            Self::Rename(_) => tr(zh, "重命名会话", "Rename session"),
            Self::Tags(_) => tr(zh, "标签（逗号分隔）", "Tags (comma-separated)"),
            Self::Note(_) => tr(zh, "备注", "Note"),
            Self::File(..) => tr(zh, "导出 Markdown 文件路径", "Markdown file path"),
            Self::Export(_) => tr(
                zh,
                "导出完整对话（含活动摘要）",
                "Export full Markdown including activity",
            ),
        }
    }

    fn submit(&self, value: &str) -> Option<Action> {
        let value = value.trim();
        match *self {
            Self::Rename(i) if !value.is_empty() => Some(Action::Rename(i, value.into())),
            Self::Tags(i) => Some(Action::Tags(
                i,
                value
                    .split([',', '，'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect(),
            )),
            Self::Note(i) => Some(Action::Note(i, value.into())),
            Self::Export(i) if !value.is_empty() => Some(Action::Export(i, value.into())),
            Self::File(i, n, changes) if !value.is_empty() => {
                Some(Action::Handoff(i, None, n, changes, Some(value.into())))
            }
            _ => None,
        }
    }
}

pub(super) enum Choice {
    New(String),
    Resume(usize),
    Launch(Tool, String),
    Handoff {
        index: usize,
        digits: String,
        changes: bool,
    },
    Code(Vec<String>),
}

pub(super) enum Modal {
    Edit(Field, Editor),
    Delete {
        targets: Vec<usize>,
        offset: usize,
    },
    Help(usize),
    Stats(Stats),
    Choose {
        kind: Choice,
        labels: Vec<String>,
        selected: usize,
    },
}

pub(super) enum Outcome {
    Stay,
    Close,
    Replace(Modal),
    Run(Action),
}

fn tools() -> Vec<String> {
    Tool::ALL.map(|tool| tool.name().into()).to_vec()
}

impl Modal {
    pub fn edit(field: Field, value: &str) -> Self {
        Self::Edit(field, Editor::new(value))
    }

    pub fn choose(kind: Choice, labels: Vec<String>) -> Self {
        Self::Choose {
            kind,
            labels,
            selected: 0,
        }
    }

    pub fn preset(browser: &Browser, kind: Choice, tool: Tool) -> Self {
        let mut presets = browser.presets(tool);
        presets.retain(|name| name != "default");
        presets.insert(0, "default".into());
        Self::choose(kind, presets)
    }

    pub fn new_session(path: String) -> Self {
        Self::choose(Choice::New(path), tools())
    }

    pub fn handoff(index: usize, zh: bool) -> Self {
        let mut labels = vec![
            tr(zh, "复制 Markdown 到剪贴板", "Copy Markdown to clipboard").into(),
            tr(zh, "导出 Markdown 文件", "Save Markdown file").into(),
        ];
        labels.extend(tools());
        Self::choose(
            Choice::Handoff {
                index,
                digits: String::new(),
                changes: false,
            },
            labels,
        )
    }

    pub fn code(answer: &str) -> Option<Self> {
        let blocks = code_blocks(answer);
        if blocks.is_empty() {
            return None;
        }
        let labels = blocks
            .iter()
            .enumerate()
            .map(|(i, s)| format!("{}  {}", i + 1, s.lines().next().unwrap_or_default()))
            .collect();
        Some(Self::choose(Choice::Code(blocks), labels))
    }

    pub fn navigate(&mut self, delta: isize) {
        let offset = match self {
            Self::Delete { offset, .. } | Self::Help(offset) => offset,
            Self::Stats(stats) => &mut stats.offset,
            Self::Choose {
                labels, selected, ..
            } => {
                *selected = selected
                    .saturating_add_signed(delta)
                    .min(labels.len().saturating_sub(1));
                return;
            }
            _ => return,
        };
        *offset = offset.saturating_add_signed(delta);
    }

    pub fn key(&mut self, key: KeyEvent, browser: &Browser) -> Outcome {
        use KeyCode::*;
        if key.code == Esc {
            return Outcome::Close;
        }
        if let Self::Edit(field, editor) = self {
            if key.code == Enter {
                return field
                    .submit(&editor.text)
                    .map_or(Outcome::Stay, Outcome::Run);
            }
            editor.key(key);
            return Outcome::Stay;
        }
        match key.code {
            Up | Char('k') | BackTab => self.navigate(-1),
            Down | Char('j') => self.navigate(1),
            PageUp => self.navigate(-8),
            PageDown => self.navigate(8),
            Char('q') => return Outcome::Close,
            _ => {}
        }
        match self {
            Self::Delete { targets, .. } => {
                if key.code == Char('y') && key.modifiers == KeyModifiers::NONE {
                    return Outcome::Run(Action::Delete(targets.clone()));
                }
                if key.code == Char('n') {
                    return Outcome::Close;
                }
            }
            Self::Stats(stats) => match key.code {
                Left => stats.cycle(browser, false),
                Right | Tab => stats.cycle(browser, true),
                Char('s') => return Outcome::Close,
                _ => {}
            },
            Self::Help(_) if key.code == Char('?') => return Outcome::Close,
            Self::Choose {
                kind,
                labels,
                selected,
            } => {
                if let Choice::Handoff {
                    digits, changes, ..
                } = kind
                {
                    match key.code {
                        Char(c @ '0'..='9') if digits.len() < 6 => digits.push(c),
                        Backspace => {
                            digits.pop();
                        }
                        Char('d') => *changes = !*changes,
                        _ => {}
                    }
                }
                if key.code == Tab {
                    *selected = (*selected + 1) % labels.len();
                }
                if key.code != Enter {
                    return Outcome::Stay;
                }
                let n = *selected;
                return match kind {
                    Choice::New(path) => {
                        let tool = Tool::ALL[n];
                        Outcome::Replace(Self::preset(
                            browser,
                            Choice::Launch(tool, path.clone()),
                            tool,
                        ))
                    }
                    Choice::Launch(tool, path) => {
                        Outcome::Run(Action::New(*tool, path.clone(), labels[n].clone()))
                    }
                    Choice::Resume(i) => Outcome::Run(Action::Resume(*i, false, labels[n].clone())),
                    Choice::Handoff {
                        index,
                        digits,
                        changes,
                    } => {
                        let last = digits.parse().unwrap_or(5);
                        if n == 1 {
                            Outcome::Replace(Self::edit(Field::File(*index, last, *changes), ""))
                        } else {
                            let tool = n.checked_sub(2).map(|i| Tool::ALL[i]);
                            Outcome::Run(Action::Handoff(*index, tool, last, *changes, None))
                        }
                    }
                    Choice::Code(blocks) => Outcome::Run(Action::Copy(blocks[n].clone())),
                };
            }
            _ => {}
        }
        Outcome::Stay
    }
}

fn help(zh: bool, t: Theme, width: usize) -> Vec<Line<'static>> {
    let mut lines = vec![];
    for (key, cn, en) in [
        (
            "/",
            "搜索 · Enter 确认 · Esc 清空",
            "Search · Enter apply · Esc clear",
        ),
        (
            "",
            "tool:ag  dir:ocs  tag:bug  >7d",
            "tool:ag  dir:ocs  tag:bug  >7d",
        ),
        ("Tab  1–5", "切换工具", "Switch tools"),
        (
            "F6",
            "切换项目与会话的时间顺序",
            "Toggle project and session order",
        ),
        (
            "← → Enter",
            "项目行收起 / 展开 / 切换",
            "Project row: close / open / toggle",
        ),
        (
            "",
            "收起时取消组内勾选",
            "Collapsing a project unmarks its sessions",
        ),
        (
            "",
            "右键操作菜单 · 拖动分隔线或滚动条",
            "Right-click menu · drag divider or scrollbar",
        ),
        (
            "",
            "点击消息或代码块旁的复制按钮",
            "Click Copy beside a message or code block",
        ),
        (
            "c  F5",
            "当前项目 / 刷新索引",
            "Current project / refresh index",
        ),
        ("↑↓  j/k", "选择会话或提问", "Select session or question"),
        ("→  ←", "查看对话 / 返回", "Open conversation / back"),
        (
            "PgUp PgDn",
            "滚动预览（Ctrl+U / D）",
            "Scroll preview (Ctrl+U / D)",
        ),
        (
            "v  i",
            "全屏预览 / 工具和推理摘要",
            "Full preview / tools and reasoning",
        ),
        ("Enter  o", "续接 / 选启动预设", "Resume / select preset"),
        ("Ctrl+E", "分叉续接", "Fork and resume"),
        (
            "n  h",
            "新建会话 / 接力或导出",
            "New session / handoff or export",
        ),
        ("s", "统计 · ←→ 切换日周月", "Usage · ←→ day, week, month"),
        ("r  Ctrl+R", "重命名", "Rename"),
        ("p  t  m", "置顶 / 编辑标签 / 备注", "Pin / tags / note"),
        (
            "Space  Del",
            "多选 / 删除（y 确认）",
            "Mark / delete (y confirms)",
        ),
        ("Ctrl+Y", "复制会话 ID", "Copy session ID"),
        (
            "y  b",
            "复制当前回答 / 选择代码块",
            "Copy answer / choose code block",
        ),
        (
            "F8",
            "终端选字 / 应用鼠标",
            "Terminal selection / app mouse",
        ),
        ("Esc  q", "返回 / 退出", "Back / quit"),
    ] {
        wrap(
            Line::from(vec![
                Span::styled(format!("{key:<12}"), t.blue),
                Span::raw(tr(zh, cn, en)),
            ]),
            width,
            &mut lines,
        );
    }
    lines
}

pub(super) fn draw(
    frame: &mut Frame,
    modal: &mut Modal,
    sessions: &[crate::model::Session],
    zh: bool,
    t: Theme,
    areas: &mut Areas,
) {
    let screen = frame.area();
    let (max_w, max_h) = match modal {
        Modal::Stats(_) => (110, 40),
        Modal::Delete { .. } => (82, 18),
        Modal::Help(_) => (62, 23),
        Modal::Choose { .. } => (68, 13),
        Modal::Edit(..) => (68, 5),
    };
    let w = max_w.min(screen.width.saturating_sub(2));
    let h = max_h.min(screen.height);
    if h < 4 || w < 10 {
        return;
    }
    let area = Rect::new((screen.width - w) / 2, (screen.height - h) / 2, w, h);
    let width = (w - 4) as usize;
    let mut body = Rect::new(area.x + 2, area.y + 1, w - 4, h - 3);
    frame.render_widget(Clear, area);
    frame.buffer_mut().set_style(area, t.surface);
    let mut footer = tr(zh, "↑↓ 滚动 · Esc 返回", "↑↓ scroll · Esc back");
    let mut title_style = t.blue;
    let mut lines = Vec::new();
    let mut offset = None;
    let mut start = 0;
    let title = match modal {
        Modal::Edit(field, editor) => {
            footer = tr(
                zh,
                "Enter 保存 · Ctrl+U 清空 · Esc 取消",
                "Enter save · Ctrl+U clear · Esc cancel",
            );
            editor.draw(frame, body, true);
            field.label(zh).to_owned()
        }
        Modal::Delete {
            targets,
            offset: pos,
        } => {
            title_style = t.danger;
            offset = Some(pos);
            footer = tr(
                zh,
                "y 确认删除 · Esc 取消",
                "y confirm deletion · Esc cancel",
            );
            for &i in targets.iter() {
                let s = &sessions[i];
                wrap(
                    Line::styled(format!("{}  {}", s.tool.name(), clean(&s.title)), t.amber),
                    width,
                    &mut lines,
                );
                wrap(Line::styled(clean(&s.key()), t.muted), width, &mut lines);
            }
            format!(
                "{} {} ",
                tr(zh, "确认删除会话", "Delete sessions"),
                targets.len()
            )
        }
        Modal::Help(pos) => {
            offset = Some(pos);
            lines = help(zh, t, width);
            tr(zh, "快捷键", "Shortcuts").to_owned()
        }
        Modal::Stats(stats) => {
            footer = tr(
                zh,
                "←→ 切换日周月 · ↑↓ 滚动 · Esc 返回",
                "←→ period · ↑↓ scroll · Esc back",
            );
            lines = stats.lines(t, width);
            let heading = stats.title(zh);
            offset = Some(&mut stats.offset);
            heading
        }
        Modal::Choose {
            kind,
            labels,
            selected,
        } => {
            footer = tr(
                zh,
                "↑↓ 选择 · Enter 确认 · Esc 取消",
                "↑↓ choose · Enter confirm · Esc cancel",
            );
            let (name, hint) = match kind {
                Choice::New(path) => (
                    tr(zh, "新建会话", "New session").to_owned(),
                    vec![clean(path)],
                ),
                Choice::Resume(_) => (tr(zh, "启动预设", "Resume with preset").to_owned(), vec![]),
                Choice::Launch(tool, path) => (
                    format!("{} · {}", tool.name(), tr(zh, "启动预设", "Launch preset")),
                    vec![clean(path)],
                ),
                Choice::Code(_) => (tr(zh, "复制代码块", "Copy code block").to_owned(), vec![]),
                Choice::Handoff {
                    digits, changes, ..
                } => {
                    let n = if digits.is_empty() {
                        "5"
                    } else {
                        digits.as_str()
                    };
                    let flag = if *changes { "[x]" } else { "[ ]" };
                    (
                        tr(zh, "接力与导出", "Handoff & export").to_owned(),
                        vec![
                            format!(
                                "{} {n}   d {flag} {}",
                                tr(zh, "最近轮数", "Recent turns"),
                                tr(zh, "变更摘要", "Include changes")
                            ),
                            tr(
                                zh,
                                "输入数字修改轮数，0 表示全部提问和最后回复",
                                "Type N · 0 for all questions and the last reply",
                            )
                            .to_owned(),
                        ],
                    )
                }
            };
            for line in hint {
                if body.height < 2 {
                    break;
                }
                frame.render_widget(
                    Line::styled(clip(&line, width), t.amber),
                    Rect::new(body.x, body.y, body.width, 1),
                );
                body.y += 1;
                body.height -= 1;
            }
            start = visible_start(0, *selected, body.height.into(), labels.len());
            areas.choices = Rect::new(
                body.x,
                body.y,
                body.width,
                usize::from(body.height).min(labels.len().saturating_sub(start)) as u16,
            );
            areas.choice_start = start;
            for (i, label) in labels.iter().enumerate() {
                let prefix = if i == *selected { "▸ " } else { "  " };
                lines.push(Line::styled(
                    format!("{prefix}{}", clean(label)),
                    if i == *selected {
                        t.selected
                    } else {
                        Default::default()
                    },
                ));
            }
            name
        }
    };
    if let Some(pos) = offset {
        *pos = (*pos).min(lines.len().saturating_sub(body.height as usize));
        start = *pos;
    }
    for (i, line) in lines
        .into_iter()
        .skip(start)
        .take(body.height.into())
        .enumerate()
    {
        frame.render_widget(line, Rect::new(body.x, body.y + i as u16, body.width, 1));
    }
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(title_style)
        .title(Span::styled(
            format!(" {title} "),
            title_style.add_modifier(Modifier::BOLD),
        ));
    frame.render_widget(block, area);
    areas.close = Rect::new(area.right() - 4, area.y, 3, 1);
    frame.render_widget(Line::styled(" × ", t.amber), areas.close);
    frame.render_widget(
        Line::styled(clip(footer, width), t.muted),
        Rect::new(area.x + 2, area.bottom() - 2, w - 4, 1),
    );
}
