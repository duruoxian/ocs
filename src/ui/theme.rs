use crate::model::Tool;
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

#[derive(Clone, Copy)]
pub(super) struct Theme {
    pub muted: Style,
    pub blue: Style,
    pub amber: Style,
    pub pink: Style,
    pub green: Style,
    pub danger: Style,
    pub selected: Style,
    pub matched: Style,
    pub badge: [Style; 4],
}

impl Theme {
    pub fn new(color: bool, name: &str) -> Self {
        let light = name.eq_ignore_ascii_case("light");
        let plain = Style::default();
        let bold = plain.add_modifier(Modifier::BOLD);
        let fg = |dark, bright| {
            if !color {
                plain
            } else if light {
                plain.fg(bright)
            } else {
                plain.fg(dark)
            }
        };
        let blue = fg(Color::Rgb(128, 178, 255), Color::Rgb(21, 81, 180));
        let amber = fg(Color::Rgb(241, 187, 102), Color::Rgb(139, 75, 6));
        let pink = fg(Color::Rgb(226, 149, 218), Color::Rgb(155, 48, 139));
        let muted = if color {
            fg(Color::Rgb(149, 158, 177), Color::Rgb(87, 96, 114))
        } else {
            plain.add_modifier(Modifier::DIM)
        };
        let selected = if color {
            plain.bg(if light {
                Color::Rgb(215, 232, 255)
            } else {
                Color::Rgb(37, 61, 96)
            })
        } else {
            plain.add_modifier(Modifier::REVERSED)
        };
        Self {
            muted,
            blue,
            amber,
            pink,
            selected,
            green: fg(Color::Rgb(144, 207, 172), Color::Rgb(14, 106, 67)),
            danger: fg(Color::Rgb(255, 128, 133), Color::Rgb(176, 30, 37)).patch(bold),
            matched: amber.add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            badge: [
                blue,
                fg(Color::Rgb(217, 119, 87), Color::Rgb(170, 73, 39)),
                fg(Color::Rgb(238, 238, 238), Color::Rgb(32, 40, 55)),
                fg(Color::Rgb(182, 155, 255), Color::Rgb(94, 57, 167)),
            ],
        }
    }

    pub fn brand(self, tool: Tool) -> Style {
        self.badge[match tool {
            Tool::Oc => 0,
            Tool::Cc => 1,
            Tool::Cx => 2,
            Tool::Ag => 3,
        }]
    }
}

// Session titles, notes and logs may contain control characters. Never draw them verbatim.
pub(super) fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

pub(super) fn clip(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if text.width() <= width {
        return text.to_owned();
    }
    let mut used = 0;
    let mut title = text
        .chars()
        .take_while(|c| {
            used += c.width().unwrap_or(0);
            used < width
        })
        .collect::<String>();
    title.push('…');
    title
}

pub(super) fn tr(zh: bool, cn: &'static str, en: &'static str) -> &'static str {
    if zh {
        cn
    } else {
        en
    }
}

const AG: &str = "\
.......##.......
......####......
.....######.....
.....##..##.....
....###..###....
....##....##....
...###....###...
...##......##...
..###......###..
..##...##...##..
.###..####..###.
.##..##..##..##.
###.##....##.###
#####......#####
.###........###.
..#..........#..";

fn mark(grid: &str, style: Style) -> Vec<Line<'static>> {
    let pixels = grid.lines().collect::<Vec<_>>();
    pixels
        .as_chunks::<2>()
        .0
        .iter()
        .map(|rows| {
            let line = rows[0]
                .bytes()
                .zip(rows[1].bytes())
                .map(|p| match p {
                    (b'#', b'#') => '█',
                    (b'#', _) => '▀',
                    (_, b'#') => '▄',
                    _ => ' ',
                })
                .collect::<String>();
            Line::styled(line, style)
        })
        .collect()
}

fn opencode(t: Theme) -> Vec<Line<'static>> {
    let mut lines = vec![Line::default(); 8];
    for (i, (left, right)) in [
        ("                   ", "             ▄     "),
        ("█▀▀█ █▀▀█ █▀▀█ █▀▀▄", "█▀▀▀ █▀▀█ █▀▀█ █▀▀█"),
        ("█  █ █  █ █▀▀▀ █  █", "█    █  █ █  █ █▀▀▀"),
        ("▀▀▀▀ █▀▀▀ ▀▀▀▀ ▀  ▀", "▀▀▀▀ ▀▀▀▀ ▀▀▀▀ ▀▀▀▀"),
    ]
    .into_iter()
    .enumerate()
    {
        lines[i + 2] = Line::from(vec![
            Span::styled(left, t.muted),
            Span::raw(" "),
            Span::styled(right, t.brand(Tool::Cx).add_modifier(Modifier::BOLD)),
        ]);
    }
    lines
}

pub(super) fn logos(tab: Option<Tool>, width: u16, t: Theme) -> Vec<Line<'static>> {
    let mut marks = vec![];
    if matches!(tab, None | Some(Tool::Oc)) && (tab.is_some() || width >= 99) {
        marks.push(opencode(t));
    }
    for (tool, grid) in [
        (Tool::Cc, include_str!("../../logo-assets/claude-mark.txt")),
        (Tool::Cx, include_str!("../../logo-assets/openai-mark.txt")),
        (Tool::Ag, AG),
    ] {
        if tab.is_none() || tab == Some(tool) {
            marks.push(mark(grid, t.brand(tool)));
        }
    }
    (0..8)
        .map(|row| {
            let mut parts = vec![];
            for (i, rows) in marks.iter().enumerate() {
                if i > 0 {
                    parts.push(Span::raw("    "));
                }
                if rows[row].width() == 0 {
                    parts.push(Span::raw(" ".repeat(39)));
                } else {
                    parts.extend(rows[row].spans.iter().cloned());
                }
            }
            Line::from(parts).centered()
        })
        .collect()
}
