use super::{
    app::{App, Order, Row},
    controls::{button, Command, Scrollbar},
    theme::{clean, clip, tr, Theme},
};
use crate::model::Session;
use chrono::Utc;
use crossterm::event::KeyCode;
use ratatui::{
    layout::Rect,
    style::Modifier,
    text::{Line, Span},
    widgets::{Block, Borders},
    Frame,
};
use unicode_width::UnicodeWidthStr;

pub(super) fn visible_start(offset: usize, selected: usize, height: usize, len: usize) -> usize {
    offset
        .min(selected)
        .max((selected + 1).saturating_sub(height))
        .min(len.saturating_sub(height))
}

fn group_name(path: &str, width: usize) -> String {
    let path = clean(path);
    if path.width() <= width {
        return path;
    }
    let leaf = path
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default();
    clip(&format!("…/{leaf}"), width)
}

fn time(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    let secs = Utc::now().timestamp_millis().saturating_sub(ms).max(0) / 1000;
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m", secs / 60),
        3600..86400 => format!("{}h", secs / 3600),
        86400..31536000 => format!("{}d", secs / 86400),
        _ => format!("{}y", secs / 31536000),
    }
}

pub(super) fn title_spans(title: &str, highlights: &[usize], t: Theme) -> Vec<Span<'static>> {
    if highlights.is_empty() {
        return vec![Span::raw(title.to_string())];
    }
    let mut spans = vec![];
    let mut word = String::new();
    let mut active = false;
    for (i, c) in title.chars().enumerate() {
        let hit = highlights.binary_search(&i).is_ok() && c != '…';
        if active != hit {
            if !word.is_empty() {
                spans.push(Span::styled(
                    std::mem::take(&mut word),
                    if active {
                        t.matched
                    } else {
                        Default::default()
                    },
                ));
            }
            active = hit;
        }
        word.push(c);
    }
    spans.push(Span::styled(
        word,
        if active {
            t.matched
        } else {
            Default::default()
        },
    ));
    spans
}

fn row_line(app: &App, rows: &[Session], pos: usize, width: usize, t: Theme) -> Line<'static> {
    let selected = pos == app.focus();
    let pointer = if selected { "▸ " } else { "  " };
    let mut spans = vec![Span::styled(pointer, t.blue)];
    if let Some(s) = app.loaded().filter(|_| app.turn.is_some()) {
        let text = &s.turns[pos].user;
        let number = format!("{:>2}  ", pos + 1);
        let w = width.saturating_sub(number.len() + 2);
        spans.push(Span::styled(number, t.blue));
        spans.push(Span::raw(clip(&clean(text), w)));
    } else {
        match &app.rows[pos] {
            Row::Group(range) => {
                let session = &rows[app.hits[range.start].index];
                let count = format!("  {}", range.len());
                let arrow = if app.collapsed.contains(&session.group) {
                    "▶"
                } else {
                    "▼"
                };
                let name = group_name(&session.group, width.saturating_sub(4 + count.len()));
                spans.push(Span::styled(
                    format!("{arrow} {name}"),
                    t.amber.add_modifier(Modifier::BOLD),
                ));
                spans.push(Span::styled(count, t.amber));
            }
            Row::Item(i) => {
                let hit = &app.hits[*i];
                let s = &rows[hit.index];
                let mark = if app.marked.contains(&hit.index) {
                    "✓ "
                } else if s.meta.pinned {
                    "★ "
                } else {
                    "  "
                };
                spans.push(Span::styled(mark, t.amber));
                spans.push(Span::styled(
                    format!("{} ", s.tool.id()),
                    t.brand(s.tool).add_modifier(Modifier::BOLD),
                ));
                let mut extra = if let Some(i) = hit.turn {
                    format!("  #{}", i + 1)
                } else if width >= 29 {
                    format!("  {}", time(s.updated))
                } else {
                    String::new()
                };
                if width >= 38 && !s.model.is_empty() {
                    let model = clean(s.model.rsplit('/').next().unwrap_or_default());
                    extra = format!("  {}{extra}", clip(&model, (width / 4).min(18)));
                }
                let w = width.saturating_sub(7 + extra.width());
                let title = clip(&clean(&s.title), w);
                spans.extend(title_spans(&title, &hit.highlights, t));
                spans.push(Span::styled(
                    format!("{}{extra}", " ".repeat(w.saturating_sub(title.width()))),
                    if hit.turn.is_some() {
                        t.matched
                    } else {
                        t.muted
                    },
                ));
            }
        }
    }
    let line = Line::from(spans);
    if selected {
        line.style(t.selected)
    } else {
        line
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
    let heading = if app.turn.is_some() {
        tr(zh, " ← 返回  ·  提问 ", " ← Back  ·  Questions ").to_string()
    } else {
        tr(zh, " 项目与会话 ", " Projects ").to_owned()
    };
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(ratatui::widgets::BorderType::Rounded)
        .border_style(t.muted)
        .title(Span::styled(heading, t.blue.add_modifier(Modifier::BOLD)));
    let list = block.inner(area);
    frame.render_widget(block, area);
    app.areas.list = list;
    if app.turn.is_some() {
        app.areas.back = Rect::new(area.x, area.y, area.width, 1);
    } else {
        let order = if app.order == Order::Oldest {
            tr(zh, " 时间 ↑ ", " Oldest ↑ ")
        } else if app.query.text.is_empty() || app.order == Order::Newest {
            tr(zh, " 时间 ↓ ", " Newest ↓ ")
        } else {
            tr(zh, " 相关度 ", " Ranked ")
        };
        let w = order.width() as u16;
        button(
            frame,
            &mut app.areas,
            Rect::new(area.right() - 1 - w, area.y, w, 1),
            order,
            t.amber,
            Command::Key(KeyCode::F(6)),
        );
    }
    let h = list.height as usize;
    app.offset = visible_start(app.offset, app.focus(), h, app.len());
    for (i, pos) in (app.offset..app.len()).take(h).enumerate() {
        let row = Rect::new(list.x, list.y + i as u16, list.width, 1);
        let line = row_line(app, sessions, pos, list.width as usize, t);
        frame.render_widget(line, row);
    }
    app.areas.list_bar = Scrollbar::draw(frame, list, app.len(), app.offset, t);
    if app.len() == 0 {
        frame.render_widget(
            Line::styled(tr(zh, " 无匹配会话", " No matching sessions"), t.muted),
            list,
        );
    }
}
