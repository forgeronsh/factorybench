//! The model-choice score of the bench: a port of `modelscore.py` (see `docs/model-score.md`).
//! Change the score there first, then here: `tests/modelscore_golden.rs` compares them.
//!
//! Per (model, language): pass rate with its Wilson interval, stability (pass^k over tasks),
//! cost and time per success, a 0 to 10 score, and the Pareto front. Cost is in tokens of the
//! work sessions (no review), the unit the harness measures.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::scoring::RunRow;

const COST_ANCHORS: (f64, f64) = (60_000.0, 400_000.0);
const TIME_ANCHORS: (f64, f64) = (30.0, 600.0);
const W_SUCCESS: f64 = 40.0;
const W_STABILITY: f64 = 20.0;
const W_COST: f64 = 25.0;
const W_SPEED: f64 = 15.0;

#[derive(Debug, Clone, Serialize)]
pub struct ModelCell {
    pub model: String,
    pub kind: String,
    pub n: usize,
    pub p: f64,
    pub lo: f64,
    pub hi: f64,
    pub stability: f64,
    pub tokens_per_success: f64,
    pub sec_per_success: f64,
    pub score: f64,
    pub pareto: bool,
}

/// Wilson 95% interval of `k` successes in `n` runs.
pub fn wilson(k: usize, n: usize) -> (f64, f64) {
    if n == 0 {
        return (f64::NAN, f64::NAN);
    }
    let z = 1.96_f64;
    let (k, n) = (k as f64, n as f64);
    let p = k / n;
    let d = 1.0 + z * z / n;
    let c = (p + z * z / (2.0 * n)) / d;
    let h = z * (p * (1.0 - p) / n + z * z / (4.0 * n * n)).sqrt() / d;
    ((c - h).max(0.0), (c + h).min(1.0))
}

fn logscore(x: f64, (hi, lo): (f64, f64)) -> f64 {
    if x.is_nan() || x.is_infinite() {
        return 0.0;
    }
    if x <= hi {
        return 10.0;
    }
    if x >= lo {
        return 0.0;
    }
    10.0 * (lo.ln() - x.ln()) / (lo.ln() - hi.ln())
}

fn mean(v: impl Iterator<Item = f64>) -> f64 {
    let (s, n) = v.fold((0.0, 0usize), |(s, n), x| (s + x, n + 1));
    if n == 0 { 0.0 } else { s / n as f64 }
}

/// One cell per (language, model), best score first inside a language.
pub fn model_cells(rows: &[RunRow]) -> Vec<ModelCell> {
    let mut groups: BTreeMap<(String, String), Vec<&RunRow>> = BTreeMap::new();
    for r in rows {
        groups
            .entry((r.lang.clone(), r.model.clone()))
            .or_default()
            .push(r);
    }
    let mut out = Vec::new();
    for ((kind, model), rs) in groups {
        let n = rs.len();
        let k = rs.iter().filter(|r| r.pass).count();
        let p = k as f64 / n as f64;
        let (lo, hi) = wilson(k, n);
        let mut by_task: BTreeMap<&str, bool> = BTreeMap::new();
        for r in &rs {
            let e = by_task.entry(r.task.as_str()).or_insert(true);
            *e &= r.pass;
        }
        let stability = mean(by_task.values().map(|&v| if v { 1.0 } else { 0.0 }));
        let tokens = mean(rs.iter().map(|r| r.tokens));
        let secs = mean(rs.iter().map(|r| r.seconds));
        let (tps, sps) = if p > 0.0 {
            (tokens / p, secs / p)
        } else {
            (f64::INFINITY, f64::INFINITY)
        };
        let score = (W_SUCCESS * p
            + W_STABILITY * stability
            + W_COST * logscore(tps, COST_ANCHORS) / 10.0
            + W_SPEED * logscore(sps, TIME_ANCHORS) / 10.0)
            / 10.0;
        out.push(ModelCell {
            model,
            kind,
            n,
            p,
            lo,
            hi,
            stability,
            tokens_per_success: tps,
            sec_per_success: sps,
            score,
            pareto: false,
        });
    }
    let snapshot = out.clone();
    for c in &mut out {
        c.pareto = !snapshot.iter().any(|o| {
            o.kind == c.kind
                && o.model != c.model
                && o.tokens_per_success <= c.tokens_per_success
                && o.p >= c.p
                && (o.tokens_per_success < c.tokens_per_success || o.p > c.p)
        });
    }
    out.sort_by(|a, b| a.kind.cmp(&b.kind).then(b.score.total_cmp(&a.score)));
    out
}

pub fn markdown(cells: &[ModelCell]) -> String {
    let mut s = String::from(
        "| language | model | n | pass (95% interval) | stability | tokens per success | sec per success | score | pareto |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- |\n",
    );
    for c in cells {
        s.push_str(&format!(
            "| {} | {} | {} | {:.2} ({:.2} to {:.2}) | {:.2} | {:.0} | {:.0} | {:.1} | {} |\n",
            c.kind,
            c.model,
            c.n,
            c.p,
            c.lo,
            c.hi,
            c.stability,
            c.tokens_per_success,
            c.sec_per_success,
            c.score,
            if c.pareto { "yes" } else { "no" }
        ));
    }
    s
}
