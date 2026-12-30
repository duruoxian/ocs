use crate::model::{Session, Turn};
use std::fmt::Write;

// Don't replay terminal escape sequences when an export is printed to a TTY.
fn clean(mut text: String) -> String {
    text.retain(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'));
    text
}

fn section(out: &mut String, heading: &str, text: &str) {
    if !text.is_empty() {
        let _ = writeln!(out, "\n### {heading}\n\n{text}");
    }
}

fn turn(out: &mut String, index: usize, t: &Turn, answer: bool, details: bool) {
    if t.user.is_empty()
        && (!answer || t.assistant.is_empty())
        && (!details || t.details.is_empty())
    {
        return;
    }
    let _ = writeln!(out, "\n## Turn {}", index + 1);
    section(out, "User", &t.user);
    if details {
        section(out, "Activity", &t.details);
    }
    if answer {
        section(out, "Assistant", &t.assistant);
    }
}

fn project(s: &Session) -> &str {
    if s.directory.is_empty() {
        &s.worktree
    } else {
        &s.directory
    }
}

fn metadata(out: &mut String, s: &Session) {
    let _ = writeln!(
        out,
        "\n- **Session** {}\n- **Project** {}",
        s.key(),
        project(s)
    );
    if !s.model.is_empty() {
        let _ = writeln!(out, "- **Model** {}", s.model);
    }
}

pub fn markdown(s: &Session) -> String {
    let mut out = format!("# {}\n", s.title);
    metadata(&mut out, s);
    for (i, t) in s.turns.iter().enumerate() {
        turn(&mut out, i, t, true, true);
    }
    clean(out)
}

/// Pass only the selected history. Local notes and tool traces stay private.
pub fn handoff(s: &Session, recent: usize, changes: bool) -> String {
    let mut out = String::from("# Continue this coding session\n");
    metadata(&mut out, s);
    let _ = writeln!(out, "\n## Goal\n\n{}", s.title);
    if changes {
        out.push_str("\n## Recorded changes\n\n");
        if s.files == 0 && s.additions == 0 && s.deletions == 0 {
            out.push_str("No file changes recorded. Check the current working tree.\n");
        } else {
            let _ = writeln!(
                out,
                "{} files, +{} / -{} lines.",
                s.files, s.additions, s.deletions
            );
        }
    }
    out.push_str("\n## Next steps\n\nUse the following conversation as historical context. Verify the current project state, identify unfinished user requests and continue from there. Ask for clarification if the next step is unclear.\n");
    let first = if recent == 0 {
        0
    } else {
        s.turns.len().saturating_sub(recent)
    };
    let last_answer = s.turns.iter().rposition(|t| !t.assistant.trim().is_empty());
    for (i, t) in s.turns.iter().enumerate().skip(first) {
        turn(&mut out, i, t, recent != 0 || Some(i) == last_answer, false);
    }
    clean(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Session {
        Session {
            title: "Test".into(),
            directory: "项目".into(),
            files: 2,
            additions: 4,
            deletions: 1,
            turns: vec![
                Turn {
                    user: "First".into(),
                    assistant: "Earlier".into(),
                    details: "Activity detail".into(),
                    ..Turn::default()
                },
                Turn {
                    user: "Second".into(),
                    assistant: "Latest".into(),
                    ..Turn::default()
                },
                Turn {
                    user: "Unanswered".into(),
                    ..Turn::default()
                },
            ],
            ..Session::default()
        }
    }

    #[test]
    fn selected_context_excludes_private_metadata_and_activity() {
        let mut s = sample();
        s.meta.note = "Private".into();
        let full = handoff(&s, 0, true);
        for term in [
            "项目",
            "First",
            "Second",
            "Latest",
            "Unanswered",
            "2 files, +4 / -1",
        ] {
            assert!(full.contains(term));
        }
        for term in ["Earlier", "Activity detail", "Private"] {
            assert!(!full.contains(term));
        }
        let recent = handoff(&s, 2, false);
        assert!(!recent.contains("First") && !recent.contains("Recorded changes"));
        assert!(recent.contains("Latest") && recent.contains("Unanswered"));
        assert!(handoff(&s, usize::MAX, false).contains("Earlier"));
    }

    #[test]
    fn full_export_retains_details_and_long_multiline_answers() {
        let mut s = sample();
        let code = format!("~~~rust\n{}\n~~~", "测试".repeat(9000));
        s.turns[2].assistant.clone_from(&code);
        s.title = "Title\x1b]52;c;\x07".into();
        let md = markdown(&s);
        assert!(md.contains(&code) && md.contains("Activity detail") && md.contains("Earlier"));
        assert!(!md.contains(['\x07', '\x1b']));
    }
}
