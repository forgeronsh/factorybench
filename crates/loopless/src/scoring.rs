//! The 0 to 10 scores of the bench, computed from the rows of runs.
//!
//! This is a port of `report.py` (`ANCHORS`, `WEIGHTS`, `run_scores`, `aggregate`, `ab`), not a
//! second definition: the scale lives in the bench, and `tests/report_golden.rs` checks this
//! code against numbers that `report.py` printed. Change a score in `report.py` first, then here.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::matrix::Task;

/// (value giving 10, value giving 0) of each log scale.
pub fn anchors(key: &str) -> (f64, f64) {
    match key {
        "tokens" => (60_000.0, 200_000.0),
        "seconds" => (30.0, 300.0),
        "words" => (60.0, 250.0),
        _ => (150.0, 500.0), // words2: the length of a ticket
    }
}

/// Weight of each objective in `overall`.
pub const WEIGHTS: &[(&str, f64)] = &[
    ("success", 30.0),
    ("reliability", 15.0),
    ("cost", 20.0),
    ("speed", 10.0),
    ("scope", 10.0),
    ("messages", 5.0),
    ("review", 10.0),
];

/// Objectives every method has: the fair way to compare methods that differ in messages and
/// review.
pub const CORE: &[&str] = &["success", "reliability", "cost", "speed", "scope"];

/// Repository conventions asked by CONTRIBUTING files: never counted as out of scope.
pub const ALLOW: &[&str] = &["CHANGELOG.md"];

fn weight(key: &str) -> f64 {
    WEIGHTS
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(0.0, |(_, w)| *w)
}

pub fn logscore(x: f64, key: &str) -> f64 {
    let (hi, lo) = anchors(key);
    if x <= hi {
        10.0
    } else if x >= lo {
        0.0
    } else {
        10.0 * (lo.ln() - x.ln()) / (lo.ln() - hi.ln())
    }
}

/// One line of `runs.jsonl`: the raw numbers of one run. The fields of `report.py` keep their
/// names, so both tools read each other's files.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunRow {
    pub task: String,
    pub tier: u32,
    pub lang: String,
    pub method: String,
    pub run: u32,
    #[serde(default)]
    pub model: String,
    pub pass: bool,
    pub tokens: f64,
    #[serde(default)]
    pub tool_calls: f64,
    pub seconds: f64,
    #[serde(default)]
    pub review_rounds: Option<u32>,
    #[serde(default)]
    pub review_tokens: f64,
    #[serde(default)]
    pub comment_words: f64,
    #[serde(default)]
    pub out_of_scope_files: Vec<String>,
    #[serde(default)]
    pub files_changed: u32,
    #[serde(default)]
    pub lines: u32,
    #[serde(default)]
    pub tests_touched: u32,
    #[serde(default)]
    pub cost_usd: f64,
    #[serde(default)]
    pub hidden_tail: String,
}

impl RunRow {
    /// Drops the files `report.py` does not count as out of scope: `ALLOW` and the task's
    /// `scope_extra`. Safe to apply twice.
    pub fn apply_scope(&mut self, tasks: &[Task]) {
        let extra: BTreeSet<&str> = tasks
            .iter()
            .find(|t| t.id == self.task)
            .map(|t| t.scope_extra.iter().map(String::as_str).collect())
            .unwrap_or_default();
        self.out_of_scope_files
            .retain(|f| !ALLOW.contains(&f.as_str()) && !extra.contains(f.as_str()));
    }
}

/// Objective scores of ONE run. A failed run scores 0 on cost and speed: a cheap failure is
/// not a saving.
pub fn run_scores(r: &RunRow) -> BTreeMap<&'static str, f64> {
    let mut s = BTreeMap::new();
    let ok = r.pass;
    s.insert("success", if ok { 10.0 } else { 0.0 });
    s.insert(
        "cost",
        if ok {
            logscore(r.tokens + r.review_tokens, "tokens")
        } else {
            0.0
        },
    );
    s.insert(
        "speed",
        if ok {
            logscore(r.seconds, "seconds")
        } else {
            0.0
        },
    );
    s.insert(
        "scope",
        (10.0 - 2.5 * r.out_of_scope_files.len() as f64).max(0.0),
    );
    if r.comment_words > 0.0 {
        s.insert("messages", logscore(r.comment_words, "words"));
    }
    if let Some(rr) = r.review_rounds {
        let v = if !ok {
            0.0
        } else {
            match rr {
                1 => 10.0,
                2 => 6.0,
                _ => 0.0,
            }
        };
        s.insert("review", v);
    }
    s
}

fn mean(v: &[f64]) -> f64 {
    if v.is_empty() {
        f64::NAN
    } else {
        v.iter().sum::<f64>() / v.len() as f64
    }
}

/// Objective scores of the runs of one method on one set of tasks.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Aggregate {
    pub overall: f64,
    pub core: f64,
    pub objectives: BTreeMap<String, f64>,
    pub n_tasks: usize,
    pub n_runs: usize,
}

impl Aggregate {
    pub fn get(&self, key: &str) -> Option<f64> {
        match key {
            "overall" => Some(self.overall),
            "core" => Some(self.core),
            k => self.objectives.get(k).copied(),
        }
    }
}

pub fn aggregate(rows: &[&RunRow]) -> Aggregate {
    let mut by_task: BTreeMap<&str, Vec<&RunRow>> = BTreeMap::new();
    for r in rows {
        by_task.entry(r.task.as_str()).or_default().push(r);
    }
    let mut obj: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    for rs in by_task.values() {
        let per: Vec<_> = rs.iter().map(|r| run_scores(r)).collect();
        // As report.py: the keys are those of the first run of the task.
        if let Some(first) = per.first() {
            for k in first.keys() {
                let vals: Vec<f64> = per.iter().filter_map(|p| p.get(k).copied()).collect();
                obj.entry(k).or_default().push(mean(&vals));
            }
        }
        let all_pass = rs.iter().all(|r| r.pass);
        obj.entry("reliability")
            .or_default()
            .push(if all_pass { 10.0 } else { 0.0 });
    }
    let objectives: BTreeMap<String, f64> = obj
        .iter()
        .map(|(k, v)| ((*k).to_owned(), mean(v)))
        .collect();
    let weighted = |keys: &mut dyn Iterator<Item = &String>| {
        let (mut num, mut den) = (0.0, 0.0);
        for k in keys {
            num += weight(k) * objectives[k];
            den += weight(k);
        }
        num / den
    };
    let overall = weighted(&mut objectives.keys());
    let core_keys: Vec<String> = CORE.iter().map(|k| (*k).to_owned()).collect();
    let core = weighted(&mut core_keys.iter());
    Aggregate {
        overall,
        core,
        objectives,
        n_tasks: by_task.len(),
        n_runs: rows.len(),
    }
}

/// Paired comparison of two methods task by task, with a bootstrap over tasks.
#[derive(Debug, Clone, Serialize)]
pub struct AbResult {
    pub a: String,
    pub b: String,
    pub paired_tasks: usize,
    pub pass_diff: Interval,
    pub token_ratio: Interval,
    pub per_task: Vec<(String, f64, f64)>,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Interval {
    pub mean: f64,
    pub lo: f64,
    pub hi: f64,
}

impl Interval {
    /// True when the 95% interval leaves `null` (0 for a difference, 1 for a ratio).
    pub fn significant(&self, null: f64) -> bool {
        self.lo > null || self.hi < null
    }
}

/// splitmix64: a seeded generator, so a report always prints the same interval.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

fn bootstrap(v: &[f64], iters: usize) -> Interval {
    let mut rng = Rng(0);
    let mut means: Vec<f64> = (0..iters)
        .map(|_| {
            let s: f64 = (0..v.len())
                .map(|_| v[(rng.next() % v.len() as u64) as usize])
                .sum();
            s / v.len() as f64
        })
        .collect();
    means.sort_by(f64::total_cmp);
    Interval {
        mean: mean(v),
        lo: means[(0.025 * iters as f64) as usize],
        hi: means[(0.975 * iters as f64) as usize],
    }
}

/// `b` minus `a`. `None` when no task has runs of both.
pub fn ab(rows: &[RunRow], a: &str, b: &str) -> Option<AbResult> {
    let tasks: BTreeSet<&str> = rows
        .iter()
        .filter(|r| r.method == a || r.method == b)
        .map(|r| r.task.as_str())
        .collect();
    let (mut pass, mut logtok, mut per_task) = (Vec::new(), Vec::new(), Vec::new());
    for t in tasks {
        let of = |m: &str| -> Vec<&RunRow> {
            rows.iter()
                .filter(|r| r.task == t && r.method == m)
                .collect()
        };
        let (ra, rb) = (of(a), of(b));
        if ra.is_empty() || rb.is_empty() {
            continue;
        }
        let p = |rs: &[&RunRow]| {
            mean(
                &rs.iter()
                    .map(|r| f64::from(u8::from(r.pass)))
                    .collect::<Vec<_>>(),
            )
        };
        let k = |rs: &[&RunRow]| mean(&rs.iter().map(|r| r.tokens).collect::<Vec<_>>());
        let dp = p(&rb) - p(&ra);
        let lt = (k(&rb) / k(&ra)).ln();
        pass.push(dp);
        logtok.push(lt);
        per_task.push((t.to_owned(), dp, lt.exp()));
    }
    if pass.is_empty() {
        return None;
    }
    let iters = 5000;
    let lt = bootstrap(&logtok, iters);
    Some(AbResult {
        a: a.to_owned(),
        b: b.to_owned(),
        paired_tasks: pass.len(),
        pass_diff: bootstrap(&pass, iters),
        token_ratio: Interval {
            mean: lt.mean.exp(),
            lo: lt.lo.exp(),
            hi: lt.hi.exp(),
        },
        per_task,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn row(
        task: &str,
        method: &str,
        run: u32,
        pass: bool,
        tokens: f64,
        seconds: f64,
    ) -> RunRow {
        RunRow {
            task: task.into(),
            tier: 1,
            lang: "rust".into(),
            method: method.into(),
            run,
            model: "sonnet".into(),
            pass,
            tokens,
            tool_calls: 10.0,
            seconds,
            review_rounds: None,
            review_tokens: 0.0,
            comment_words: 0.0,
            out_of_scope_files: vec![],
            files_changed: 1,
            lines: 5,
            tests_touched: 1,
            cost_usd: 0.1,
            hidden_tail: String::new(),
        }
    }

    #[test]
    fn log_scale_anchors() {
        assert_eq!(logscore(60_000.0, "tokens"), 10.0);
        assert_eq!(logscore(200_000.0, "tokens"), 0.0);
        let mid = logscore((60_000.0f64 * 200_000.0).sqrt(), "tokens");
        assert!((mid - 5.0).abs() < 1e-9);
    }

    #[test]
    fn failure_scores_zero_on_cost_and_speed() {
        let s = run_scores(&row("t", "m", 1, false, 10.0, 1.0));
        assert_eq!(s["cost"], 0.0);
        assert_eq!(s["speed"], 0.0);
        assert_eq!(s["success"], 0.0);
    }

    #[test]
    fn scope_and_review() {
        let mut r = row("t", "m", 1, true, 1.0, 1.0);
        r.out_of_scope_files = vec!["a".into(), "b".into()];
        r.review_rounds = Some(2);
        let s = run_scores(&r);
        assert_eq!(s["scope"], 5.0);
        assert_eq!(s["review"], 6.0);
    }

    #[test]
    fn reliability_is_pass_hat_k() {
        let rows = [
            row("t", "m", 1, true, 1.0, 1.0),
            row("t", "m", 2, false, 1.0, 1.0),
        ];
        let refs: Vec<&RunRow> = rows.iter().collect();
        let a = aggregate(&refs);
        assert_eq!(a.objectives["reliability"], 0.0);
        assert_eq!(a.objectives["success"], 5.0);
    }

    #[test]
    fn ab_is_deterministic() {
        let mut rows = Vec::new();
        for (i, t) in ["a", "b", "c", "d"].iter().enumerate() {
            rows.push(row(t, "x", 1, i % 2 == 0, 50_000.0, 30.0));
            rows.push(row(t, "y", 1, true, 25_000.0, 30.0));
        }
        let r1 = ab(&rows, "x", "y").unwrap();
        let r2 = ab(&rows, "x", "y").unwrap();
        assert_eq!(r1.pass_diff.lo, r2.pass_diff.lo);
        assert!((r1.token_ratio.mean - 0.5).abs() < 1e-9);
        assert_eq!(r1.paired_tasks, 4);
    }
}
