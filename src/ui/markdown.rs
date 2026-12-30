//! Render CommonMark to terminal lines. Links and inline HTML remain inert.
use super::theme::{clean, Theme};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

pub(super) enum Block {
    Text(Line<'static>),
    Code(String, String),
}

fn parser(text: &str) -> Parser<'_> {
    Parser::new_ext(
        text,
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS,
    )
}

fn read_code(events: &mut Parser<'_>) -> String {
    let mut code = String::new();
    for event in events {
        match event {
            Event::End(TagEnd::CodeBlock) => break,
            Event::Text(s) => code.push_str(&s),
            _ => {}
        }
    }
    if code.ends_with('\n') {
        code.pop();
    }
    code
}

pub(super) fn code_blocks(text: &str) -> Vec<String> {
    let mut events = parser(text);
    let mut blocks = vec![];
    while let Some(event) = events.next() {
        if let Event::Start(Tag::CodeBlock(_)) = event {
            let code = read_code(&mut events);
            if !code.is_empty() {
                blocks.push(code);
            }
        }
    }
    blocks
}

pub(super) fn render(text: &str, base: Style, t: Theme, mut emit: impl FnMut(Block)) {
    let mut style = base;
    let mut styles = vec![];
    let mut lists = vec![];
    let mut links = vec![];
    let mut spans = vec![];
    let mut events = parser(text);
    let flush = |spans: &mut Vec<Span<'static>>, emit: &mut dyn FnMut(Block)| {
        if !spans.is_empty() {
            emit(Block::Text(Line::from(std::mem::take(spans))));
        }
    };
    while let Some(event) = events.next() {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                flush(&mut spans, &mut emit);
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => {
                        clean(info.split_whitespace().next().unwrap_or_default())
                    }
                    CodeBlockKind::Indented => String::new(),
                };
                let code = read_code(&mut events);
                if !code.is_empty() {
                    emit(Block::Code(lang, code));
                }
            }
            Event::Start(tag) => {
                styles.push(style);
                match tag {
                    Tag::Heading { .. } | Tag::TableHead => {
                        style = t.amber.add_modifier(Modifier::BOLD)
                    }
                    Tag::Emphasis => style = style.add_modifier(Modifier::ITALIC),
                    Tag::Strong => style = style.add_modifier(Modifier::BOLD),
                    Tag::Strikethrough => style = style.add_modifier(Modifier::CROSSED_OUT),
                    Tag::BlockQuote(_) => {
                        style = t.muted.add_modifier(Modifier::ITALIC);
                        spans.push(Span::styled("│ ", t.blue));
                    }
                    Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => {
                        links.push(dest_url);
                        style = t.blue.add_modifier(Modifier::UNDERLINED);
                    }
                    Tag::List(first) => {
                        flush(&mut spans, &mut emit);
                        lists.push(first);
                    }
                    Tag::Item => {
                        let pad = "  ".repeat(lists.len().saturating_sub(1));
                        let label = if let Some(Some(n)) = lists.last_mut() {
                            let label = format!("{pad}{n}. ");
                            *n = n.saturating_add(1);
                            label
                        } else {
                            format!("{pad}• ")
                        };
                        spans.push(Span::styled(label, t.amber));
                    }
                    Tag::TableCell if !spans.is_empty() => spans.push(Span::styled(" │ ", t.muted)),
                    _ => {}
                }
            }
            Event::End(tag) => {
                style = styles.pop().unwrap_or(base);
                match tag {
                    TagEnd::Paragraph
                    | TagEnd::Heading(_)
                    | TagEnd::Item
                    | TagEnd::BlockQuote(_)
                    | TagEnd::TableHead
                    | TagEnd::TableRow
                    | TagEnd::HtmlBlock => flush(&mut spans, &mut emit),
                    TagEnd::List(_) => {
                        lists.pop();
                    }
                    TagEnd::Link | TagEnd::Image => {
                        if let Some(url) = links.pop() {
                            if !url.is_empty()
                                && spans
                                    .last()
                                    .is_none_or(|s| s.content.as_ref() != url.as_ref())
                            {
                                spans.push(Span::styled(format!(" ({})", clean(&url)), t.muted));
                            }
                        }
                    }
                    _ => {}
                }
            }
            Event::SoftBreak | Event::HardBreak => flush(&mut spans, &mut emit),
            Event::Text(s) | Event::InlineHtml(s) => spans.push(Span::styled(clean(&s), style)),
            Event::Html(s) => {
                for line in s.lines() {
                    spans.push(Span::styled(clean(line), style));
                    flush(&mut spans, &mut emit);
                }
            }
            Event::Code(s) => spans.push(Span::styled(clean(&s), t.green)),
            Event::Rule => {
                spans.push(Span::styled("────────────", t.muted));
                flush(&mut spans, &mut emit);
            }
            Event::TaskListMarker(done) => {
                spans.push(Span::styled(if done { "[✓] " } else { "[ ] " }, t.green))
            }
            _ => {}
        }
    }
    flush(&mut spans, &mut emit);
}

// A small, linear lexer for the most common tokens in fenced snippets. Never
// execute an external highlighter or interpret escape sequences from the logs.
pub(super) fn syntax(raw: &str, lang: &str, t: Theme) -> Line<'static> {
    let value = clean(&raw.replace('\t', "    "));
    let hash_comments = matches!(
        lang,
        "py" | "python"
            | "sh"
            | "bash"
            | "zsh"
            | "yaml"
            | "yml"
            | "toml"
            | "ruby"
            | "rb"
            | "powershell"
            | "ps1"
    );
    let sql = matches!(lang, "sql" | "sqlite" | "postgresql" | "mysql");
    let mut spans = vec![];
    let mut rest = value.as_str();
    while let Some(c) = rest.chars().next() {
        let (len, style) = if (hash_comments && c == '#')
            || (sql && rest.starts_with("--"))
            || (!hash_comments && !sql && rest.starts_with("//"))
        {
            (rest.len(), t.muted.add_modifier(Modifier::ITALIC))
        } else if matches!(c, '\'' | '"' | '`') {
            let mut escaped = false;
            let mut end = rest.len();
            for (i, ch) in rest.char_indices().skip(1) {
                if !escaped && ch == c {
                    end = i + ch.len_utf8();
                    break;
                }
                escaped = !escaped && ch == '\\';
            }
            (end, t.green)
        } else if c.is_alphanumeric() || c == '_' {
            let end = rest
                .find(|ch: char| !ch.is_alphanumeric() && ch != '_')
                .unwrap_or(rest.len());
            let word = &rest[..end];
            let style = if c.is_ascii_digit() {
                t.amber
            } else if matches!(
                word.to_ascii_lowercase().as_str(),
                "fn" | "pub"
                    | "let"
                    | "mut"
                    | "impl"
                    | "use"
                    | "struct"
                    | "enum"
                    | "match"
                    | "trait"
                    | "mod"
                    | "type"
                    | "self"
                    | "if"
                    | "else"
                    | "elif"
                    | "for"
                    | "while"
                    | "loop"
                    | "in"
                    | "of"
                    | "return"
                    | "break"
                    | "continue"
                    | "new"
                    | "true"
                    | "false"
                    | "none"
                    | "null"
                    | "def"
                    | "import"
                    | "from"
                    | "as"
                    | "with"
                    | "try"
                    | "catch"
                    | "except"
                    | "raise"
                    | "throw"
                    | "async"
                    | "await"
                    | "class"
                    | "const"
                    | "var"
                    | "function"
                    | "func"
                    | "package"
                    | "export"
                    | "default"
                    | "interface"
                    | "public"
                    | "private"
                    | "static"
                    | "void"
                    | "int"
                    | "string"
                    | "bool"
                    | "select"
                    | "where"
                    | "create"
                    | "index"
                    | "join"
                    | "order"
                    | "by"
                    | "desc"
                    | "asc"
                    | "table"
                    | "on"
                    | "and"
                    | "or"
                    | "not"
                    | "insert"
                    | "into"
                    | "update"
                    | "delete"
                    | "limit"
                    | "values"
                    | "group"
                    | "set"
            ) {
                t.pink.add_modifier(Modifier::BOLD)
            } else if rest[end..].starts_with(['(', '!']) {
                t.blue
            } else {
                Style::default()
            };
            (end, style)
        } else {
            let n = rest
                .find(|ch: char| {
                    ch.is_alphanumeric() || matches!(ch, '_' | '#' | '/' | '-' | '\'' | '"' | '`')
                })
                .unwrap_or(rest.len());
            (n.max(c.len_utf8()), t.muted)
        };
        spans.push(Span::styled(rest[..len].to_owned(), style));
        rest = &rest[len..];
    }
    Line::from(spans)
}
