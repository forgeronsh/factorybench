//! Events and hooks (`spec/hooks.md`). The harness emits events from what it observed; a
//! backend subscribes with hooks. The agent knows none of it. Delivery is at least once and the
//! effects are once: every event has a deterministic id used as the idempotence key.

use std::path::Path;

use anyhow::Result;
use serde::Deserialize;
use serde_json::{Value, json};

use super::backend::Files;
use super::util::{rfc3339, sha256_hex};

pub fn event_id(run: &str, kind: &str) -> String {
    sha256_hex(format!("{run}:{kind}").as_bytes())[..16].to_string()
}

pub struct EventCtx<'a> {
    pub run: &'a str,
    pub item: &'a str,
    pub message: Option<&'a str>,
    pub exit_kind: &'a str,
    pub exit_code: Option<i64>,
    pub check: &'a str,
    pub blocked_exit: Option<i64>,
}

/// The work event of a session (E1): exactly one of done, unproven, blocked, failed.
pub fn work_kind(c: &EventCtx) -> (&'static str, &'static str) {
    if c.blocked_exit.is_some() && c.exit_code == c.blocked_exit {
        ("work.blocked", "blocked")
    } else if c.exit_kind != "done" {
        ("work.failed", "failed")
    } else if c.check == "fail" {
        ("work.unproven", "unproven")
    } else {
        ("work.done", "review")
    }
}

/// The events of one session in the fixed order (E2), as `loopless.hook/0` objects.
pub fn events(c: &EventCtx) -> Vec<Value> {
    let now = rfc3339(std::time::SystemTime::now());
    let (work, attention) = work_kind(c);
    let mk = |kind: &str, message: Option<&str>, report: Option<&str>, att: Option<&str>| {
        json!({
            "schema": "loopless.hook/0", "event_id": event_id(c.run, kind), "kind": kind,
            "at": now, "run": c.run, "item": c.item,
            "payload": {
                "message": message, "report": report,
                "exit_kind": if kind == "session.started" { Value::Null } else { json!(c.exit_kind) },
                "check": if matches!(kind, "session.started" | "agent.exited") { Value::Null } else { json!(c.check) },
                "attention": att,
            }
        })
    };
    vec![
        mk("session.started", None, None, None),
        mk("agent.exited", None, None, None),
        mk("check.finished", None, None, None),
        mk(work, c.message, Some("report.json"), Some(attention)),
        mk("session.finished", None, Some("report.json"), None),
    ]
}

#[derive(Debug, Deserialize)]
struct HookFile {
    #[serde(default)]
    hook: Vec<HookDef>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct HookDef {
    pub on: String,
    #[serde(rename = "do")]
    pub actions: Vec<String>,
}

/// Hooks of a backend: `hooks.toml` in its root, else the defaults of `spec/hooks.md`.
pub fn load_hooks(root: &Path, close_on_pass: bool, check_passed: bool) -> Vec<HookDef> {
    if let Ok(t) = std::fs::read_to_string(root.join("hooks.toml"))
        && let Ok(f) = toml::from_str::<HookFile>(&t)
    {
        return f.hook;
    }
    let d = |on: &str, a: &[&str]| HookDef {
        on: on.into(),
        actions: a.iter().map(|s| (*s).to_string()).collect(),
    };
    vec![
        d("session.started", &["transition:active"]),
        d(
            "work.done",
            &[
                "comment",
                if close_on_pass && check_passed {
                    "transition:done"
                } else {
                    "transition:active:review"
                },
            ],
        ),
        d("work.unproven", &["comment", "transition:active:unproven"]),
        d("work.blocked", &["comment", "transition:active:blocked"]),
        d("work.failed", &["comment", "transition:active:failed"]),
        d("session.finished", &["link"]),
    ]
}

fn fallback_text(e: &Value) -> String {
    let p = &e["payload"];
    format!(
        "{}: exit {}, check {}",
        e["kind"].as_str().unwrap_or(""),
        p["exit_kind"].as_str().unwrap_or("?"),
        p["check"].as_str().unwrap_or("?")
    )
}

/// Runs the hooks for every event not yet delivered (E4). Failures are written to the ledger,
/// never raised and never able to change the session (E5, E6).
pub fn deliver(out: &Path, backend: &Files, hooks: &[HookDef]) -> Result<usize> {
    let events: Vec<Value> = std::fs::read_to_string(out.join("events.jsonl"))?
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let ledger_path = out.join("hooks.jsonl");
    let done: Vec<Value> = std::fs::read_to_string(&ledger_path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let mut ledger = String::new();
    let mut delivered = 0;
    for e in &events {
        let kind = e["kind"].as_str().unwrap_or("");
        let key = e["event_id"].as_str().unwrap_or("");
        let id = e["item"].as_str().unwrap_or("");
        for h in hooks.iter().filter(|h| h.on == kind) {
            for action in &h.actions {
                if done.iter().any(|l| {
                    l["event_id"] == key && l["action"] == action.as_str() && l["ok"] == true
                }) {
                    continue;
                }
                let r = run_action(backend, id, e, key, action, out);
                delivered += usize::from(r.is_ok());
                ledger.push_str(&format!(
                    "{}\n",
                    json!({"event_id": key, "kind": kind, "action": action, "ok": r.is_ok(),
                           "error": r.err().map(|x| format!("{x:#}"))})
                ));
            }
        }
    }
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(ledger_path)?;
    f.write_all(ledger.as_bytes())?;
    Ok(delivered)
}

fn run_action(b: &Files, id: &str, e: &Value, key: &str, action: &str, out: &Path) -> Result<()> {
    let mut parts = action.splitn(3, ':');
    match parts.next().unwrap_or("") {
        "comment" => {
            let text = e["payload"]["message"]
                .as_str()
                .map_or_else(|| fallback_text(e), String::from);
            b.comment(id, &text, key)?;
        }
        "transition" => {
            let cat = parts.next().unwrap_or("");
            b.transition(id, cat, parts.next(), key)?;
        }
        "link" => {
            let target = out.join(e["payload"]["report"].as_str().unwrap_or("report.json"));
            b.link(id, &target.to_string_lossy(), "session report", key)?;
        }
        "exec" => {
            let cmd = action.strip_prefix("exec:").unwrap_or("");
            let mut child = std::process::Command::new("sh")
                .args(["-c", cmd])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .spawn()?;
            if let Some(mut si) = child.stdin.take() {
                use std::io::Write;
                si.write_all(e.to_string().as_bytes())?;
            }
            if !child.wait()?.success() {
                anyhow::bail!("hook command failed");
            }
        }
        other => anyhow::bail!("unknown hook action `{other}`"),
    }
    Ok(())
}
