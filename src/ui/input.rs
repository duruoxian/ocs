use super::theme::clean;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{layout::Rect, Frame};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// The caret is a UTF-8 byte offset. Rendering and horizontal scrolling use terminal cells.
#[derive(Default)]
pub(super) struct Editor {
    pub text: String,
    caret: usize,
}

impl Editor {
    pub fn new(value: &str) -> Self {
        let text = clean(value);
        Self {
            caret: text.len(),
            text,
        }
    }

    pub fn paste(&mut self, value: &str) {
        let text = clean(value);
        self.text.insert_str(self.caret, &text);
        self.caret += text.len();
    }

    pub fn key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let prev = self.text[..self.caret]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i);
        let next = self.caret
            + self.text[self.caret..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
        match key.code {
            KeyCode::Left => self.caret = prev,
            KeyCode::Right => self.caret = next,
            KeyCode::Home => self.caret = 0,
            KeyCode::End => self.caret = self.text.len(),
            KeyCode::Char('a') if ctrl => self.caret = 0,
            KeyCode::Char('e') if ctrl => self.caret = self.text.len(),
            KeyCode::Char('u') if ctrl => {
                self.text.clear();
                self.caret = 0;
                return true;
            }
            KeyCode::Backspace => {
                self.text.drain(prev..self.caret);
                self.caret = prev;
                return true;
            }
            KeyCode::Delete => {
                self.text.drain(self.caret..next);
                return true;
            }
            KeyCode::Char(c) if !ctrl && !c.is_control() => {
                self.text.insert(self.caret, c);
                self.caret += c.len_utf8();
                return true;
            }
            _ => {}
        }
        false
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, active: bool) {
        if area.is_empty() {
            return;
        }
        let begin = &self.text[..self.caret];
        let mut width = begin.width();
        let mut skip = 0;
        for (i, c) in begin.char_indices() {
            if width < area.width as usize {
                break;
            }
            width = width.saturating_sub(c.width().unwrap_or(0));
            skip = i + c.len_utf8();
        }
        frame.render_widget(&self.text[skip..], area);
        if active {
            frame.set_cursor_position((area.x + width as u16, area.y));
        }
    }
}
