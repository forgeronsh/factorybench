//! The results of a run: scores per method and per model, per tier and language, the raw
//! numbers, paired comparisons. Printed as a terminal table, written as Markdown and JSON.
//!
//! The scores are those of the bench (`scoring.rs`, a port of `report.py`); nothing is
//! redefined here. The model-choice score (`modelscore.rs`) is added when a run has several
//! models.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use serde::Serialize;

use crate::scoring::{AbResult, Aggregate, RunRow, WEIGHTS, ab, aggregate};
use crate::store::{CellResult, Verdict};

const COLS: &[&str] = &[
    "overall",
    "core",
    "success",
    "reliability",
    "cost",
    "speed",
    "scope",
    "messages",
    "review",
];

#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub method: String,
    pub model: String,
    pub scores: Aggregate,
    pub runs: usize,
    pub passes: usize,
    pub mean_tokens: f64,
    pub mean_seconds: f64,
    pub mean_cost_usd: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub name: String,
    pub runs: usize,
    pub tasks: usize,
    pub methods: Vec<String>,
    pub models: Vec<String>,
    /// Per method, over every model.
    pub by_method: Vec<Group>,
    /// Per method and model.
    pub by_method_model: Vec<Group>,
    pub by_tier: Vec<(String, Group)>,
    pub by_lang: Vec<(String, Group)>,
    pub comparisons: Vec<AbResult>,
    pub errors: Vec<String>,
    pub cost_usd: f64,
    /// The model-choice score per language, over every method; empty with a single model.
    pub model_choice: Vec<crate::modelscore::ModelCell>,
    /// Scores that are not defined by `report.py`, by name (for example the model-choice
    /// score of the bench, when it lands).
    pub extra: BTreeMap<String, f64>,
}

fn mean(v: impl Iterator<Item = f64>) -> f64 {
    let (s, n) = v.fold((0.0, 0usize), |(s, n), x| (s + x, n + 1));
    if n == 0 { 0.0 } else { s / n as f64 }
}

fn group(method: &str, model: &str, rows: &[&RunRow]) -> Group {
    Group {
        method: method.to_owned(),
        model: model.to_owned(),
        scores: aggregate(rows),
        runs: rows.len(),
        passes: rows.iter().filter(|r| r.pass).count(),
        mean_tokens: mean(rows.iter().map(|r| r.tokens + r.review_tokens)),
        mean_seconds: mean(rows.iter().map(|r| r.seconds)),
        mean_cost_usd: mean(rows.iter().map(|r| r.cost_usd)),
    }
}

/// Builds the report. `results` adds the errors (cells without a row) and the cost of the run.
pub fn build(name: &str, rows: &[RunRow], results: &[CellResult]) -> Report {
    let methods: Vec<String> = rows
        .iter()
        .map(|r| r.method.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let models: Vec<String> = rows
        .iter()
        .map(|r| r.model.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let of =
        |f: &dyn Fn(&RunRow) -> bool| -> Vec<&RunRow> { rows.iter().filter(|r| f(r)).collect() };
    let by_method = methods
        .iter()
        .map(|m| group(m, "all", &of(&|r| &r.method == m)))
        .collect();
    let mut by_method_model = Vec::new();
    for m in &methods {
        for md in &models {
            let sel = of(&|r| &r.method == m && &r.model == md);
            if !sel.is_empty() {
                by_method_model.push(group(m, md, &sel));
            }
        }
    }
    let tiers: BTreeSet<u32> = rows.iter().map(|r| r.tier).collect();
    let langs: BTreeSet<&str> = rows.iter().map(|r| r.lang.as_str()).collect();
    let mut by_tier = Vec::new();
    let mut by_lang = Vec::new();
    for m in &methods {
        for t in &tiers {
            let sel = of(&|r| &r.method == m && r.tier == *t);
            if !sel.is_empty() {
                by_tier.push((format!("tier {t}"), group(m, "all", &sel)));
            }
        }
        for l in &langs {
            let sel = of(&|r| &r.method == m && r.lang == *l);
            if !sel.is_empty() {
                by_lang.push(((*l).to_owned(), group(m, "all", &sel)));
            }
        }
    }
    let mut comparisons = Vec::new();
    for (i, a) in methods.iter().enumerate() {
        for b in methods.iter().skip(i + 1) {
            if let Some(c) = ab(rows, a, b) {
                comparisons.push(c);
            }
        }
    }
    let errors = results
        .iter()
        .filter(|r| r.verdict == Verdict::Error)
        .map(|r| format!("{}: {}", r.id, r.error.as_deref().unwrap_or("error")))
        .collect();
    let model_choice = if models.len() > 1 {
        crate::modelscore::model_cells(rows)
    } else {
        Vec::new()
    };
    Report {
        name: name.to_owned(),
        runs: rows.len(),
        tasks: rows
            .iter()
            .map(|r| r.task.as_str())
            .collect::<BTreeSet<_>>()
            .len(),
        methods,
        models,
        by_method,
        by_method_model,
        by_tier,
        by_lang,
        comparisons,
        errors,
        cost_usd: results.iter().fold(0.0, |s, r| s + r.cost_usd),
        extra: BTreeMap::new(),
        model_choice,
    }
}

/// A table of text cells, rendered aligned for a terminal or as Markdown.
pub struct Table {
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
}

impl Table {
    pub fn new(headers: &[&str]) -> Self {
        Self {
            headers: headers.iter().map(|s| (*s).to_owned()).collect(),
            rows: Vec::new(),
        }
    }

    pub fn row(&mut self, cells: Vec<String>) {
        self.rows.push(cells);
    }

    pub fn terminal(&self) -> String {
        let n = self.headers.len();
        let mut w: Vec<usize> = self.headers.iter().map(|h| h.chars().count()).collect();
        for r in &self.rows {
            for (i, c) in r.iter().enumerate().take(n) {
                if let Some(x) = w.get_mut(i) {
                    *x = (*x).max(c.chars().count());
                }
            }
        }
        let line = |cells: &[String]| -> String {
            let mut s = String::new();
            for (i, c) in cells.iter().enumerate() {
                let width = w.get(i).copied().unwrap_or(0);
                // first column left, numbers right
                if i == 0 {
                    let _ = write!(s, "{c:<width$}");
                } else {
                    let _ = write!(s, "  {c:>width$}");
                }
            }
            s
        };
        let mut out = line(&self.headers);
        out.push('\n');
        out.push_str(&"─".repeat(out.trim_end().chars().count()));
        for r in &self.rows {
            out.push('\n');
            out.push_str(&line(r));
        }
        out
    }

    pub fn markdown(&self) -> String {
        let mut out = format!(
            "| {} |\n|{}\n",
            self.headers.join(" | "),
            "---|".repeat(self.headers.len())
        );
        for r in &self.rows {
            out.push_str(&format!("| {} |\n", r.join(" | ")));
        }
        out
    }
}

fn score_cells(a: &Aggregate) -> Vec<String> {
    COLS.iter()
        .map(|c| a.get(c).map_or("n/a".to_owned(), |v| format!("{v:.1}")))
        .collect()
}

fn group_row(label: String, g: &Group) -> Vec<String> {
    let mut v = vec![label, format!("{}/{}", g.passes, g.runs)];
    v.extend(score_cells(&g.scores));
    v.push(format!("{}k", (g.mean_tokens / 1000.0).round()));
    v.push(format!("{:.0}s", g.mean_seconds));
    v.push(format!("${:.2}", g.mean_cost_usd));
    v
}

const GROUP_HEADERS: &[&str] = &[
    "", "pass", "overall", "core", "success", "reliab.", "cost", "speed", "scope", "msgs",
    "review", "tokens", "time", "$/run",
];

fn group_table(first: &str, groups: &[(String, &Group)]) -> Table {
    let mut h = GROUP_HEADERS.to_vec();
    h[0] = first;
    let mut t = Table::new(&h);
    for (l, g) in groups {
        t.row(group_row(l.clone(), g));
    }
    t
}

impl Report {
    fn method_table(&self) -> Table {
        group_table(
            "method",
            &self
                .by_method
                .iter()
                .map(|g| (g.method.clone(), g))
                .collect::<Vec<_>>(),
        )
    }

    fn model_table(&self) -> Table {
        group_table(
            "method / model",
            &self
                .by_method_model
                .iter()
                .map(|g| (format!("{} / {}", g.method, g.model), g))
                .collect::<Vec<_>>(),
        )
    }

    fn ab_lines(&self) -> Vec<String> {
        self.comparisons
            .iter()
            .map(|c| {
                format!(
                    "{} vs {}: pass {:+.2} [{:+.2}, {:+.2}] {}; tokens x{:.2} [x{:.2}, x{:.2}] {} ({} paired tasks)",
                    c.b, c.a, c.pass_diff.mean, c.pass_diff.lo, c.pass_diff.hi,
                    if c.pass_diff.significant(0.0) { "significant" } else { "not distinguishable from 0" },
                    c.token_ratio.mean, c.token_ratio.lo, c.token_ratio.hi,
                    if c.token_ratio.significant(1.0) { "significant" } else { "not distinguishable from 1" },
                    c.paired_tasks
                )
            })
            .collect()
    }

    /// The summary printed at the end of a run.
    pub fn terminal(&self) -> String {
        let mut s = format!(
            "\n{}: {} runs, {} tasks, cost ${:.2}\n\nScores per method (0 to 10)\n{}\n",
            self.name,
            self.runs,
            self.tasks,
            self.cost_usd,
            self.method_table().terminal()
        );
        if self.runs < 3 {
            let _ = writeln!(
                s,
                "n = {}: too few runs to compare methods, read the raw columns (tokens, time, cost) only.",
                self.runs
            );
        }
        if self.models.len() > 1 {
            let _ = write!(
                s,
                "\nScores per method and model\n{}\n",
                self.model_table().terminal()
            );
        }
        if !self.model_choice.is_empty() {
            let _ = write!(
                s,
                "\nModel choice per language (see docs/model-score.md)\n{}",
                crate::modelscore::markdown(&self.model_choice)
            );
        }
        let lines = self.ab_lines();
        if !lines.is_empty() {
            s.push_str("\nPaired comparisons (95% bootstrap over tasks)\n");
            for l in lines {
                let _ = writeln!(s, "  {l}");
            }
        }
        if !self.errors.is_empty() {
            let _ = write!(
                s,
                "\n{} cell(s) without a verdict (errors):\n",
                self.errors.len()
            );
            for e in self.errors.iter().take(10) {
                let _ = writeln!(s, "  {}", crate::text::clip(e, 150));
            }
        }
        s
    }

    pub fn markdown(&self, rows: &[RunRow]) -> String {
        let weights: Vec<String> = WEIGHTS.iter().map(|(k, w)| format!("{k} {w}")).collect();
        let mut s = format!(
            "# loopless bench report: {}\n\n{} runs, {} tasks, methods: {}, models: {}. Cost ${:.2}.\n\n## Score per method (0 to 10; weights {})\n\n{}\n",
            self.name,
            self.runs,
            self.tasks,
            self.methods.join(", "),
            self.models.join(", "),
            self.cost_usd,
            weights.join(", "),
            self.method_table().markdown()
        );
        let _ = write!(
            s,
            "\n## Score per method and model\n\n{}\n",
            self.model_table().markdown()
        );
        if !self.model_choice.is_empty() {
            let _ = write!(
                s,
                "\n## Model choice per language (0 to 10, over every method; see docs/model-score.md)\n\n{}",
                crate::modelscore::markdown(&self.model_choice)
            );
        }
        for (title, list) in [("tier", &self.by_tier), ("language", &self.by_lang)] {
            let t = group_table(
                title,
                &list
                    .iter()
                    .map(|(k, g)| (format!("{k} / {}", g.method), g))
                    .collect::<Vec<_>>(),
            );
            let _ = write!(s, "\n## Scores by {title}\n\n{}\n", t.markdown());
        }
        let mut raw = Table::new(&[
            "task",
            "method",
            "model",
            "runs",
            "pass",
            "tokens",
            "tools",
            "seconds",
            "comment words",
            "out-of-scope",
        ]);
        let keys: BTreeSet<(&str, &str, &str)> = rows
            .iter()
            .map(|r| (r.task.as_str(), r.method.as_str(), r.model.as_str()))
            .collect();
        for (t, m, md) in keys {
            let rs: Vec<&RunRow> = rows
                .iter()
                .filter(|r| r.task == t && r.method == m && r.model == md)
                .collect();
            raw.row(vec![
                t.to_owned(),
                m.to_owned(),
                md.to_owned(),
                rs.len().to_string(),
                format!("{}/{}", rs.iter().filter(|r| r.pass).count(), rs.len()),
                format!("{:.0}k", mean(rs.iter().map(|r| r.tokens)) / 1000.0),
                format!("{:.0}", mean(rs.iter().map(|r| r.tool_calls))),
                format!("{:.0}", mean(rs.iter().map(|r| r.seconds))),
                format!("{:.0}", mean(rs.iter().map(|r| r.comment_words))),
                format!(
                    "{:.1}",
                    mean(rs.iter().map(|r| r.out_of_scope_files.len() as f64))
                ),
            ]);
        }
        let _ = write!(
            s,
            "\n## Raw numbers per task, method and model (mean of runs)\n\n{}\n",
            raw.markdown()
        );
        let lines = self.ab_lines();
        if !lines.is_empty() {
            s.push_str("\n## Paired comparisons (95% bootstrap over tasks)\n\n");
            for l in lines {
                let _ = writeln!(s, "- {l}");
            }
        }
        s.push_str("\n## Where to look for gains\n\n");
        for g in &self.by_method {
            let mut keys: Vec<(&String, &f64)> = g.scores.objectives.iter().collect();
            keys.sort_by(|a, b| a.1.total_cmp(b.1));
            let worst: Vec<String> = keys
                .iter()
                .take(2)
                .map(|(k, v)| format!("{k} ({v:.1})"))
                .collect();
            let _ = writeln!(
                s,
                "- {}: weakest objectives: {}",
                g.method,
                worst.join(", ")
            );
        }
        if !self.errors.is_empty() {
            let _ = write!(s, "\n## Cells without a verdict\n\n");
            for e in &self.errors {
                let _ = writeln!(s, "- {e}");
            }
        }
        s
    }

    pub fn json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scoring::RunRow;

    fn row(task: &str, method: &str, model: &str, pass: bool, tokens: f64) -> RunRow {
        RunRow {
            task: task.into(),
            tier: 1,
            lang: "rust".into(),
            method: method.into(),
            run: 1,
            model: model.into(),
            pass,
            tokens,
            tool_calls: 5.0,
            seconds: 60.0,
            review_rounds: None,
            review_tokens: 0.0,
            comment_words: 0.0,
            out_of_scope_files: vec![],
            files_changed: 1,
            lines: 1,
            tests_touched: 0,
            cost_usd: 0.2,
            hidden_tail: String::new(),
        }
    }

    fn rows() -> Vec<RunRow> {
        let mut v = Vec::new();
        for t in ["a", "b", "c"] {
            for md in ["sonnet", "opus"] {
                v.push(row(t, "raw", md, true, 50_000.0));
                v.push(row(t, "v2", md, t != "c", 30_000.0));
            }
        }
        v
    }

    #[test]
    fn groups_by_method_and_model() {
        let r = build("t", &rows(), &[]);
        assert_eq!(r.methods, ["raw", "v2"]);
        assert_eq!(r.models, ["opus", "sonnet"]);
        assert_eq!(r.by_method.len(), 2);
        assert_eq!(r.by_method_model.len(), 4);
        assert_eq!(r.comparisons.len(), 1);
        let v2 = r.by_method.iter().find(|g| g.method == "v2").unwrap();
        assert_eq!(v2.passes, 4);
    }

    #[test]
    fn renders_all_three_forms() {
        let rs = rows();
        let r = build("demo", &rs, &[]);
        let t = r.terminal();
        assert!(
            t.contains("Scores per method (0 to 10)")
                && t.contains("raw")
                && t.contains("method / model")
        );
        let md = r.markdown(&rs);
        assert!(md.starts_with("# loopless bench report: demo") && md.contains("## Raw numbers"));
        let j: serde_json::Value = serde_json::from_str(&r.json()).unwrap();
        assert_eq!(j["runs"], 12);
    }

    #[test]
    fn table_aligns() {
        let mut t = Table::new(&["name", "n"]);
        t.row(vec!["long-name".into(), "5".into()]);
        t.row(vec!["x".into(), "100".into()]);
        let s = t.terminal();
        let lens: BTreeSet<usize> = s.lines().skip(2).map(|l| l.chars().count()).collect();
        assert_eq!(lens.len(), 1, "{s}");
    }
}
