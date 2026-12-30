use super::{
    app::App,
    controls::{button, Command, Scrollbar},
    markdown,
    theme::{clean, clip, tr, Theme},
};
use crate::{
    model::{Session, Tool},
    search::Query,
};
use chrono::{DateTime, Local};
use crossterm::event::KeyCode;
use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders},
    Frame,
};
use unicode_width::UnicodeWidthStr;

pub(super) use super::markdown::code_blocks;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CopyTarget {
    pub turn: usize,
    pub reply: bool,
    pub block: Option<usize>,
}

impl CopyTarget {
    pub fn text(self, session: &Session) -> Option<String> {
        let turn = session.turns.get(self.turn)?;
        let text = if self.reply {
            &turn.assistant
        } else {
            &turn.user
        };
        match self.block {
            Some(i) => code_blocks(text).into_iter().nth(i),
            None => Some(text.clone()),
        }
    }
}

#[derive(Default)]
pub(super) struct Preview {
    lines: Vec<Line<'static>>,
    copies: Vec<(usize, CopyTarget)>,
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
    wrap_line(line, width, out, false);
}

fn wrap_line(line: Line<'_>, width: usize, out: &mut Vec<Line<'static>>, prose: bool) {
    let mut spans = Vec::new();
    let mut text = String::new();
    let mut prev = Style::default();
    let mut col = 0;
    let mut word = false;
    let mut byte = 0;
    let flat = if prose {
        line.to_string()
    } else {
        String::new()
    };
    for g in line.styled_graphemes(Style::default()) {
        let w = g.symbol.width();
        let is_word = prose && g.symbol.as_bytes()[0].is_ascii_graphic();
        let start_word = is_word && !word;
        let needed = if start_word {
            let n = flat.as_bytes()[byte..]
                .iter()
                .take_while(|c| c.is_ascii_graphic())
                .count();
            if n <= width {
                n
            } else {
                w
            }
        } else {
            w
        };
        byte += g.symbol.len();
        word = is_word;
        let split = col > 0 && col + needed > width;
        if (split || g.style != prev) && !text.is_empty() {
            spans.push(Span::styled(std::mem::take(&mut text), prev));
        }
        if split {
            out.push(Line::from(std::mem::take(&mut spans)));
            col = 0;
            if prose && g.symbol == " " {
                continue;
            }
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

// Locate phrases across Markdown and syntax style boundaries before wrapping.
// ASCII folding, like the SQLite fallback, keeps all UTF-8 byte offsets valid.
fn highlight(line: Line<'static>, phrase: &str, t: Theme) -> Line<'static> {
    if phrase.is_empty() {
        return line;
    }
    let text = line.to_string().to_ascii_lowercase();
    let mut hits = text
        .match_indices(phrase)
        .map(|(i, s)| i..i + s.len())
        .peekable();
    if hits.peek().is_none() {
        return line;
    }
    let mut spans = Vec::new();
    let mut offset = 0;
    for span in line.spans {
        let end = offset + span.content.len();
        let mut i = offset;
        while i < end {
            let (next, style) = match hits.peek() {
                Some(hit) if hit.start > i => (hit.start.min(end), span.style),
                Some(hit) => {
                    let next = hit.end.min(end);
                    if next == hit.end {
                        hits.next();
                    }
                    (next, t.matched)
                }
                None => (end, span.style),
            };
            spans.push(Span::styled(
                span.content[i - offset..next - offset].to_owned(),
                style,
            ));
            i = next;
        }
        offset = end;
    }
    Line::from(spans)
}

fn timestamp(ms: i64, pattern: &str) -> String {
    DateTime::from_timestamp_millis(ms)
        .filter(|_| ms > 0)
        .map(|ts| ts.with_timezone(&Local).format(pattern).to_string())
        .unwrap_or_default()
}

struct Document {
    copies: Vec<(usize, CopyTarget)>,
    zh: bool,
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

    fn heading(&mut self, label: &str, stamp: &str, style: Style, target: Option<CopyTarget>) {
        let w = self
            .width
            .saturating_sub(if target.is_some() { 8 } else { 1 });
        let stamp = if w >= stamp.width() + 6 { stamp } else { "" };
        let name = clip(&clean(label), w.saturating_sub(stamp.width() + 1));
        let gap = w.saturating_sub(name.width() + stamp.width());
        if let Some(target) = target {
            self.copies.push((self.lines.len(), target));
        }
        self.lines.push(Line::from(vec![
            Span::styled(name, style.add_modifier(Modifier::BOLD)),
            Span::styled(format!("{}{stamp}", " ".repeat(gap)), self.theme.muted),
        ]));
    }

    fn body(&mut self, value: &str, style: Style, target: CopyTarget) {
        let t = self.theme;
        let mut n = 0;
        markdown::render(value, style, t, |block| match block {
            markdown::Block::Text(line) => {
                wrap_line(
                    highlight(line, &self.phrase, t),
                    self.width,
                    &mut self.lines,
                    true,
                );
            }
            markdown::Block::Code(language, code) => {
                let lang = if language.is_empty() {
                    tr(self.zh, "代码", "code")
                } else {
                    &language
                };
                self.heading(
                    &format!("┌─ {lang}"),
                    "",
                    t.green,
                    Some(CopyTarget {
                        block: Some(n),
                        ..target
                    }),
                );
                n += 1;
                let lang = lang.to_ascii_lowercase();
                for raw in code.split('\n') {
                    let line = highlight(markdown::syntax(raw, &lang, t), &self.phrase, t);
                    let start = self.lines.len();
                    wrap(line, self.width - 2, &mut self.lines);
                    for line in &mut self.lines[start..] {
                        line.spans.insert(0, Span::styled("│ ", t.muted));
                    }
                }
                self.lines.push(Line::styled(
                    format!("└{}", "─".repeat(self.width - 1)),
                    t.muted,
                ));
            }
        });
    }

    fn metadata(&mut self, s: &Session, zh: bool) {
        let t = self.theme;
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
        let info = [s.agent.clone(), timestamp(s.updated, "%Y-%m-%d %H:%M")];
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
        copies: vec![],
        zh,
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
        if app.details {
            doc.metadata(s, zh);
        }
        if let (Some(full), Some(active)) = (app.loaded(), app.active_turn()) {
            let total = full.turns.len();
            let range = if app.turn.is_some() {
                active..active + 1
            } else {
                0..total
            };
            for i in range {
                let turn = &full.turns[i];
                let matched = app.hit().and_then(|h| h.turn) == Some(i);
                if !doc.lines.is_empty() {
                    doc.add(t.muted, "");
                }
                let start = doc.lines.len();
                let label = if matched {
                    tr(zh, "提问 · 命中", "You · Match")
                } else {
                    tr(zh, "提问", "You")
                };
                let user = CopyTarget {
                    turn: i,
                    reply: false,
                    block: None,
                };
                let reply = CopyTarget {
                    reply: true,
                    ..user
                };
                if !turn.user.is_empty() {
                    doc.heading(
                        &format!("● {label}  {} / {total}", i + 1),
                        &timestamp(turn.time, "%H:%M"),
                        t.blue,
                        Some(user),
                    );
                    doc.body(&turn.user, t.blue, user);
                }
                if app.details && !turn.details.is_empty() {
                    doc.add(t.amber, tr(zh, "工具 / 推理", "Tools / reasoning"));
                    for line in turn.details.lines() {
                        doc.add(t.muted, line);
                    }
                }
                if !turn.user.is_empty() {
                    doc.add(t.muted, "");
                }
                doc.heading(
                    &format!("◆ AI  {}", turn.model),
                    &timestamp(turn.reply_time, "%H:%M"),
                    t.pink,
                    (!turn.assistant.is_empty()).then_some(reply),
                );
                if turn.assistant.is_empty() {
                    doc.add(t.muted, tr(zh, "暂无文本回复", "No text reply"));
                } else {
                    doc.body(&turn.assistant, t.pink, reply);
                }
                if matched {
                    let first = doc.lines[start..]
                        .iter()
                        .position(|l| l.spans.iter().any(|s| s.style == t.matched))
                        .unwrap_or_default();
                    anchor = Some(start + first.saturating_sub(2));
                } else if i == active && !app.details {
                    anchor = Some(start);
                }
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
        copies: doc.copies,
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
    let mut inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.is_empty() {
        return;
    }
    let mut end = inner.right();
    let actions = [
        ('y', tr(zh, "复制", "Copy"), app.active_turn().is_some()),
        (
            'v',
            if app.fullscreen {
                tr(zh, "返回", "Back")
            } else {
                tr(zh, "全屏", "Full")
            },
            true,
        ),
        (
            'i',
            if app.details {
                tr(zh, "收起", "Less")
            } else {
                tr(zh, "详情", "Details")
            },
            app.index().is_some(),
        ),
    ];
    for (key, label, show) in actions {
        let w = label.width() as u16 + 2;
        if show && end - inner.x >= w + 2 {
            end -= w;
            button(
                frame,
                &mut app.areas,
                Rect::new(end, area.y, w, 1),
                &format!(" {label} "),
                t.blue,
                Command::Key(KeyCode::Char(key)),
            );
        }
    }
    if let Some(i) = app.index().filter(|_| inner.height >= 6) {
        let s = &sessions[i];
        let mut info = vec![s.tool.name().to_owned()];
        if !s.model.is_empty() {
            info.push(clean(&s.model));
        }
        if let Some(full) = app.loaded() {
            info.push(format!("{} {}", full.turns.len(), tr(zh, "轮", "turns")));
        }
        let tokens = s.usage.input.saturating_add(s.usage.output);
        if tokens > 0 {
            info.push(format!("{tokens} tokens"));
        }
        for (text, style) in [
            (
                clean(&s.title),
                Style::default().add_modifier(Modifier::BOLD),
            ),
            (info.join(" · "), t.muted),
        ] {
            frame.render_widget(
                Line::styled(clip(&text, inner.width.into()), style),
                Rect::new(inner.x, inner.y, inner.width, 1),
            );
            inner.y += 1;
            inner.height -= 1;
        }
    }
    app.areas.preview = inner;
    if app.preview.width != inner.width {
        let old = &app.preview;
        let mut next = build(app, sessions, inner.width, zh, t);
        if old.width > 0 && app.hit().and_then(|h| h.turn).is_none() {
            next.top = old.top.saturating_mul(next.lines.len()) / old.lines.len().max(1);
        }
        app.preview = next;
    }
    let p = &mut app.preview;
    let lines = p.lines.len();
    p.top = p.top.min(lines.saturating_sub(inner.height as usize));
    let heading = format!(
        " {}  {} / {lines} ",
        tr(zh, "对话预览", "Preview"),
        (p.top + inner.height as usize).min(lines)
    );
    let w = usize::from(end - inner.x);
    if w >= 7 {
        frame.render_widget(
            Line::styled(clip(&heading, w), t.blue),
            Rect::new(inner.x, area.y, w as u16, 1),
        );
    }
    for (y, line) in p
        .lines
        .iter()
        .skip(p.top)
        .take(inner.height as usize)
        .enumerate()
    {
        frame.render_widget(line, Rect::new(inner.x, inner.y + y as u16, inner.width, 1));
    }
    let first = p.copies.partition_point(|(line, _)| *line < p.top);
    for &(line, target) in &p.copies[first..] {
        if line >= p.top + usize::from(inner.height) {
            break;
        }
        let y = inner.y + (line - p.top) as u16;
        button(
            frame,
            &mut app.areas,
            Rect::new(inner.right() - 6, y, 6, 1),
            tr(zh, "[复制]", "[Copy]"),
            t.green,
            Command::Copy(target),
        );
    }
    app.areas.preview_bar = Scrollbar::draw(frame, inner, lines, p.top, t);
}
