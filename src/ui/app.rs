use super::{input::Editor, modal::Modal, preview_pane::Preview, theme::tr};
use crate::{
    browser::{Browser, Hit},
    model::{Session, Tool},
};
use ratatui::layout::Rect;
use std::{collections::BTreeSet, ops::Range, time::Instant};

pub(super) const TABS: [Option<Tool>; 5] = [
    None,
    Some(Tool::Oc),
    Some(Tool::Cc),
    Some(Tool::Cx),
    Some(Tool::Ag),
];

#[derive(Default)]
pub(super) struct Areas {
    pub tabs: [Rect; 5],
    pub logos: Vec<(Rect, Tool)>,
    pub list: Rect,
    pub preview: Rect,
    pub search: Rect,
    pub back: Rect,
}

/// Group bounds and item offsets point into the *filtered* hits, never into the database.
#[derive(Debug, PartialEq)]
pub(super) enum Row {
    Group(Range<usize>),
    Item(usize),
}

#[derive(Default)]
pub(super) struct App {
    pub hits: Vec<Hit>,
    pub rows: Vec<Row>,
    pub row: usize,
    pub offset: usize,
    pub marked: BTreeSet<usize>,
    pub query: Editor,
    pub searching: bool,
    pub search_deadline: Option<Instant>,
    pub cache: Option<(usize, Session)>,
    pub turn: Option<usize>,
    pub details: bool,
    pub fullscreen: bool,
    pub preview: Preview,
    pub modal: Option<Modal>,
    pub status: String,
    pub areas: Areas,
    pub last_click: Option<(usize, Instant)>,
    pub mouse_released: bool,
    pub quit: bool,
}

impl App {
    pub fn refresh(&mut self, browser: &Browser, keep: Option<&str>) {
        self.search_deadline = None;
        let hits = browser.search(&self.query.text).unwrap_or_else(|err| {
            self.status = format!("{err:#}");
            Vec::new()
        });
        self.replace(&browser.sessions, hits, keep);
    }

    pub fn replace(&mut self, sessions: &[Session], hits: Vec<Hit>, keep: Option<&str>) {
        self.rows.clear();
        self.marked.clear();
        self.turn = None;
        self.offset = 0;
        self.last_click = None;
        self.preview.reset();
        let mut i = 0;
        while i < hits.len() {
            let start = i;
            let group = &sessions[hits[i].index].group;
            while i < hits.len() && sessions[hits[i].index].group == *group {
                i += 1;
            }
            self.rows.push(Row::Group(start..i));
            self.rows.extend((start..i).map(Row::Item));
        }
        self.row = keep
            .and_then(|key| {
                self.rows.iter().position(
                    |row| matches!(row, Row::Item(i) if sessions[hits[*i].index].key()==key),
                )
            })
            .unwrap_or(usize::from(!hits.is_empty()));
        self.hits = hits;
    }

    pub fn hit(&self) -> Option<&Hit> {
        match self.rows.get(self.row)? {
            Row::Item(i) => self.hits.get(*i),
            _ => None,
        }
    }

    pub fn index(&self) -> Option<usize> {
        self.hit().map(|h| h.index)
    }

    pub fn group(&self) -> Option<&[Hit]> {
        match self.rows.get(self.row)? {
            Row::Group(range) => Some(&self.hits[range.clone()]),
            _ => None,
        }
    }

    pub fn loaded(&self) -> Option<&Session> {
        let (i, s) = self.cache.as_ref()?;
        (self.index() == Some(*i)).then_some(s)
    }

    pub fn load(&mut self, browser: &Browser) {
        let Some(i) = self.index() else { return };
        if self.loaded().is_some() {
            return;
        }
        match browser.load(i) {
            Ok(session) => self.cache = Some((i, session)),
            Err(err) => {
                self.cache = None;
                self.status = format!("{err:#}");
            }
        }
    }

    pub fn active_turn(&self) -> Option<usize> {
        let n = self.loaded()?.turns.len();
        Some(
            self.turn
                .or(self.hit()?.turn)
                .unwrap_or(n.saturating_sub(1))
                .min(n.checked_sub(1)?),
        )
    }

    pub fn open_turns(&mut self) {
        if self.turn.is_none() {
            self.turn = self.active_turn();
            self.offset = 0;
            self.preview.reset();
        }
    }

    pub fn back(&mut self) {
        self.fullscreen = false;
        self.turn = None;
        self.offset = 0;
        self.preview.reset();
    }

    pub fn focus(&self) -> usize {
        self.turn.unwrap_or(self.row)
    }

    pub fn len(&self) -> usize {
        if self.turn.is_some() {
            self.loaded().map_or(0, |s| s.turns.len())
        } else {
            self.rows.len()
        }
    }

    pub fn select(&mut self, index: usize) {
        let index = index.min(self.len().saturating_sub(1));
        if index != self.focus() {
            if self.turn.is_some() {
                self.turn = Some(index);
            } else {
                self.row = index;
            }
            self.preview.reset();
            self.last_click = None;
        }
    }

    pub fn step(&mut self, delta: isize) {
        self.select(self.focus().saturating_add_signed(delta));
    }

    pub fn toggle_mark(&mut self) {
        if let Some(i) = self.index() {
            if !self.marked.remove(&i) {
                self.marked.insert(i);
            }
        }
    }

    pub fn delete_targets(
        &self,
        sessions: &[Session],
        tab: Option<Tool>,
        zh: bool,
    ) -> Result<Vec<usize>, &'static str> {
        let invalid = tr(
            zh,
            "请先选中要删除的会话",
            "Select sessions before deleting",
        );
        if !self.marked.is_empty() {
            let selected = self
                .hits
                .iter()
                .map(|h| h.index)
                .filter(|i| {
                    self.marked.contains(i) && (tab.is_none() || tab == Some(sessions[*i].tool))
                })
                .collect::<Vec<_>>();
            return (selected.len() == self.marked.len())
                .then_some(selected)
                .ok_or(invalid);
        }
        if let Some(i) = self.index() {
            return (tab.is_none() || tab == Some(sessions[i].tool))
                .then_some(vec![i])
                .ok_or(invalid);
        }
        let group = self.group().ok_or(invalid)?;
        let tool = tab.ok_or(tr(
            zh,
            "全部视图禁止整组删除，请按空格逐条选中",
            "Group deletion disabled in All. Use Space to select individual sessions.",
        ))?;
        let path = &sessions[group[0].index].group;
        if path == "?"
            || path.is_empty()
            || group
                .iter()
                .any(|h| sessions[h.index].tool != tool || sessions[h.index].group != *path)
        {
            return Err(invalid);
        }
        Ok(group.iter().map(|h| h.index).collect())
    }
}
