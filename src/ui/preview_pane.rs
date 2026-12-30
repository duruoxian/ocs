use super::{
    app::App,
    theme::{clean, tr, Theme},
};
use crate::{
    model::{Session, Tool},
    search::Query,
};
use chrono::{DateTime, Local};
use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders},
    Frame,
};
use unicode_width::UnicodeWidthStr;

#[derive(Default)]
pub(super) struct Preview {
    lines: Vec<Line<'static>>,
    width: u16,
    pub top: usize,
}

impl Preview {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn scroll(&mut self, delta: isize) {
        self.top = self.top.saturating_add_signed(delta);
    }
}

/// Wrap once per selection/resize so scrolling long answers only paints visible rows.
/// Group adjacent graphemes with the same style to avoid a Span allocation per character.
pub(super) fn wrap(line: Line<'_>, width: usize, out: &mut Vec<Line<'static>>) {
    let mut spans = Vec::new();
    let mut text = String::new();
    let mut prev = Style::default();
    let mut col = 0;
    for g in line.styled_graphemes(Style::default()) {
        let w = g.symbol.width();
        let split = col > 0 && col + w > width;
        if (split || g.style != prev) && !text.is_empty() {
            spans.push(Span::styled(std::mem::take(&mut text), prev));
        }
        if split {
            out.push(Line::from(std::mem::take(&mut spans)));
            col = 0;
        }
        text.push_str(g.symbol);
        prev = g.style;
        col += w;
    }
    if !text.is_empty() {
        spans.push(Span::styled(text, prev));
    }
    out.push(Line::from(spans));
}

fn highlights(text: &str, phrase: &str, style: Style, matched: Style) -> Vec<Span<'static>> {
    if phrase.is_empty() {
        return vec![Span::styled(text.to_owned(), style)];
    }
    // ASCII folding preserves UTF-8 byte offsets, including those of CJK search terms.
    let folded = text.to_ascii_lowercase();
    let mut spans = Vec::new();
    let mut pos = 0;
    for (i, found) in folded.match_indices(phrase) {
        if i > pos {
            spans.push(Span::styled(text[pos..i].to_owned(), style));
        }
        pos = i + found.len();
        spans.push(Span::styled(text[i..pos].to_owned(), matched));
    }
    spans.push(Span::styled(text[pos..].to_owned(), style));
    spans
}

fn fence(s: &str) -> Option<&'static str> {
    let trimmed = s.trim_start();
    if trimmed.starts_with("~~~") {
        Some("~~~")
    } else if trimmed.starts_with("```") {
        Some("```")
    } else {
        None
    }
}

pub(super) fn code_blocks(text: &str) -> Vec<String> {
    let mut marker = None;
    let mut lines = Vec::new();
    let mut blocks = Vec::new();
    for line in text.lines() {
        if let Some(m) = marker {
            if line.trim() == m {
                if !lines.is_empty() {
                    blocks.push(lines.join("\n"));
                }
                marker = None;
                lines.clear();
            } else {
                lines.push(line);
            }
        } else {
            marker = fence(line);
        }
    }
    if !lines.is_empty() {
        blocks.push(lines.join("\n"));
    }
    blocks
}

struct Document {
    lines: Vec<Line<'static>>,
    width: usize,
    phrase: String,
    theme: Theme,
}

impl Document {
    fn add(&mut self, style: Style, text: &str) {
        wrap(
            Line::styled(clean(text), style),
            self.width,
            &mut self.lines,
        );
    }

    fn body(&mut self, value: &str, style: Style) {
        let t = self.theme;
        let mut code = None;
        for raw in value.lines() {
            let line = clean(&raw.replace('\t', "    "));
            let base = if let Some(m) = code {
                if line.trim() == m {
                    code = None;
                    t.muted
                } else {
                    t.green
                }
            } else if let Some(m) = fence(&line) {
                code = Some(m);
                t.muted
            } else if line.starts_with('#') {
                t.amber.add_modifier(Modifier::BOLD)
            } else if line.starts_with('>') {
                t.muted.add_modifier(Modifier::ITALIC)
            } else {
                style
            };
            let mut spans = vec![];
            if code.is_none()
                && fence(&line).is_none()
                && line.contains('`')
                && !self.phrase.contains('`')
            {
                for (i, s) in line.split('`').enumerate() {
                    if i > 0 {
                        spans.push(Span::styled("`", t.muted));
                    }
                    spans.extend(highlights(
                        s,
                        &self.phrase,
                        if i % 2 == 1 { t.green } else { base },
                        t.matched,
                    ));
                }
            } else {
                spans = highlights(&line, &self.phrase, base, t.matched);
            }
            wrap(Line::from(spans), self.width, &mut self.lines);
        }
    }

    fn metadata(&mut self, s: &Session, zh: bool) {
        let t = self.theme;
        self.add(Style::default().add_modifier(Modifier::BOLD), &s.title);
        self.add(t.muted, &s.key());
        self.add(t.amber, &s.directory);
        for path in &s.workspaces {
            if path != &s.directory {
                self.add(t.amber, path);
            }
        }
        if !s.meta.tags.is_empty() {
            self.add(t.blue, &format!("#{}", s.meta.tags.join("  #")));
        }
        if !s.meta.note.is_empty() {
            self.add(Style::default(), &s.meta.note);
        }
        let stamp = |ms| {
            DateTime::from_timestamp_millis(ms)
                .filter(|_| ms > 0)
                .map(|ts| {
                    ts.with_timezone(&Local)
                        .format("%Y-%m-%d %H:%M")
                        .to_string()
                })
                .unwrap_or_default()
        };
        let info = [s.model.clone(), s.agent.clone(), stamp(s.updated)];
        let info = info
            .into_iter()
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join("  ·  ");
        if !info.is_empty() {
            self.add(t.muted, &info);
        }
        let u = &s.usage;
        if [u.input, u.output, u.cache_read, u.cache_write, u.reasoning]
            .iter()
            .any(|&n| n > 0)
            || u.cost > 0.
        {
            self.add(
                t.muted,
                &format!(
                    "↑{}  ↓{}  {} {}  {} {}/{}  ${:.4}",
                    u.input,
                    u.output,
                    tr(zh, "推理", "reason"),
                    u.reasoning,
                    tr(zh, "缓存", "cache"),
                    u.cache_read,
                    u.cache_write,
                    u.cost
                ),
            );
        }
        if s.files != 0 || s.additions != 0 || s.deletions != 0 {
            self.add(
                t.green,
                &format!(
                    "+{}  −{}  {} {}",
                    s.additions,
                    s.deletions,
                    s.files,
                    tr(zh, "个文件", "files")
                ),
            );
        }
    }
}

fn build(app: &App, sessions: &[Session], width: u16, zh: bool, t: Theme) -> Preview {
    let phrase = Query::parse(&app.query.text)
        .unwrap_or_default()
        .text
        .to_ascii_lowercase();
    let mut doc = Document {
        lines: Vec::new(),
        width: width.into(),
        phrase,
        theme: t,
    };
    let mut anchor = None;
    if let Some(group) = app.group() {
        doc.add(t.amber, &sessions[group[0].index].group);
        doc.add(
            t.muted,
            tr(
                zh,
                "按 n 在此项目新建会话",
                "Press n to start a session here",
            ),
        );
        doc.add(t.muted, "");
        for tool in Tool::ALL {
            let n = group
                .iter()
                .filter(|hit| sessions[hit.index].tool == tool)
                .count();
            if n > 0 {
                doc.add(t.brand(tool), &format!("{}  ·  {n}", tool.name()));
            }
        }
        doc.add(t.muted, "");
        for hit in group {
            let s = &sessions[hit.index];
            doc.add(t.brand(s.tool), &format!("{}   {}", s.tool.id(), s.title));
        }
    } else if let Some(index) = app.index() {
        let s = &sessions[index];
        if app.turn.is_none() {
            doc.metadata(s, zh);
        }
        if let (Some(full), Some(i)) = (app.loaded(), app.active_turn()) {
            let turn = &full.turns[i];
            let matched = app.hit().and_then(|h| h.turn) == Some(i);
            if app.turn.is_none() {
                doc.add(t.blue, "");
            }
            let start = doc.lines.len();
            let label = if matched {
                tr(zh, "命中", "Match")
            } else {
                tr(zh, "提问", "You")
            };
            doc.add(
                t.blue.add_modifier(Modifier::BOLD),
                &format!("{label}  {} / {}", i + 1, full.turns.len()),
            );
            doc.body(&turn.user, t.blue);
            if app.details && !turn.details.is_empty() {
                doc.add(t.amber, tr(zh, "工具 / 推理", "Tools / reasoning"));
                doc.body(&turn.details, t.muted);
            }
            doc.add(t.pink, "");
            doc.add(
                t.pink.add_modifier(Modifier::BOLD),
                &format!("AI   {}", turn.model),
            );
            if turn.assistant.is_empty() {
                doc.add(t.muted, tr(zh, "暂无文本回复", "No text reply"));
            } else {
                doc.body(&turn.assistant, t.pink);
            }
            if matched {
                let first = doc.lines[start..]
                    .iter()
                    .position(|l| l.spans.iter().any(|s| s.style == t.matched))
                    .unwrap_or_default();
                anchor = Some(start + first.saturating_sub(2));
            }
        } else {
            doc.add(t.muted, tr(zh, "无可预览的消息", "No messages to preview"));
        }
    } else {
        doc.add(
            t.blue,
            tr(
                zh,
                "按 / 搜索，按 ? 查看快捷键",
                "Press / to search or ? for help",
            ),
        );
        doc.add(t.muted, "tool:ag  dir:ocs  tag:bug  >7d");
    }
    Preview {
        lines: doc.lines,
        width,
        top: anchor.unwrap_or(0),
    }
}

pub(super) fn draw(
    frame: &mut Frame,
    app: &mut App,
    sessions: &[Session],
    zh: bool,
    area: Rect,
    t: Theme,
) {
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(t.muted);
    let inner = block.inner(area);
    app.areas.preview = inner;
    if inner.is_empty() {
        return;
    }
    if app.preview.width != inner.width {
        let old = &app.preview;
        let mut next = build(app, sessions, inner.width, zh, t);
        if old.width > 0 {
            next.top = old.top.saturating_mul(old.width.into()) / usize::from(inner.width);
        }
        app.preview = next;
    }
    let p = &mut app.preview;
    let lines = p.lines.len();
    p.top = p.top.min(lines.saturating_sub(inner.height as usize));
    let label = tr(zh, "预览", "Preview");
    let hint = if app.fullscreen { "  v ↩" } else { "" };
    let heading = format!(
        " {label}  {} / {lines}{hint} ",
        (p.top + inner.height as usize).min(lines)
    );
    frame.render_widget(block.title(Span::styled(heading, t.blue)), area);
    for (y, line) in p
        .lines
        .iter()
        .skip(p.top)
        .take(inner.height as usize)
        .enumerate()
    {
        frame.render_widget(line, Rect::new(inner.x, inner.y + y as u16, inner.width, 1));
    }
}
