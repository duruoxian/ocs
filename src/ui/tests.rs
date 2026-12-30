use super::{
    app::{App, Row},
    controls::Command as Control,
    input::Editor,
    modal::{Field, Modal},
    preview_pane::{code_blocks, wrap},
    suspend,
    theme::{clean, clip, logo, Theme},
    view::{draw, View},
};
use crate::{
    browser::{Action, Browser, Hit},
    config::Config,
    model::{Session, Tool, Turn},
};
use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::{
    backend::TestBackend,
    style::{Color, Modifier},
    text::Line,
    Terminal,
};
use std::{env, process::Command};

fn rows() -> Vec<Session> {
    [Tool::Oc, Tool::Cx, Tool::Oc, Tool::Oc, Tool::Ag]
        .into_iter()
        .enumerate()
        .map(|(i, tool)| {
            let group = if i == 3 { "/demo/site" } else { "/demo/cli" };
            Session {
                id: format!("demo-{i}"),
                tool,
                title: [
                    "Cache invalidation",
                    "中文查询",
                    "API cleanup",
                    "Review docs",
                    "Project plan",
                ][i]
                    .into(),
                group: group.into(),
                directory: group.into(),
                model: "demo".into(),
                ..Default::default()
            }
        })
        .collect()
}

fn hits(indices: &[usize]) -> Vec<Hit> {
    indices
        .iter()
        .map(|&index| Hit {
            index,
            ..Default::default()
        })
        .collect()
}

#[test]
fn deletion_uses_visible_filtered_group_or_explicit_marks() {
    let sessions = rows();
    let mut app = App::default();
    app.replace(&sessions, hits(&[1, 0, 2, 3]), None);
    assert_eq!(app.rows[0], Row::Group(0..3));
    assert_eq!(app.rows[4], Row::Group(3..4));
    assert_eq!(app.delete_targets(&sessions, None, false).unwrap(), [1]);
    app.select(0);
    assert!(app.delete_targets(&sessions, None, false).is_err());
    assert!(app.delete_targets(&sessions, Some(Tool::Oc), true).is_err());
    app.select(2);
    app.toggle_mark();
    app.select(1);
    app.toggle_mark();
    app.select(4);
    assert_eq!(app.delete_targets(&sessions, None, true).unwrap(), [1, 0]);
    assert!(app
        .delete_targets(&sessions, Some(Tool::Cx), false)
        .is_err());
    app.replace(&sessions, hits(&[2, 3]), None);
    assert!(app.marked.is_empty());
    app.select(0);
    assert_eq!(
        app.delete_targets(&sessions, Some(Tool::Oc), true).unwrap(),
        [2]
    );
    app.marked.insert(0);
    assert!(app.delete_targets(&sessions, None, true).is_err());
    app.replace(&sessions, vec![], None);
    assert!(app.delete_targets(&sessions, None, true).is_err());
}

#[test]
fn multibyte_editor_and_terminal_width() {
    let mut editor = Editor::new("好🙂");
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
    editor.key(key(KeyCode::Left));
    editor.paste("文\n本");
    editor.key(key(KeyCode::Backspace));
    editor.key(key(KeyCode::Delete));
    assert_eq!(editor.text, "好文 ");
    assert_eq!(clip("ab中文", 5), "ab中…");
    assert_eq!(clean("a\u{1b}b\r\n"), "a b  ");
    let mut lines = vec![];
    wrap(Line::from("甲乙丙🙂👋"), 4, &mut lines);
    assert_eq!(lines.iter().map(Line::width).collect::<Vec<_>>(), [4, 4, 2]);
    assert_eq!(
        code_blocks("```rs\n    x\n```\n中文\n~~~\ny\n~~~"),
        ["    x", "y"]
    );
}

fn render(app: &mut App, sessions: &[Session], w: u16, h: u16, color: bool, zh: bool) -> String {
    let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
    let view = View {
        sessions,
        warnings: &[],
        tab: None,
        current: false,
        zh,
        theme: Theme::new(color, "default"),
    };
    term.draw(|frame| draw(frame, app, &view)).unwrap();
    let buffer = term.backend().buffer();
    if !color {
        assert!(buffer
            .content()
            .iter()
            .all(|c| c.fg == Color::Reset && c.bg == Color::Reset));
    }
    buffer
        .content()
        .chunks(w.into())
        .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn resizes_between_columns_rows_and_tiny_terminal_without_color() {
    let sessions = rows();
    let mut app = App::default();
    app.replace(&sessions, hits(&[0, 1, 2, 4, 3]), None);
    let wide = render(&mut app, &sessions, 120, 36, false, false);
    assert!(
        wide.contains("Antigravity")
            && wide.contains("OpenCode")
            && wide.contains("Cache invalidation")
    );
    assert!(app.areas.list.right() < app.areas.preview.left());
    assert!(app.areas.tabs[0].y > 0);
    let standard = render(&mut app, &sessions, 80, 24, false, false);
    assert!(standard.lines().last().unwrap().contains("q Quit"));
    let small = render(&mut app, &sessions, 48, 20, false, true);
    assert!(app.areas.list.bottom() < app.areas.preview.top());
    assert!(small.contains("oc") && small.contains("cx"));
    assert_eq!(app.areas.tabs[0].y, 0);
    for tool in Tool::ALL {
        let grid = logo(tool, Theme::new(false, "plain"));
        assert_eq!(grid.len(), 8);
        assert!(grid.iter().any(|l| l.to_string().contains('█')));
    }
    for size in [(24, 8), (50, 10), (12, 4), (1, 1)] {
        app.modal = Some(Modal::Delete {
            targets: vec![0, 1],
            offset: 0,
        });
        render(&mut app, &sessions, size.0, size.1, false, true);
    }
}

#[test]
fn rendered_logos_keep_their_own_palette_and_hit_areas() {
    let mut app = App::default();
    let sessions = rows();
    let mut term = Terminal::new(TestBackend::new(120, 36)).unwrap();
    let mut view = View {
        sessions: &sessions,
        warnings: &[],
        tab: None,
        current: false,
        zh: false,
        theme: Theme::new(true, "default"),
    };
    for light in [false, true] {
        view.theme = Theme::new(true, if light { "light" } else { "default" });
        term.draw(|f| draw(f, &mut app, &view)).unwrap();
        assert_eq!(app.areas.logos.len(), 4);
        for &(rect, tool) in &app.areas.logos {
            let expected: &[Color] = match tool {
                Tool::Oc if light => &[Color::Rgb(210, 210, 210), Color::Rgb(31, 31, 31)],
                Tool::Oc => &[Color::Rgb(75, 75, 75), Color::Rgb(238, 238, 238)],
                Tool::Cc => &[Color::Rgb(217, 119, 87)],
                Tool::Cx if light => &[Color::Rgb(0, 0, 0)],
                Tool::Cx => &[Color::Rgb(255, 255, 255)],
                Tool::Ag => &[
                    Color::Rgb(49, 134, 255),
                    Color::Rgb(252, 65, 61),
                    Color::Rgb(0, 185, 92),
                    Color::Rgb(255, 228, 50),
                ],
            };
            for color in expected {
                assert!(
                    rect.positions().any(|p| {
                        let cell = &term.backend().buffer()[p];
                        cell.symbol() != " " && cell.fg == *color
                    }),
                    "{tool:?} lacks {color:?}"
                );
            }
        }
    }
    render(&mut app, &sessions, 80, 24, true, false);
    assert!(app.areas.logos.is_empty());
}

#[test]
fn preview_jumps_to_wrapped_match_and_turn_navigation_updates() {
    let sessions = rows();
    let mut app = App::default();
    let mut items = hits(&[1, 2]);
    items[0].turn = Some(0);
    items[0].highlights = vec![0, 1];
    app.replace(&sessions, items, None);
    let mut full = sessions[1].clone();
    full.turns = vec![
        Turn {
            user: "What happened to the needle?".into(),
            assistant: format!("{}needle found!", "长文本".repeat(240)),
            ..Default::default()
        },
        Turn {
            user: "More".into(),
            assistant: "second answer".into(),
            ..Default::default()
        },
    ];
    app.query = Editor::new("tool:cx needle found");
    app.cache = Some((1, full));
    let mut term = Terminal::new(TestBackend::new(100, 20)).unwrap();
    let view = View {
        sessions: &sessions,
        warnings: &[],
        tab: Some(Tool::Cx),
        current: false,
        zh: false,
        theme: Theme::new(true, "default"),
    };
    term.draw(|f| draw(f, &mut app, &view)).unwrap();
    assert!(app.preview.top > 10);
    assert!(term
        .backend()
        .buffer()
        .content()
        .iter()
        .any(|s| s.symbol() == "n" && s.modifier.contains(Modifier::UNDERLINED)));
    app.open_turns();
    assert_eq!(app.turn, Some(0));
    app.step(1);
    assert!(render(&mut app, &sessions, 100, 20, true, false).contains("second answer"));
    app.back();
    assert_eq!(app.index(), Some(1));
    app.step(1);
    assert!(app.loaded().is_none());
}

fn key(app: &mut App, b: &mut Browser, code: KeyCode) -> Option<Action> {
    app.handle(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)), b)
}

fn isolated_browser() -> Option<Browser> {
    // Run with a private cache and metadata database without mutating the parent test process.
    const CHILD: &str = "OCS_UI_UNIT_CHILD";
    if env::var_os(CHILD).is_none() {
        let tmp = tempfile::tempdir().unwrap();
        let child = Command::new(env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap()])
            .env(CHILD, "1")
            .env("OCS_CACHE_DIR", tmp.path())
            .env("OCS_DATA_DIR", tmp.path())
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
        assert!(tmp.path().join("index.db").exists());
        return None;
    }
    let mut b = Browser::open(Config::default(), vec![], None, false).unwrap();
    b.sessions = rows();
    b.tab = None;
    b.zh = false;
    Some(b)
}

#[test]
fn event_routing_and_confirmations() {
    use KeyCode::*;
    let Some(mut b) = isolated_browser() else {
        return;
    };
    let mut app = App::default();
    app.refresh(&b, None);
    for tool in Tool::ALL {
        for expected in [Some(tool), None] {
            render(&mut app, &b.sessions, 120, 36, true, false);
            let rect = app.areas.logos.iter().find(|(_, t)| *t == tool).unwrap().0;
            app.handle(
                Event::Mouse(MouseEvent {
                    kind: MouseEventKind::Down(MouseButton::Left),
                    column: rect.x + rect.width / 2,
                    row: rect.y + rect.height / 2,
                    modifiers: KeyModifiers::NONE,
                }),
                &mut b,
            );
            assert_eq!(b.tab, expected);
        }
    }
    key(&mut app, &mut b, Char(' '));
    key(&mut app, &mut b, Tab);
    assert_eq!(b.tab, Some(Tool::Oc));
    assert!(app.marked.is_empty());
    key(&mut app, &mut b, Home);
    key(&mut app, &mut b, Delete);
    assert!(key(&mut app, &mut b, Enter).is_none());
    assert!(app.modal.is_some());
    app.handle(Event::Paste("y\n".into()), &mut b);
    assert!(app.modal.is_some());
    let action = key(&mut app, &mut b, Char('y')).unwrap();
    assert!(suspend(&action));
    assert!(matches!(action,Action::Delete(v) if v==[0,2]));
    key(&mut app, &mut b, Down);
    key(&mut app, &mut b, Char('h'));
    key(&mut app, &mut b, Char('0'));
    key(&mut app, &mut b, Char('d'));
    let handoff = key(&mut app, &mut b, Enter).unwrap();
    assert!(!suspend(&handoff));
    assert!(matches!(handoff, Action::Handoff(0, None, 0, true, None)));
    key(&mut app, &mut b, Char('h'));
    key(&mut app, &mut b, Down);
    key(&mut app, &mut b, Enter);
    app.handle(Event::Paste("example.md".into()), &mut b);
    let export = key(&mut app, &mut b, Enter).unwrap();
    assert!(!suspend(&export));
    assert!(matches!(export,Action::Handoff(0,None,5,false,Some(path)) if path=="example.md"));
    key(&mut app, &mut b, Char('h'));
    key(&mut app, &mut b, PageDown);
    let launch = key(&mut app, &mut b, Enter).unwrap();
    assert!(suspend(&launch));
    assert!(matches!(
        launch,
        Action::Handoff(0, Some(Tool::Ag), 5, false, None)
    ));
    key(&mut app, &mut b, Char('n'));
    key(&mut app, &mut b, Down);
    key(&mut app, &mut b, Enter);
    assert!(
        matches!(key(&mut app,&mut b,Enter),Some(Action::New(Tool::Cc,dir,name)) if dir=="/demo/cli" && name=="default")
    );
    key(&mut app, &mut b, Char('t'));
    app.handle(Event::Paste("一, two".into()), &mut b);
    assert!(matches!(key(&mut app,&mut b,Enter),Some(Action::Tags(0,tags)) if tags==["一","two"]));
    key(&mut app, &mut b, Char('s'));
    key(&mut app, &mut b, Right);
    assert!(render(&mut app, &b.sessions, 100, 30, true, false).contains("week"));
    key(&mut app, &mut b, Esc);
    let tab = app.areas.tabs[3];
    app.handle(
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: tab.x,
            row: tab.y,
            modifiers: KeyModifiers::NONE,
        }),
        &mut b,
    );
    assert_eq!(b.tab, Some(Tool::Cx));
    assert_eq!(app.index(), Some(1));
    key(&mut app, &mut b, Char('/'));
    key(&mut app, &mut b, Char('4'));
    assert_eq!(app.query.text, "4");
    assert!(app.search_deadline.is_some());
    assert_eq!(app.index(), Some(1));
    key(&mut app, &mut b, Enter);
    assert!(app.search_deadline.is_none());
    assert!(app.hits.is_empty());
    key(&mut app, &mut b, Esc);
    key(&mut app, &mut b, Char('/'));
    for c in "中文查".chars() {
        key(&mut app, &mut b, Char(c));
    }
    assert!(app.search_deadline.is_none());
    assert_eq!(app.index(), Some(1));
    assert_eq!(b.tab, Some(Tool::Cx));
    key(&mut app, &mut b, Esc);
    app.modal = Some(Modal::edit(Field::Rename(1), "new title"));
    assert!(matches!(key(&mut app,&mut b,Enter),Some(Action::Rename(1,s)) if s=="new title"));
    key(&mut app, &mut b, Char('5'));
    key(&mut app, &mut b, Delete);
    assert!(app.modal.is_none() && app.status.contains("Antigravity"));
}

fn mouse(
    app: &mut App,
    b: &mut Browser,
    kind: MouseEventKind,
    column: u16,
    row: u16,
) -> Option<Action> {
    app.handle(
        Event::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }),
        b,
    )
}

fn click(app: &mut App, b: &mut Browser, cmd: Control) -> Option<Action> {
    let (rect, _) = *app.areas.buttons.iter().find(|(_, c)| *c == cmd).unwrap();
    mouse(
        app,
        b,
        MouseEventKind::Down(MouseButton::Left),
        rect.x,
        rect.y,
    )
}

#[test]
fn folds_sort_and_filter_never_mark_hidden_children() {
    use KeyCode::*;
    let Some(mut b) = isolated_browser() else {
        return;
    };
    b.tab = Some(Tool::Oc);
    b.sessions[0].updated = 30;
    b.sessions[2].updated = 20;
    b.sessions[3].updated = 10;
    let mut app = App::default();
    app.refresh(&b, None);
    app.toggle_mark();
    let screen = render(&mut app, &b.sessions, 120, 36, true, false);
    assert!(screen.contains("▼ /demo/cli  2"));
    let r = app.areas.list;
    mouse(
        &mut app,
        &mut b,
        MouseEventKind::Down(MouseButton::Left),
        r.x + 2,
        r.y,
    );
    assert_eq!(app.rows, [Row::Group(0..2), Row::Group(2..3), Row::Item(2)]);
    assert!(app.marked.is_empty());
    assert!(app.delete_targets(&b.sessions, b.tab, false).is_err());
    app.marked.insert(0);
    assert!(app.delete_targets(&b.sessions, b.tab, false).is_err());
    app.marked.clear();
    render(&mut app, &b.sessions, 120, 36, true, false);
    click(&mut app, &mut b, Control::Key(F(6)));
    assert_eq!(app.hits[0].index, 3);
    assert_eq!(app.row, 2);
    key(&mut app, &mut b, Right);
    assert_eq!(app.group().unwrap().len(), 2);
    key(&mut app, &mut b, Right);
    assert_eq!(app.index(), Some(2));
    app.toggle_mark();
    key(&mut app, &mut b, F(6));
    assert_eq!(app.index(), Some(2));
    assert!(app.marked.contains(&2));
    key(&mut app, &mut b, Char('/'));
    key(&mut app, &mut b, Char('a'));
    render(&mut app, &b.sessions, 120, 36, true, false);
    click(&mut app, &mut b, Control::Clear);
    assert!(!app.searching && app.query.text.is_empty() && app.marked.is_empty());
    assert_eq!(app.hits.len(), 3);
}

#[test]
fn right_click_targets_single_row_and_requires_delete_confirmation() {
    use KeyCode::*;
    use MouseEventKind::Down as Press;
    let Some(mut b) = isolated_browser() else {
        return;
    };
    let mut app = App::default();
    app.refresh(&b, None);
    app.toggle_mark();
    for command in [
        Control::Export,
        Control::DeleteOne,
        Control::Fork,
        Control::Key(Char('r')),
    ] {
        render(&mut app, &b.sessions, 120, 36, true, false);
        let list = app.areas.list;
        mouse(
            &mut app,
            &mut b,
            Press(MouseButton::Right),
            list.x + 1,
            list.y + 2,
        );
        assert_eq!(app.index(), Some(1));
        render(&mut app, &b.sessions, 120, 36, true, false);
        let area = app.areas.menu;
        let dy = (0..area.height)
            .find(|&y| app.menu.as_ref().unwrap().command(y.into()) == Some(command))
            .unwrap();
        let action = mouse(
            &mut app,
            &mut b,
            Press(MouseButton::Left),
            area.x,
            area.y + dy,
        );
        assert!(app.menu.is_none());
        match command {
            Control::Export => {
                app.handle(Event::Paste("out.md".into()), &mut b);
                assert!(
                    matches!(key(&mut app,&mut b,Enter),Some(Action::Export(1,p)) if p=="out.md")
                );
            }
            Control::DeleteOne => {
                assert!(matches!(&app.modal,Some(Modal::Delete{targets,..}) if targets==&[1]));
                assert!(key(&mut app, &mut b, Enter).is_none());
                key(&mut app, &mut b, Esc);
                assert!(app.marked.contains(&0));
            }
            Control::Fork => assert!(matches!(action, Some(Action::Resume(1, true, _)))),
            _ => {
                assert!(matches!(&app.modal, Some(Modal::Edit(Field::Rename(1), _))));
                key(&mut app, &mut b, Esc);
            }
        }
    }
    key(&mut app, &mut b, F(8));
    mouse(&mut app, &mut b, Press(MouseButton::Right), 3, 16);
    assert!(app.mouse_released && app.menu.is_none());
}

#[test]
fn timeline_copies_raw_messages_and_blocks_by_turn_after_scroll() {
    use super::preview_pane::CopyTarget;
    let Some(mut b) = isolated_browser() else {
        return;
    };
    let mut app = App::default();
    app.refresh(&b, None);
    let mut full = b.sessions[0].clone();
    let code = "fn main() { print(\"你好\"); }";
    let answer =
        format!("# Heading\n**Strong** and `inline`\n~~~rust\n{code}\n~~~\n~~~sql\nSELECT 42\n~~~");
    full.turns = vec![
        Turn {
            user: "*First*".into(),
            assistant: answer.clone(),
            time: 1_800_000_000_000,
            reply_time: 1_800_000_060_000,
            ..Default::default()
        },
        Turn {
            user: "Next".into(),
            assistant: "different answer".repeat(160),
            ..Default::default()
        },
    ];
    app.cache = Some((0, full));
    render(&mut app, &b.sessions, 120, 36, true, false);
    let bar = app.areas.preview_bar.unwrap().track;
    mouse(
        &mut app,
        &mut b,
        MouseEventKind::Down(MouseButton::Left),
        bar.x,
        bar.y,
    );
    let screen = render(&mut app, &b.sessions, 120, 36, true, false);
    assert!(screen.contains("Strong and inline") && !screen.contains("**Strong**"));
    for (reply, block, expected) in [
        (false, None, "*First*"),
        (true, None, answer.as_str()),
        (true, Some(0), code),
        (true, Some(1), "SELECT 42"),
    ] {
        let action = click(
            &mut app,
            &mut b,
            Control::Copy(CopyTarget {
                turn: 0,
                reply,
                block,
            }),
        );
        assert!(matches!(action,Some(Action::Copy(s)) if s==expected));
    }
    mouse(
        &mut app,
        &mut b,
        MouseEventKind::Down(MouseButton::Left),
        bar.x,
        bar.y,
    );
    mouse(
        &mut app,
        &mut b,
        MouseEventKind::Drag(MouseButton::Left),
        bar.x,
        bar.bottom(),
    );
    assert!(app.preview.top > 15);
    render(&mut app, &b.sessions, 120, 36, true, false);
    assert!(!app
        .areas
        .buttons
        .iter()
        .any(|(_, c)| matches!(c, Control::Copy(_))));
    click(&mut app, &mut b, Control::Key(KeyCode::Char('v')));
    assert!(app.fullscreen);
}

#[test]
fn drag_changes_split_and_scrolls_list_then_stops_on_release() {
    use MouseButton::Left;
    use MouseEventKind::*;
    let Some(mut b) = isolated_browser() else {
        return;
    };
    b.sessions = (0..80)
        .map(|i| Session {
            id: i.to_string(),
            group: "/demo".into(),
            ..Default::default()
        })
        .collect();
    let mut app = App::default();
    app.refresh(&b, None);
    render(&mut app, &b.sessions, 120, 24, false, true);
    let d = app.areas.divider;
    mouse(&mut app, &mut b, Down(Left), d.x, d.y);
    mouse(&mut app, &mut b, Drag(Left), 72, d.y);
    mouse(&mut app, &mut b, Up(Left), 72, d.y);
    mouse(&mut app, &mut b, Drag(Left), 35, d.y);
    render(&mut app, &b.sessions, 120, 24, false, true);
    assert_eq!(app.areas.divider.x, 72);
    let bar = app.areas.list_bar.unwrap().track;
    mouse(&mut app, &mut b, Down(Left), bar.x, bar.y);
    mouse(&mut app, &mut b, Drag(Left), bar.x, bar.bottom() - 1);
    assert_eq!(app.offset + usize::from(bar.height), app.len());
    render(&mut app, &b.sessions, 48, 20, false, true);
    assert!(app.areas.divider.is_empty());
}

#[test]
fn syntax_distinguishes_keywords_strings_numbers_and_comments() {
    let t = Theme::new(true, "default");
    let line = super::markdown::syntax("let x = (42, \"中文\"); // demo", "rust", t);
    for (word, style) in [
        ("let", t.pink),
        ("42", t.amber),
        ("\"中文\"", t.green),
        ("// demo", t.muted),
    ] {
        assert!(line
            .spans
            .iter()
            .any(|s| s.content == word && s.style.fg == style.fg));
    }
}
