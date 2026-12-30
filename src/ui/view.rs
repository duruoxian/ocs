use super::{
    app::{App, Areas, TABS},
    controls::{self, Command},
    list_pane, modal, preview_pane,
    theme::{clean, clip, logo, tr, Theme},
};
use crate::{
    browser::Browser,
    model::{Session, Tool},
};
use ratatui::{
    layout::Rect,
    style::Modifier,
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph},
    Frame,
};
use unicode_width::UnicodeWidthStr;

pub(super) struct View<'a> {
    pub sessions: &'a [Session],
    pub warnings: &'a [String],
    pub tab: Option<Tool>,
    pub current: bool,
    pub zh: bool,
    pub theme: Theme,
}

impl<'a> From<&'a Browser> for View<'a> {
    fn from(b: &'a Browser) -> Self {
        Self {
            sessions: &b.sessions,
            warnings: &b.warnings,
            tab: b.tab,
            current: b.current,
            zh: b.zh,
            theme: Theme::new(b.color, &b.theme),
        }
    }
}

fn tabs(frame: &mut Frame, app: &mut App, view: &View, area: Rect) {
    let t = view.theme;
    for (i, tab) in TABS.into_iter().enumerate() {
        let start = area.width as usize * i / TABS.len();
        let end = area.width as usize * (i + 1) / TABS.len();
        let w = end - start;
        let area = Rect::new(start as u16, area.y, w as u16, 1);
        let all = tr(view.zh, "全部", "All");
        let label = match tab {
            None => all,
            Some(Tool::Cc) if (9..16).contains(&w) => "Claude",
            Some(tool) if tool.name().width() + 3 > w => tool.id(),
            Some(tool) => tool.name(),
        };
        let count = tab.map_or(view.sessions.len(), |tool| {
            view.sessions.iter().filter(|s| s.tool == tool).count()
        });
        let numbered = format!("{} {label}", i + 1);
        let name = if numbered.width() <= w {
            numbered
        } else {
            label.into()
        };
        let mut style = tab.map_or(t.blue, |tool| t.brand(tool));
        if view.tab == tab {
            style = style.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
        }
        let tail = format!("  {count}");
        let show_count = name.width() + tail.width() <= w;
        let mut spans = vec![Span::styled(name, style)];
        if show_count {
            spans.push(Span::styled(tail, t.muted));
        }
        frame.render_widget(Line::from(spans).centered(), area);
        app.areas.tabs[i] = area;
    }
}

fn search(frame: &mut Frame, app: &mut App, view: &View, area: Rect) {
    let t = view.theme;
    let zh = view.zh;
    let inner = if area.height > 1 {
        let border = Block::new()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(if app.searching { t.blue } else { t.muted });
        let inner = border.inner(area);
        frame.render_widget(border, area);
        inner
    } else {
        area
    };
    app.areas.search = area;
    let mut end = inner.right();
    if !app.query.text.is_empty() || app.searching {
        end -= 3;
        controls::button(
            frame,
            &mut app.areas,
            Rect::new(end, inner.y, 3, 1),
            " × ",
            t.amber,
            Command::Clear,
        );
    }
    let count = if app.search_deadline.is_some() {
        "…".into()
    } else {
        app.hits.len().to_string()
    };
    let mut right = if inner.width >= 44 {
        format!(
            " {count} {} ",
            if app.query.text.is_empty() {
                tr(zh, "条会话", "sessions")
            } else {
                tr(zh, "条匹配", "matches")
            }
        )
    } else {
        format!(" {count} ")
    };
    if view.current {
        right.insert_str(0, tr(zh, " 当前项目", " Current"));
    }
    if !app.marked.is_empty() {
        right.insert_str(0, &format!(" ✓ {}", app.marked.len()));
    }
    let w = right.width().min(usize::from(inner.width / 2)) as u16;
    frame.render_widget(
        Line::styled(clip(&right, w.into()), t.amber).right_aligned(),
        Rect::new(end - w, inner.y, w, 1),
    );
    let field = Rect::new(inner.x + 3, inner.y, end - w - inner.x - 3, 1);
    frame.render_widget(
        Line::styled(" ⌕ ", t.blue.add_modifier(Modifier::BOLD)),
        inner,
    );
    if app.query.text.is_empty() && !app.searching {
        let hint = tr(
            zh,
            "/ 搜索会话、项目或对话内容    tool:ag  dir:ocs  tag:bug  >7d",
            "/ Search sessions, projects and messages    tool:ag  dir:ocs  tag:bug  >7d",
        );
        frame.render_widget(Line::styled(clip(hint, field.width.into()), t.muted), field);
    } else {
        app.query.draw(frame, field, app.searching);
    }
}

fn status(frame: &mut Frame, app: &App, view: &View, area: Rect) {
    let zh = view.zh;
    let t = view.theme;
    let (message, style) = if !app.status.is_empty() {
        (clean(&app.status), t.amber)
    } else if app.mouse_released {
        (
            tr(zh, "F8 恢复鼠标操作", "F8 restore mouse controls").to_owned(),
            t.amber,
        )
    } else if app.searching {
        (
            tr(
                zh,
                "Enter 确认  ·  Esc 清空  ·  Ctrl+U 清空输入",
                "Enter apply  ·  Esc clear  ·  Ctrl+U clear input",
            )
            .to_owned(),
            t.blue,
        )
    } else if let Some(warning) = view.warnings.first() {
        (
            format!(
                "! {}  ocs doctor  ·  {}",
                view.warnings.len(),
                clean(warning)
            ),
            t.danger,
        )
    } else {
        return;
    };
    frame.render_widget(Line::styled(clip(&message, area.width.into()), style), area);
}

pub(super) fn too_small(area: Rect) -> bool {
    area.width < 24 || area.height < 8
}

pub(super) fn draw(frame: &mut Frame, app: &mut App, view: &View) {
    let area = frame.area();
    app.areas = Areas::default();
    let zh = view.zh;
    let t = view.theme;
    frame.buffer_mut().set_style(area, t.surface);
    if too_small(area) {
        frame.render_widget(
            Paragraph::new(tr(zh, "请放大终端 ≥24×8", "Resize to ≥24×8")),
            area,
        );
        return;
    }
    let header = if area.height >= 31
        && area.width >= if view.tab.is_none() { 99 } else { 42 }
        && !app.fullscreen
    {
        let marks: Vec<_> = Tool::ALL
            .into_iter()
            .filter(|tool| view.tab.is_none_or(|tab| tab == *tool))
            .map(|tool| {
                let lines = logo(tool, t);
                let width = lines.iter().map(Line::width).max().unwrap_or(0) as u16;
                (tool, lines, width)
            })
            .collect();
        let width = marks.iter().map(|m| m.2).sum::<u16>() + 4 * (marks.len() as u16 - 1);
        let mut x = area.x + area.width.saturating_sub(width) / 2;
        for (tool, lines, w) in marks {
            let rect = Rect::new(x, area.y, w, 8);
            frame.render_widget(Paragraph::new(lines), rect);
            app.areas.logos.push((rect, tool));
            x += w + 4;
        }
        9
    } else {
        0
    };
    tabs(frame, app, view, Rect::new(0, header, area.width, 1));
    let search_h = if area.height >= 14 { 3 } else { 1 };
    search(
        frame,
        app,
        view,
        Rect::new(0, header + 1, area.width, search_h),
    );
    let y = header + 1 + search_h;
    let has_status =
        app.mouse_released || !app.status.is_empty() || app.searching || !view.warnings.is_empty();
    let extra = has_status && area.height >= 14;
    let body = Rect::new(0, y, area.width, area.height - y - 1 - u16::from(extra));
    let (left, right) = if app.fullscreen {
        (None, Some(body))
    } else if body.width >= 84 {
        let w = match app.split_percent {
            Some(p) => ((u32::from(body.width) * u32::from(p) + 50) / 100) as u16,
            None => ((u32::from(body.width) * 42 / 100) as u16).min(95),
        }
        .clamp(27, body.width - 34);
        app.areas.divider = Rect::new(w, body.y, 1, body.height);
        (
            Some(Rect::new(0, body.y, w, body.height)),
            Some(Rect::new(w, body.y, body.width - w, body.height)),
        )
    } else if body.height >= 12 {
        let h = (u32::from(body.height) * 2 / 5) as u16;
        (
            Some(Rect::new(0, body.y, body.width, h)),
            Some(Rect::new(0, body.y + h, body.width, body.height - h)),
        )
    } else {
        (Some(body), None)
    };
    if let Some(rect) = left {
        list_pane::draw(frame, app, view.sessions, zh, rect, t);
    }
    if let Some(rect) = right {
        preview_pane::draw(frame, app, view.sessions, zh, rect, t);
    }
    let divider = app.areas.divider;
    if !divider.is_empty() {
        let grip = Rect::new(divider.x, divider.y + divider.height / 2 - 1, 1, 3);
        frame.render_widget(Paragraph::new("┃\n┃\n┃").style(t.blue), grip);
    }
    let bottom = Rect::new(0, area.bottom() - 1, area.width, 1);
    if has_status {
        status(
            frame,
            app,
            view,
            Rect::new(0, bottom.y - u16::from(extra), area.width, 1),
        );
    }
    if !has_status || extra {
        controls::footer(frame, app, view.sessions, bottom, zh, t);
    }
    if let Some(menu) = &mut app.menu {
        app.areas.menu = menu.draw(frame, t);
    }
    if let Some(modal) = app.modal.as_mut() {
        modal::draw(frame, modal, view.sessions, zh, t, &mut app.areas);
    }
}
