//! Native terminal browser. All mutations and child processes go through Browser::act.
mod app;
mod controls;
mod events;
mod input;
mod list_pane;
mod markdown;
mod modal;
mod preview_pane;
mod stats_view;
#[cfg(test)]
mod tests;
mod theme;
mod view;

use crate::browser::{Action, Browser};
use anyhow::{ensure, Result};
use app::App;
use crossterm::{
    cursor::Show,
    event::{self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, MouseEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::{
    io::{self, IsTerminal},
    time::Instant,
};
use view::View;

#[cfg(windows)]
fn capture_mouse(enabled: bool) -> io::Result<()> {
    if enabled {
        execute!(io::stdout(), event::EnableMouseCapture)
    } else {
        execute!(io::stdout(), event::DisableMouseCapture)
    }
}

#[cfg(unix)]
fn capture_mouse(enabled: bool) -> io::Result<()> {
    use std::io::Write;
    // 1002 adds button-drag reports without idle mouse motion. Keep legacy clicks
    // for terminals without SGR coordinates.
    let mut out = io::stdout().lock();
    out.write_all(if enabled {
        b"\x1b[?1000h\x1b[?1002h\x1b[?1006h"
    } else {
        b"\x1b[?1006l\x1b[?1002l\x1b[?1000l"
    })?;
    out.flush()
}

/// Restore the console on normal exit, partial initialization, I/O errors and unwinding.
/// Windows mouse capture saves the raw console flags, so release it before disabling raw mode.
#[derive(Default)]
struct Screen {
    raw: bool,
    alternate: bool,
    mouse: bool,
    paste: bool,
}

impl Screen {
    fn enter(&mut self, capture: bool) -> io::Result<()> {
        enable_raw_mode()?;
        self.raw = true;
        execute!(io::stdout(), EnterAlternateScreen)?;
        self.alternate = true;
        self.capture(capture)?;
        match execute!(io::stdout(), EnableBracketedPaste) {
            Ok(()) => self.paste = true,
            Err(e) if e.kind() == io::ErrorKind::Unsupported => {}
            Err(e) => return Err(e),
        }
        Ok(())
    }

    fn capture(&mut self, enabled: bool) -> io::Result<()> {
        if self.mouse != enabled {
            capture_mouse(enabled)?;
            self.mouse = enabled;
        }
        Ok(())
    }

    fn leave(&mut self) -> io::Result<()> {
        let mut result = Ok(());
        if self.paste {
            result = result.and(execute!(io::stdout(), DisableBracketedPaste));
            self.paste = false;
        }
        result = result.and(self.capture(false));
        if self.alternate {
            result = result.and(execute!(io::stdout(), LeaveAlternateScreen, Show));
            self.alternate = false;
        }
        if self.raw {
            result = result.and(disable_raw_mode());
            self.raw = false;
        }
        result
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = self.leave();
    }
}

fn suspend(action: &Action) -> bool {
    matches!(
        action,
        Action::Delete(_) | Action::Resume(..) | Action::New(..) | Action::Handoff(_, Some(_), ..)
    )
}

fn apply(browser: &mut Browser, app: &mut App, action: Action) {
    let keep = app.index().map(|i| browser.sessions[i].key());
    let reload = !matches!(
        action,
        Action::Copy(_) | Action::Export(..) | Action::Handoff(_, None, ..)
    );
    let result = browser.act(action);
    app.status = result.unwrap_or_else(|err| format!("{err:#}"));
    if reload {
        // A failed child process or partially failed deletion may still have changed the index.
        app.cache = None;
        app.refresh(browser, keep.as_deref());
    }
}

pub fn run(browser: &mut Browser) -> Result<()> {
    ensure!(
        io::stdin().is_terminal() && io::stdout().is_terminal(),
        "An interactive terminal is required. Use ocs -l for piped output."
    );
    let mut app = App::default();
    app.refresh(browser, None);
    let mut screen = Screen::default();
    screen.enter(true)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    'browse: while !app.quit {
        app.load(browser);
        let area = terminal
            .draw(|frame| view::draw(frame, &mut app, &View::from(&*browser)))?
            .area;
        let input = loop {
            if let Some(deadline) = app.search_deadline {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() || !event::poll(remaining)? {
                    app.refresh(browser, None);
                    continue 'browse;
                }
            }
            match event::read()? {
                Event::Mouse(m) if m.kind == MouseEventKind::Moved => continue,
                event => break event,
            }
        };
        if view::too_small(area) {
            if matches!(input,Event::Key(k) if matches!(k.code,KeyCode::Esc|KeyCode::Char('q')) ||
                k.code==KeyCode::Char('c') && k.modifiers.contains(event::KeyModifiers::CONTROL))
            {
                break;
            }
            continue;
        }
        if let Some(action) = app.handle(input, browser) {
            if suspend(&action) {
                screen.leave()?;
                apply(browser, &mut app, action);
                screen.enter(!app.mouse_released)?;
                terminal.clear()?;
            } else {
                apply(browser, &mut app, action);
            }
        }
        screen.capture(!app.mouse_released)?;
    }
    screen.leave()?;
    Ok(())
}
