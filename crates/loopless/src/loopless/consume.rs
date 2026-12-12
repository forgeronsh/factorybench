//! The bench as a consumer of session reports (`spec/bench-contract.md`): what a cell's
//! speed, cost and tokens are, read from the reports and from nothing else.

use anyhow::{Context, Result};
use serde_json::Value;

use super::schema;
use crate::config::TokenBasis;

#[derive(Debug, Clone, PartialEq)]
pub struct Derived {
    /// `None` when any session of the group has unknown tokens.
    pub tokens: Option<f64>,
    pub review_tokens: Option<f64>,
    pub tool_calls: Option<f64>,
    pub seconds: f64,
    pub cost_usd: Option<f64>,
    pub timed_out: bool,
}

pub struct Loaded {
    pub role: String,
    pub round: u32,
    pub report: Value,
}

/// Agent time of a report: the end of its last agent phase (the check is the bench's).
pub fn agent_seconds(r: &Value) -> f64 {
    let phase = if r["phases"]["settle"].is_null() {
        "orient"
    } else {
        "settle"
    };
    r["phases"][phase]["start_s"].as_f64().unwrap_or(0.0)
        + r["phases"][phase]["dur_s"].as_f64().unwrap_or(0.0)
}

fn tok(r: &Value, basis: TokenBasis) -> Option<f64> {
    let g = |k: &str| r["usage"][k]["value"].as_f64();
    let (i, o, cw, cr) = (
        g("tokens_in"),
        g("tokens_out"),
        g("cache_write"),
        g("cache_read"),
    );
    match basis {
        TokenBasis::Billable => Some(i? + o? + cw?),
        TokenBasis::All => Some(i? + o? + cw? + cr?),
        TokenBasis::Output => o,
    }
}

fn sum(it: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    it.sum::<Option<f64>>()
}

pub fn derive(sessions: &[Loaded], reviewer_role: &str, basis: TokenBasis) -> Derived {
    let (rev, work): (Vec<&Loaded>, Vec<&Loaded>) =
        sessions.iter().partition(|s| s.role == reviewer_role);
    Derived {
        tokens: sum(work.iter().map(|s| tok(&s.report, basis))),
        review_tokens: sum(rev.iter().map(|s| tok(&s.report, basis))),
        tool_calls: sum(work
            .iter()
            .map(|s| s.report["usage"]["tool_calls"]["value"].as_f64())),
        seconds: work.iter().map(|s| agent_seconds(&s.report)).sum(),
        cost_usd: sum(sessions
            .iter()
            .map(|s| s.report["usage"]["cost_usd"]["value"].as_f64())),
        timed_out: sessions
            .iter()
            .any(|s| s.report["outcome"]["exit_kind"] == "timeout"),
    }
}

/// Reads and validates every `sessions/*.json` of a cell directory, in file name order of
/// start time. A report that breaks the contract is an error: the bench never scores from one.
pub fn load_cell(cell_dir: &std::path::Path) -> Result<Vec<Loaded>> {
    let mut out = Vec::new();
    let dir = cell_dir.join("sessions");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Ok(out);
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "json") {
            continue;
        }
        let report: Value = serde_json::from_str(&std::fs::read_to_string(&p)?)
            .with_context(|| p.display().to_string())?;
        let problems = schema::check_as("session", &report)?;
        if !problems.is_empty() {
            anyhow::bail!("{}: {}", p.display(), problems.join("; "));
        }
        out.push(Loaded {
            role: report["x"]["role"].as_str().unwrap_or("").to_string(),
            round: u32::try_from(report["x"]["round"].as_u64().unwrap_or(1)).unwrap_or(1),
            report,
        });
    }
    out.sort_by(|a, b| {
        a.report["run"]["started"]
            .as_str()
            .cmp(&b.report["run"]["started"].as_str())
    });
    Ok(out)
}
