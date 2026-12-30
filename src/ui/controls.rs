use super::{
    app::{App, Areas},
    preview_pane::CopyTarget,
    theme::{tr, Theme},
};
use crate::model::{Session, Tool};
use crossterm::event::KeyCode;
use ratatui::{
    layout::{Position, Rect},
    style::{Modifier, Style},
    text::Line,
    widgets::{Block, BorderType, Borders, Clear},
    Frame,
};
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Command {
    Key(KeyCode),
    Fork,
    Export,
    Clear,
    Copy(CopyTarget),
    DeleteOne,
}

#[derive(Clone, Copy)]
pub(super) enum Drag {
    Divider,
    List(u16),
    Preview(u16),
}

#[derive(Clone, Copy)]
pub(super) struct Scrollbar {
    pub track: Rect,
    thumb: Rect,
    max: usize,
}

impl Scrollbar {
    pub fn draw(frame: &mut Frame, inner: Rect, len: usize, top: usize, t: Theme) -> Option<Self> {
        let h = usize::from(inner.height);
        if len <= h || h < 2 {
            return None;
        }
        let max = len - h;
        let size = (h * h / len).clamp(1, h - 1);
        let start = (top.min(max) * (h - size) + max / 2) / max;
        let track = Rect::new(inner.right(), inner.y, 1, inner.height);
        let thumb = Rect::new(track.x, track.y + start as u16, 1, size as u16);
        for p in thumb.positions() {
            frame.render_widget(Line::styled("█", t.blue), Rect::new(p.x, p.y, 1, 1));
        }
        Some(Self { track, thumb, max })
    }

    pub fn grab(self, point: Position) -> u16 {
        if self.thumb.contains(point) {
            point.y - self.thumb.y
        } else {
            self.thumb.height / 2
        }
    }

    pub fn offset(self, y: u16, grab: u16) -> usize {
        let range = usize::from(self.track.height - self.thumb.height);
        let pos = usize::from(y.saturating_sub(self.track.y + grab)).min(range);
        (pos * self.max + range / 2) / range
    }
}

pub(super) fn button(
    frame: &mut Frame,
    areas: &mut Areas,
    rect: Rect,
    text: &str,
    style: Style,
    cmd: Command,
) {
    frame.render_widget(Line::styled(text, style).centered(), rect);
    areas.buttons.push((rect, cmd));
}

#[derive(Clone, Copy)]
struct Item {
    cmd: Command,
    shortcut: &'static str,
    name: &'static str,
}

fn items(app: &App, sessions: &[Session], zh: bool, menu: bool) -> Vec<Item> {
    use Command::*;
    use KeyCode::*;
    let mut out = vec![];
    let mut push = |cmd, shortcut, cn, en| {
        out.push(Item {
            cmd,
            shortcut,
            name: tr(zh, cn, en),
        })
    };
    if !menu {
        if app.searching {
            push(Key(Enter), "↵", "确认", "Apply");
            push(Clear, "Esc", "清空", "Clear");
            push(Key(Up), "↑", "上一个", "Previous");
            push(Key(Down), "↓", "下一个", "Next");
            return out;
        }
        if !app.marked.is_empty() && app.turn.is_none() && !app.fullscreen {
            push(Key(Delete), "Del", "删除选中", "Delete marked");
            push(Key(Esc), "Esc", "取消多选", "Unmark all");
            push(Key(Char('s')), "s", "统计", "Stats");
            return out;
        }
        if app.fullscreen || app.turn.is_some() {
            push(Key(Esc), "Esc", "返回", "Back");
            if app.active_turn().is_some() {
                push(Key(Char('y')), "y", "复制回答", "Copy reply");
                push(Key(Char('b')), "b", "代码块", "Code");
            }
            if app.index().is_some() {
                push(Key(Char('i')), "i", "详情", "Details");
            }
        }
    }
    if let Some(i) = app.index() {
        let tool = sessions[i].tool;
        push(Key(Enter), "↵", "续接", "Resume");
        if !menu && app.turn.is_none() && !app.fullscreen {
            push(Key(Char('n')), "n", "新建", "New");
        }
        if tool != Tool::Ag {
            push(Fork, "^E", "分叉", "Fork");
        }
        push(Key(Char('h')), "h", "接力", "Handoff");
        push(Key(Char('r')), "r", "重命名", "Rename");
        if menu {
            if sessions[i].meta.pinned {
                push(Key(Char('p')), "p", "取消置顶", "Unpin");
            } else {
                push(Key(Char('p')), "p", "置顶", "Pin");
            }
            push(Export, "", "导出完整对话", "Export transcript");
            if tool != Tool::Ag {
                push(DeleteOne, "", "删除此会话", "Delete session");
            }
        }
    } else {
        if let Some(group) = app.group() {
            if app.collapsed.contains(&sessions[group[0].index].group) {
                push(Key(Enter), "↵", "展开", "Expand");
            } else {
                push(Key(Enter), "↵", "折叠", "Collapse");
            }
        }
        push(Key(Char('n')), "n", "新建", "New");
        push(Key(Char('/')), "/", "搜索", "Search");
        push(Key(F(5)), "F5", "刷新", "Refresh");
    }
    if !menu {
        push(Key(Char('s')), "s", "统计", "Stats");
        push(Key(Char('?')), "?", "帮助", "Help");
        push(Key(Char('q')), "q", "退出", "Quit");
    }
    out
}

pub(super) fn footer(
    frame: &mut Frame,
    app: &mut App,
    sessions: &[Session],
    area: Rect,
    zh: bool,
    t: Theme,
) {
    let list = items(app, sessions, zh, false);
    let width = usize::from(area.width);
    let required: usize = list
        .iter()
        .map(|i| i.shortcut.width() + i.name.width() + 4)
        .sum();
    let shortcuts = required <= width + 1;
    let mut x = area.x;
    for (n, item) in list.iter().enumerate() {
        let label = if shortcuts || matches!(item.cmd, Command::Key(KeyCode::Char('q'))) {
            format!("[{} {}]", item.shortcut, item.name)
        } else {
            format!("[{}]", item.name)
        };
        let w = label.width() as u16;
        if w > area.right().saturating_sub(x) {
            continue;
        }
        let style = if item.cmd == Command::Key(KeyCode::Delete) {
            t.danger
        } else if n == 0 {
            t.selected.patch(t.blue).add_modifier(Modifier::BOLD)
        } else {
            t.blue
        };
        button(
            frame,
            &mut app.areas,
            Rect::new(x, area.y, w, 1),
            &label,
            style,
            item.cmd,
        );
        x += w + 1;
    }
}

pub(super) struct Menu {
    pub at: Position,
    pub selected: usize,
    pub start: usize,
    items: Vec<Item>,
}

impl Menu {
    pub fn open(app: &App, sessions: &[Session], at: Position, zh: bool) -> Self {
        Self {
            at,
            selected: 0,
            start: 0,
            items: items(app, sessions, zh, true),
        }
    }
    pub fn step(&mut self, delta: isize) {
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.items.len() - 1);
    }
    pub fn command(&self, index: usize) -> Option<Command> {
        self.items.get(index).map(|item| item.cmd)
    }
    pub fn draw(&mut self, frame: &mut Frame, t: Theme) -> Rect {
        let screen = frame.area();
        let w = screen.width.min(25);
        let h = screen.height.min(self.items.len() as u16 + 2);
        let area = Rect::new(
            self.at.x.min(screen.right() - w),
            self.at.y.min(screen.bottom() - h),
            w,
            h,
        );
        frame.render_widget(Clear, area);
        frame.buffer_mut().set_style(area, t.surface);
        let block = Block::new()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(t.blue);
        let inner = block.inner(area);
        frame.render_widget(block, area);
        self.start = super::list_pane::visible_start(
            self.start,
            self.selected,
            inner.height.into(),
            self.items.len(),
        );
        for (y, item) in self
            .items
            .iter()
            .skip(self.start)
            .take(inner.height.into())
            .enumerate()
        {
            let style = if item.cmd == Command::DeleteOne {
                t.danger
            } else {
                Style::default()
            };
            let style = if self.start + y == self.selected {
                style.patch(t.selected)
            } else {
                style
            };
            let pad = usize::from(inner.width)
                .saturating_sub(item.name.width() + item.shortcut.width() + 2);
            let label = format!(" {}{}{} ", item.name, " ".repeat(pad), item.shortcut);
            frame.render_widget(
                Line::styled(label, style),
                Rect::new(inner.x, inner.y + y as u16, inner.width, 1),
            );
        }
        inner
    }
}
