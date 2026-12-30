use super::{
    app::{App, TABS},
    modal::{Choice, Field, Modal, Outcome},
    stats_view::Stats,
    theme::tr,
};
use crate::{
    browser::{Action, Browser},
    model::Tool,
    search::Query,
};
use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::Position;
use std::time::{Duration, Instant};

impl App {
    fn switch(&mut self, browser: &mut Browser, tab: Option<Tool>) {
        self.searching = false;
        self.fullscreen = false;
        browser.tab = tab;
        self.refresh(browser, None);
    }

    fn page(&mut self, down: bool) {
        if self.areas.preview.is_empty() {
            self.fullscreen = true;
            return;
        }
        let delta =
            isize::try_from(self.areas.preview.height.saturating_sub(1).max(1)).unwrap_or(1);
        self.preview.scroll(if down { delta } else { -delta });
    }

    fn confirm_delete(&mut self, browser: &Browser) {
        match self.delete_targets(&browser.sessions, browser.tab, browser.zh) {
            Ok(targets)
                if targets
                    .iter()
                    .any(|&i| browser.sessions[i].tool == Tool::Ag) =>
            {
                self.status = tr(
                    browser.zh,
                    "无法安全删除 Antigravity 会话，请取消选中它们",
                    "Antigravity deletion unavailable. Deselect these sessions first.",
                )
                .into();
            }
            Ok(targets) => self.modal = Some(Modal::Delete { targets, offset: 0 }),
            Err(error) => self.status = error.into(),
        }
    }

    fn new_session(&mut self, browser: &Browser) {
        let dir = if let Some(group) = self.group() {
            browser.sessions[group[0].index].group.clone()
        } else if let Some(i) = self.index() {
            browser.sessions[i].directory.clone()
        } else {
            std::env::current_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        if dir.is_empty() || dir == "?" {
            self.status = tr(browser.zh, "项目路径不可用", "Project path unavailable").into();
        } else {
            self.modal = Some(Modal::new_session(dir));
        }
    }

    fn activate(&mut self, browser: &Browser, presets: bool) -> Option<Action> {
        if self.group().is_some() {
            self.step(1);
            return None;
        }
        let index = self.index()?;
        if presets {
            self.modal = Some(Modal::preset(
                browser,
                Choice::Resume(index),
                browser.sessions[index].tool,
            ));
            None
        } else {
            Some(Action::Resume(index, false, "default".into()))
        }
    }

    fn search_key(&mut self, key: KeyEvent, browser: &Browser) {
        if self.search_deadline.is_some()
            && matches!(key.code, KeyCode::Enter | KeyCode::Down | KeyCode::Up)
        {
            self.refresh(browser, None);
        }
        match key.code {
            KeyCode::Enter => self.searching = false,
            KeyCode::Esc => {
                self.searching = false;
                self.query = Default::default();
                self.refresh(browser, None);
            }
            KeyCode::Down => self.step(1),
            KeyCode::Up => self.step(-1),
            _ => {
                if self.query.key(key) {
                    // Wait briefly before the expensive non-trigram fallback.
                    // Fast typing can reach an indexed query without scanning any logs.
                    if Query::parse(&self.query.text)
                        .is_ok_and(|q| matches!(q.text.chars().count(), 1 | 2))
                    {
                        self.search_deadline = Some(Instant::now() + Duration::from_millis(160));
                    } else {
                        self.refresh(browser, None);
                    }
                }
            }
        }
    }

    fn key(&mut self, key: KeyEvent, browser: &mut Browser) -> Option<Action> {
        use KeyCode::*;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let zh = browser.zh;
        self.status.clear();
        if ctrl && key.code == Char('c') {
            self.quit = true;
            return None;
        }
        if let Some(dialog) = &mut self.modal {
            match dialog.key(key, browser) {
                Outcome::Stay => {}
                Outcome::Close => self.modal = None,
                Outcome::Replace(next) => self.modal = Some(next),
                Outcome::Run(action) => {
                    self.modal = None;
                    return Some(action);
                }
            }
            return None;
        }
        if key.code == F(8) {
            self.mouse_released = !self.mouse_released;
            return None;
        }
        if self.searching {
            self.search_key(key, browser);
            return None;
        }
        if ctrl {
            let index = self.index();
            match key.code {
                Char('e') => return Some(Action::Resume(index?, true, "default".into())),
                Char('y') => return Some(Action::Copy(browser.sessions[index?].id.clone())),
                Char('r') => {
                    self.modal = Some(Modal::edit(
                        Field::Rename(index?),
                        &browser.sessions[index?].title,
                    ))
                }
                Char('u') => self.page(false),
                Char('d') => self.page(true),
                _ => {}
            }
            return None;
        }
        match key.code {
            Esc if self.fullscreen => self.fullscreen = false,
            Esc | Left if self.turn.is_some() => self.back(),
            Esc if !self.marked.is_empty() => self.marked.clear(),
            Esc if !self.query.text.is_empty() => {
                self.query = Default::default();
                self.refresh(browser, None);
            }
            Esc | Char('q') => self.quit = true,
            Char('?') => self.modal = Some(Modal::Help(0)),
            F(5) => return Some(Action::Refresh),
            Tab | BackTab => {
                let at = TABS
                    .iter()
                    .position(|&t| t == browser.tab)
                    .unwrap_or_default();
                let next = if key.code == Tab { 1 } else { TABS.len() - 1 };
                self.switch(browser, TABS[(at + next) % TABS.len()]);
            }
            Char(c @ '1'..='5') => self.switch(browser, TABS[c as usize - '1' as usize]),
            Char('c') => {
                browser.current = !browser.current;
                self.refresh(browser, None);
            }
            Up | Char('k') => self.step(-1),
            Down | Char('j') => self.step(1),
            Home => self.select(0),
            End => self.select(self.len().saturating_sub(1)),
            Right if self.group().is_some() => self.step(1),
            Right if self.turn.is_some() => self.fullscreen = !self.fullscreen,
            Right => self.open_turns(),
            Left => self.fullscreen = false,
            PageUp => self.page(false),
            PageDown => self.page(true),
            Enter => return self.activate(browser, key.modifiers.contains(KeyModifiers::SHIFT)),
            Char('o') => return self.activate(browser, true),
            Char('v') => self.fullscreen = !self.fullscreen,
            Char('i') => {
                self.details = !self.details;
                self.preview.reset();
                self.status = if self.details {
                    tr(zh, "显示工具和推理", "Tools and reasoning visible")
                } else {
                    tr(zh, "已隐藏工具和推理", "Tools and reasoning hidden")
                }
                .into();
            }
            Char(' ') => self.toggle_mark(),
            Delete => self.confirm_delete(browser),
            Char('s') => self.modal = Some(Modal::Stats(Stats::new(browser, self))),
            Char('n') => self.new_session(browser),
            Char('h') => self.modal = Some(Modal::handoff(self.index()?, zh)),
            Char('p') => return Some(Action::Pin(self.index()?)),
            Char('r' | 't' | 'm') => {
                let i = self.index()?;
                let s = &browser.sessions[i];
                self.modal = Some(match key.code {
                    Char('r') => Modal::edit(Field::Rename(i), &s.title),
                    Char('t') => Modal::edit(Field::Tags(i), &s.meta.tags.join(", ")),
                    _ => Modal::edit(Field::Note(i), &s.meta.note),
                });
            }
            Char('y' | 'b') => {
                let answer = &self.loaded()?.turns[self.active_turn()?].assistant;
                if key.code == Char('y') {
                    if !answer.is_empty() {
                        return Some(Action::Copy(answer.clone()));
                    }
                    self.status = tr(zh, "没有文本回复", "No text reply").into();
                } else {
                    self.modal = Modal::code(answer);
                    if self.modal.is_none() {
                        self.status = tr(zh, "没有代码块", "No fenced code blocks").into();
                    }
                }
            }
            Char('/') => {
                self.back();
                self.searching = true;
            }
            Char(_) | Backspace => {
                self.back();
                self.searching = true;
                self.search_key(key, browser);
            }
            _ => {}
        }
        None
    }

    fn mouse(&mut self, event: MouseEvent, browser: &mut Browser) -> Option<Action> {
        use MouseEventKind::*;
        if self.search_deadline.is_some() && matches!(event.kind, Down(_) | ScrollUp | ScrollDown) {
            // The row under the pointer may change as the pending result arrives.
            self.refresh(browser, None);
            return None;
        }
        let point = Position::new(event.column, event.row);
        if matches!(event.kind, ScrollUp | ScrollDown) {
            let delta = if event.kind == ScrollUp { -1 } else { 1 };
            if let Some(dialog) = &mut self.modal {
                dialog.navigate(delta);
            } else if self.areas.preview.contains(point) {
                self.preview.scroll(3 * delta);
            } else if self.areas.list.contains(point) {
                self.step(delta);
            }
            return None;
        }
        if self.modal.is_some() {
            return None;
        }
        if event.kind == Down(MouseButton::Right) {
            self.mouse_released = true;
            return None;
        }
        if event.kind != Down(MouseButton::Left) {
            return None;
        }
        self.status.clear();
        if let Some(&(_, tool)) = self
            .areas
            .logos
            .iter()
            .find(|(rect, _)| rect.contains(point))
        {
            self.switch(browser, (browser.tab != Some(tool)).then_some(tool));
        } else if let Some(i) = self.areas.tabs.iter().position(|a| a.contains(point)) {
            self.switch(browser, TABS[i]);
        } else if self.areas.search.contains(point) {
            self.back();
            self.searching = true;
        } else if self.areas.back.contains(point) {
            self.back();
        } else if self.areas.list.contains(point) {
            let i = self.offset + usize::from(event.row - self.areas.list.y);
            if i >= self.len() {
                return None;
            }
            self.searching = false;
            self.select(i);
            if self.turn.is_some() {
                if self.areas.preview.is_empty() {
                    self.fullscreen = true
                }
            } else if event.modifiers.contains(KeyModifiers::CONTROL) {
                self.toggle_mark();
                self.last_click = None;
            } else if self
                .last_click
                .is_some_and(|(row, t)| row == i && t.elapsed() < Duration::from_millis(400))
            {
                self.last_click = None;
                return self.activate(browser, false);
            } else {
                self.last_click = Some((i, Instant::now()));
            }
        }
        None
    }

    pub fn handle(&mut self, event: Event, browser: &mut Browser) -> Option<Action> {
        match event {
            Event::Key(k)
                if k.kind == KeyEventKind::Press
                    || (k.kind == KeyEventKind::Repeat
                        && matches!(
                            k.code,
                            KeyCode::Up
                                | KeyCode::Down
                                | KeyCode::PageUp
                                | KeyCode::PageDown
                                | KeyCode::Backspace
                        )) =>
            {
                self.key(k, browser)
            }
            Event::Mouse(m) => self.mouse(m, browser),
            Event::Paste(value) => {
                if let Some(Modal::Edit(_, editor)) = &mut self.modal {
                    editor.paste(&value);
                } else if self.modal.is_none() {
                    self.back();
                    self.searching = true;
                    self.query.paste(&value);
                    self.refresh(browser, None);
                }
                None
            }
            _ => None,
        }
    }
}
