use super::{
    app::{App, Areas, TABS},
    list_pane, modal, preview_pane,
    theme::{clean, clip, logo, tr, Theme},
};
use crate::{
    browser::Browser,
    model::{Session, Tool},
};
use ratatui::{layout::Rect, style::Modifier, text::Line, widgets::Paragraph, Frame};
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
        let full = format!("{} {label}  {count}", i + 1);
        let text = if full.width() < w {
            full
        } else if label.width() + 2 <= w {
            format!("{} {label}", i + 1)
        } else {
            label.into()
        };
        let mut style = tab.map_or(t.blue, |tool| t.brand(tool));
        if view.tab == tab {
            style = style
                .patch(t.selected)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
        }
        frame.render_widget(Line::styled(text, style).centered(), area);
        app.areas.tabs[i] = area;
    }
}

fn search(frame: &mut Frame, app: &mut App, view: &View, area: Rect) {
    let t = view.theme;
    let zh = view.zh;
    let scope = if view.current {
        tr(zh, " 当前项目 [c] ", " Current [c] ")
    } else {
        ""
    };
    let marks = if app.marked.is_empty() {
        String::new()
    } else {
        format!(" ✓ {} ", app.marked.len())
    };
    let right = format!("{marks}{scope}");
    let w = right.width().min(usize::from(area.width / 2)) as u16;
    frame.render_widget(
        Line::styled(right, t.amber).right_aligned(),
        Rect::new(area.right() - w, area.y, w, 1),
    );
    let field = Rect::new(area.x + 3, area.y, area.width - 3 - w, 1);
    frame.render_widget(
        Line::styled(" / ", t.blue.add_modifier(Modifier::BOLD)),
        area,
    );
    if app.query.text.is_empty() && !app.searching {
        frame.render_widget(
            Line::styled(
                tr(
                    zh,
                    "搜索标题与内容    tool:ag  dir:ocs  tag:bug  >7d",
                    "Search titles and content    tool:ag  dir:ocs  tag:bug  >7d",
                ),
                t.muted,
            ),
            field,
        );
    } else {
        app.query.draw(frame, field, app.searching);
    }
    app.areas.search = area;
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
    } else if area.width < 80 {
        (
            tr(
                zh,
                "? 帮助  / 搜索  v 预览  q 退出",
                "? help  / search  v preview  q quit",
            )
            .to_owned(),
            t.muted,
        )
    } else {
        (
            tr(
                zh,
                "? 帮助  / 搜索  → 对话  Enter 续接  h 接力  n 新建  s 统计  q 退出",
                "? Help  / Search  → Turns  Enter Resume  h Handoff  n New  s Stats  q Quit",
            )
            .to_owned(),
            t.muted,
        )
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
    search(frame, app, view, Rect::new(0, header + 1, area.width, 1));
    let body = Rect::new(0, header + 2, area.width, area.height - header - 3);
    let (left, right) = if app.fullscreen {
        (None, Some(body))
    } else if body.width >= 84 {
        let w = ((u32::from(body.width) * 42 / 100) as u16).min(95);
        (
            Some(Rect::new(0, body.y, w, body.height)),
            Some(Rect::new(w, body.y, body.width - w, body.height)),
        )
    } else if body.height >= 12 {
        let h = body.height * 2 / 5;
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
    status(
        frame,
        app,
        view,
        Rect::new(0, area.bottom() - 1, area.width, 1),
    );
    if let Some(modal) = app.modal.as_mut() {
        modal::draw(frame, modal, view.sessions, zh, t);
    }
}
