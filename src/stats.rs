use crate::model::{Session, Usage};
use chrono::{DateTime, Local};
use serde::Serialize;
use std::{collections::BTreeMap, fmt::Write};

#[derive(Default, Serialize)]
pub struct Total {
    sessions: usize,
    #[serde(flatten)]
    usage: Usage,
}

impl Total {
    fn add(&mut self, u: &Usage) {
        self.sessions += 1;
        self.usage.input = self.usage.input.saturating_add(u.input);
        self.usage.output = self.usage.output.saturating_add(u.output);
        self.usage.cache_read = self.usage.cache_read.saturating_add(u.cache_read);
        self.usage.cache_write = self.usage.cache_write.saturating_add(u.cache_write);
        self.usage.reasoning = self.usage.reasoning.saturating_add(u.reasoning);
        self.usage.cost += u.cost;
    }
}

#[derive(Default, Serialize)]
pub struct Stats {
    total: Total,
    periods: BTreeMap<String, Total>,
    tools: BTreeMap<String, Total>,
    projects: BTreeMap<String, Total>,
}

impl Stats {
    pub fn from_rows<'a>(sessions: impl Iterator<Item = &'a Session>, period: &str) -> Self {
        let format = match period {
            "week" => "%G-W%V",
            "month" => "%Y-%m",
            _ => "%Y-%m-%d",
        };
        let mut report = Self::default();
        for s in sessions {
            let date = DateTime::from_timestamp_millis(s.updated)
                .filter(|_| s.updated > 0)
                .map(|d| d.with_timezone(&Local).format(format).to_string())
                .unwrap_or_else(|| "?".into());
            report.total.add(&s.usage);
            report.periods.entry(date).or_default().add(&s.usage);
            report
                .tools
                .entry(s.tool.name().into())
                .or_default()
                .add(&s.usage);
            report
                .projects
                .entry(s.group.clone())
                .or_default()
                .add(&s.usage);
        }
        report
    }

    pub fn render(&self, zh: bool) -> String {
        let mut out = String::new();
        let mut section = |heading: &str, name: &str, t: &Total| {
            if !heading.is_empty() {
                let _ = writeln!(out, "\n{heading}");
            }
            let u = &t.usage;
            let _ = writeln!(
                out,
                "{name}  ×{}  ↑{} ↓{}  R{} W{}  ∑{}  USD {:.4}",
                t.sessions, u.input, u.output, u.cache_read, u.cache_write, u.reasoning, u.cost
            );
        };
        let (legend, total, tools, trend, projects) = if zh {
            (
                "↑ 输入  ↓ 输出  R/W 缓存  ∑ 推理  USD 已记录费用",
                "总计",
                "工具",
                "趋势 · 按最后活动",
                "项目 · 按输入与输出",
            )
        } else {
            (
                "↑ In  ↓ Out  R/W Cache  ∑ Reasoning  USD Reported cost",
                "Total",
                "Tools",
                "Trend · last activity",
                "Projects · by input + output",
            )
        };
        section(legend, total, &self.total);
        for (i, (label, t)) in self.tools.iter().enumerate() {
            section(if i == 0 { tools } else { "" }, label, t);
        }
        for (i, (label, t)) in self.periods.iter().rev().enumerate() {
            section(if i == 0 { trend } else { "" }, label, t);
        }
        let mut ranked: Vec<_> = self.projects.iter().collect();
        ranked
            .sort_by_key(|(_, t)| std::cmp::Reverse(t.usage.input.saturating_add(t.usage.output)));
        for (i, (label, t)) in ranked.into_iter().enumerate() {
            section(if i == 0 { projects } else { "" }, label, t);
        }
        out.trim().into()
    }
}
