//! A bench stage as a session report. `loopless bench` runs agents in process, so it cannot watch the
//! working tree while they run: the phases are coarse (no orient time, the whole session is
//! `change` when the tree changed) and the report says so with the warning `phases_coarse`.
//! Everything else is measured the way `loopless run` measures it.

use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use super::util::{digest, rfc3339, round3};
use crate::agent::{AgentOutcome, AgentRequest, AgentStatus};

/// What the engine knows around one session.
pub struct StageInput<'a> {
    pub req: &'a AgentRequest,
    pub outcome: &'a AgentOutcome,
    pub agent_name: &'a str,
    pub task: &'a str,
    pub base_sha: &'a str,
    pub commits_at_start: u64,
    pub tree_start: &'a str,
    pub tree_end: &'a str,
    pub commits: u64,
    pub files: u64,
    pub insertions: u64,
    pub deletions: u64,
    /// The workspace is not a git repository: trees and base are stand-ins.
    pub no_git: bool,
}

fn metric(v: Option<u64>) -> Value {
    v.map_or(Value::Null, |v| json!({"value": v, "source": "reported"}))
}

pub fn session_report(i: &StageInput) -> Value {
    let o = i.outcome;
    let u = &o.usage;
    let timeout_s = i.req.timeout.as_secs_f64();
    let max_turns = i.req.max_turns;
    let budget = i.req.max_budget_usd;
    let (exit_kind, exit_code): (&str, Value) = match o.status {
        AgentStatus::Ok => ("done", json!(0)),
        AgentStatus::Failed => {
            let d = o.detail.as_deref().unwrap_or("");
            if d.starts_with("error_max") && (max_turns.is_some() || budget.is_some()) {
                ("budget", Value::Null)
            } else {
                ("error", json!(1))
            }
        }
        AgentStatus::TimedOut => ("timeout", Value::Null),
        AgentStatus::Cancelled => ("killed", Value::Null),
    };
    let seconds = if o.status == AgentStatus::TimedOut {
        o.seconds.max(timeout_s)
    } else {
        o.seconds
    };
    // A timeout often leaves no result event: unknown, not zero (flag 3 of bench-contract).
    let all_zero = u.input + u.output + u.cache_creation + u.cache_read == 0;
    let unknown = all_zero && (o.turns == 0 || o.status == AgentStatus::TimedOut);
    let known = |n: u64| if unknown { None } else { Some(n) };
    let usage = json!({
        "tokens_in": metric(known(u.input)), "tokens_out": metric(known(u.output)),
        "cache_read": metric(known(u.cache_read)), "cache_write": metric(known(u.cache_creation)),
        "cost_usd": if unknown { Value::Null } else { json!({"value": o.cost_usd, "source": "reported"}) },
        "turns": metric(if unknown { None } else { Some(u64::from(o.turns)) }),
        "tool_calls": metric(if unknown { None } else { Some(u64::from(o.tool_calls)) }),
    });
    let changed = i.tree_start != i.tree_end || i.commits > 0;
    let ph =
        |s: f64, d: f64| json!({"start_s": round3(s), "dur_s": round3(d), "source": "observed"});
    let phases = if changed {
        json!({"orient": ph(0.0, 0.0), "change": ph(0.0, seconds), "settle": ph(round3(seconds), 0.0), "check": null})
    } else {
        json!({"orient": ph(0.0, seconds), "change": null, "settle": null, "check": null})
    };
    let ended = SystemTime::now();
    let started = ended - Duration::from_secs_f64(seconds);
    let mut warnings = vec![
        json!({"code": "phases_coarse", "detail": "in-process agent: the tree was not watched during the session"}),
    ];
    if i.no_git {
        warnings.push(json!({"code": "no_git", "detail": "workspace is not a git repository: trees and base are stand-ins"}));
    }
    if let Some(d) = &o.detail {
        warnings.push(
            json!({"code": "agent_detail", "detail": d.chars().take(300).collect::<String>()}),
        );
    }
    let id = format!("{}:{}:{}", i.req.cell_id, i.req.role, i.req.round);
    json!({
        "schema": "loopless.session/0",
        "run": {"id": id, "started": rfc3339(started), "ended": rfc3339(ended), "duration_s": round3(seconds)},
        "item": {"id": i.task, "title": i.task, "digest": digest(i.req.prompt.as_bytes())},
        "harness": {"name": "loopless bench", "version": env!("CARGO_PKG_VERSION")},
        "agent": {"name": i.agent_name, "model": i.req.model, "command_digest": digest(i.req.prompt.as_bytes()),
                  "adapter": "fb-agent/1"},
        "workspace": {"mode": "full", "prep_s": 0.0, "base_sha": i.base_sha, "commits_at_start": i.commits_at_start.max(1)},
        "phases": phases,
        "outcome": {"exit_code": exit_code, "exit_kind": exit_kind, "item_closed": null,
                    "check": {"result": "none", "exit_code": null},
                    "change": {"tree_start": i.tree_start, "tree_end": i.tree_end, "files": i.files,
                               "insertions": i.insertions, "deletions": i.deletions, "commits": i.commits},
                    "conclusion": if o.text.is_empty() { Value::Null } else {
                        json!({"text": o.text.chars().take(4000).collect::<String>(), "truncated": o.text.chars().count() > 4000})}},
        "usage": usage,
        "limits": {"timeout_s": timeout_s, "budget_usd": budget, "max_turns": max_turns},
        "flags": {"claimed_done_check_failed": false, "leak_check": "not_run", "workspace_overlap": null, "warnings": warnings},
        "x": {"role": i.req.role, "round": i.req.round, "session_id": o.session_id},
    })
}
