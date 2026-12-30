use crate::model::Tool;
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

#[derive(Clone, Copy)]
pub(super) struct Theme {
    color: bool,
    light: bool,
    pub surface: Style,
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
            color,
            light,
            surface: if color && !light {
                plain
                    .bg(Color::Rgb(17, 21, 30))
                    .fg(Color::Rgb(220, 225, 236))
            } else {
                plain
            },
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

    // Brand artwork uses its own palette, independent of selection and badge contrast.
    fn ink(self, rgb: u32) -> Style {
        if !self.color {
            return Style::default();
        }
        Style::default().fg(Color::Rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8))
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

fn mark(grid: &str, tool: Tool, t: Theme) -> Vec<Line<'static>> {
    let pixels = grid.lines().collect::<Vec<_>>();
    pixels
        .as_chunks::<2>()
        .0
        .iter()
        .enumerate()
        .map(|(y, rows)| {
            let spans = rows[0]
                .bytes()
                .zip(rows[1].bytes())
                .enumerate()
                .map(|(x, p)| {
                    let glyph = match p {
                        (b'#', b'#') => "█",
                        (b'#', _) => "▀",
                        (_, b'#') => "▄",
                        _ => " ",
                    };
                    let rgb = match tool {
                        Tool::Cc => 0xd97757,
                        Tool::Cx => {
                            if t.light {
                                0x000000
                            } else {
                                0xffffff
                            }
                        }
                        Tool::Ag => match (x, y) {
                            (0..=5, 1..=3) => 0x00b95c,
                            (0..=7, 0) | (6..=7, 1) => 0xffe432,
                            (8..=9, 0) => 0xfbbc04,
                            (10.., 1..=3) => 0xfc413d,
                            _ => 0x3186ff,
                        },
                        Tool::Oc => unreachable!("OpenCode uses its own wordmark"),
                    };
                    Span::styled(glyph, t.ink(rgb))
                })
                .collect::<Vec<_>>();
            Line::from(spans)
        })
        .collect()
}

fn opencode(t: Theme) -> Vec<Line<'static>> {
    let (open, code) = if t.light {
        (0xd2d2d2, 0x1f1f1f)
    } else {
        (0x4b4b4b, 0xeeeeee)
    };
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
            Span::styled(left, t.ink(open)),
            Span::raw(" "),
            Span::styled(right, t.ink(code)),
        ]);
    }
    lines
}

pub(super) fn logo(tool: Tool, t: Theme) -> Vec<Line<'static>> {
    let grid = match tool {
        Tool::Oc => return opencode(t),
        Tool::Cc => include_str!("../../logo-assets/claude-mark.txt"),
        Tool::Cx => include_str!("../../logo-assets/openai-mark.txt"),
        Tool::Ag => AG,
    };
    mark(grid, tool, t)
}
