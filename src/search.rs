use crate::{
    grouping,
    model::{Session, Tool},
    store::index::Index,
};
use anyhow::Result;
use nucleo_matcher::{
    pattern::{AtomKind, CaseMatching, Normalization, Pattern},
    Config, Matcher, Utf32Str,
};

#[derive(Clone, Debug, Default)]
pub struct Hit {
    pub index: usize,
    pub turn: Option<usize>,
    pub highlights: Vec<usize>,
}

#[derive(Default)]
pub(crate) struct Query {
    pub text: String,
    tool: Option<Tool>,
    dir: String,
    tag: String,
    since: Option<i64>,
}

impl Query {
    pub fn parse(raw: &str) -> Result<Self> {
        let mut q = Self::default();
        let mut words = Vec::new();
        for word in raw.split_whitespace() {
            if let Some(t) = word.strip_prefix("tool:") {
                q.tool = Some(t.parse().map_err(anyhow::Error::msg)?);
            } else if let Some(dir) = word.strip_prefix("dir:") {
                q.dir = dir.to_lowercase();
            } else if let Some(tag) = word.strip_prefix("tag:") {
                q.tag = tag.to_lowercase();
            } else if let Some(days) = word
                .strip_prefix('>')
                .and_then(|w| w.strip_suffix('d'))
                .and_then(|d| d.parse::<u32>().ok())
            {
                q.since =
                    Some(chrono::Utc::now().timestamp_millis() - i64::from(days) * 86_400_000);
            } else {
                words.push(word);
            }
        }
        q.text = words.join(" ");
        Ok(q)
    }

    fn accepts(&self, s: &Session) -> bool {
        self.tool.is_none_or(|tool| s.tool == tool)
            && self.since.is_none_or(|since| s.updated >= since)
            && (self.dir.is_empty()
                || s.directory.to_lowercase().contains(&self.dir)
                || s.workspaces
                    .iter()
                    .any(|p| p.to_lowercase().contains(&self.dir)))
            && (self.tag.is_empty() || s.meta.tags.iter().any(|t| t.to_lowercase() == self.tag))
    }
}

pub fn search(
    index: &Index,
    sessions: &[Session],
    tab: Option<Tool>,
    focus: Option<&str>,
    raw: &str,
) -> Result<Vec<Hit>> {
    let q = Query::parse(raw)?;
    let eligible = sessions
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            tab.is_none_or(|t| s.tool == t)
                && q.accepts(s)
                && focus.is_none_or(|dir| {
                    grouping::under(&s.directory, dir)
                        || s.workspaces.iter().any(|p| grouping::under(p, dir))
                })
        })
        .collect::<Vec<_>>();
    if eligible.is_empty() {
        return Ok(Vec::new());
    }
    let turns = index.matches(&q.text, eligible.iter().map(|(_, s)| s.key()))?;
    let pattern = Pattern::new(
        &q.text,
        CaseMatching::Ignore,
        Normalization::Smart,
        AtomKind::Fuzzy,
    );
    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut buf = Vec::new();
    let mut ranked = Vec::new();
    let literal = q.text.to_lowercase();
    for (idx, s) in eligible {
        let mut marks = Vec::new();
        let turn = turns.get(&s.key()).copied();
        let score = if q.text.is_empty() {
            0
        } else if let Some(score) =
            pattern.indices(Utf32Str::new(&s.title, &mut buf), &mut matcher, &mut marks)
        {
            if s.title.to_lowercase().contains(&literal) {
                score + 1000
            } else {
                score
            }
        } else if turn.is_some() {
            marks.clear();
            100
        } else if [&s.directory, &s.id, &s.meta.note, &s.model, &s.project_name]
            .iter()
            .any(|p| p.to_lowercase().contains(&literal))
        {
            marks.clear();
            1
        } else {
            continue;
        };
        marks.sort_unstable();
        marks.dedup();
        let hit = Hit {
            index: idx,
            turn,
            highlights: marks.into_iter().map(|n| n as usize).collect(),
        };
        ranked.push((s.meta.pinned, score, hit));
    }
    ranked.sort_by_key(|(pin, score, _)| std::cmp::Reverse((*pin, *score)));
    Ok(ranked.into_iter().map(|(_, _, hit)| hit).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters_compose_with_unicode_title_ranking() {
        let dir = tempfile::tempdir().unwrap();
        let db = Index::open(&dir.path().join("i"), &dir.path().join("m")).unwrap();
        let mut a = Session {
            tool: Tool::Cc,
            title: "重组目录构建".into(),
            directory: "/ocs".into(),
            updated: chrono::Utc::now().timestamp_millis(),
            ..Default::default()
        };
        a.meta.tags.push("Bug".into());
        let mut b = a.clone();
        b.title = "重构".into();
        let sessions = [a, b];
        let hits = search(
            &db,
            &sessions,
            None,
            None,
            "tool:cc dir:ocs tag:bug >7d 重构",
        )
        .unwrap();
        assert_eq!(hits[0].index, 1);
        assert_eq!(hits[1].highlights, [0, 4]);
        assert!(search(&db, &sessions, None, None, "198")
            .unwrap()
            .is_empty());
        assert!(search(&db, &sessions, Some(Tool::Oc), None, "tool:cc")
            .unwrap()
            .is_empty());
    }
}
