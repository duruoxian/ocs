use super::{
    app::App,
    preview_pane::wrap,
    theme::{clean, tr, Theme},
};
use crate::browser::Browser;
use ratatui::{style::Modifier, text::Line};

const PERIODS: [&str; 3] = ["day", "week", "month"];

pub(super) struct Stats {
    indices: Vec<usize>,
    period: usize,
    text: String,
    pub offset: usize,
}

impl Stats {
    pub fn new(browser: &Browser, app: &App) -> Self {
        let indices = app.hits.iter().map(|h| h.index).collect::<Vec<_>>();
        let text = browser.stats(&indices, PERIODS[0]);
        Self {
            indices,
            period: 0,
            text,
            offset: 0,
        }
    }
    pub fn cycle(&mut self, browser: &Browser, forward: bool) {
        self.period = (self.period + if forward { 1 } else { 2 }) % 3;
        self.text = browser.stats(&self.indices, PERIODS[self.period]);
        self.offset = 0;
    }
    pub fn title(&self, zh: bool) -> String {
        let period = if zh {
            ["日", "周", "月"][self.period]
        } else {
            PERIODS[self.period]
        };
        format!(
            " {}  ·  {}  ·  {} ",
            tr(zh, "本地用量", "Usage"),
            period,
            self.indices.len()
        )
    }
    pub fn lines(&self, t: Theme, width: usize) -> Vec<Line<'static>> {
        let mut lines = vec![];
        let mut heading = false;
        for (i, line) in self.text.lines().enumerate() {
            let style = if i == 0 {
                t.blue.add_modifier(Modifier::BOLD)
            } else if heading {
                t.amber
            } else {
                Default::default()
            };
            wrap(Line::styled(clean(line), style), width, &mut lines);
            heading = line.is_empty();
        }
        lines
    }
}
