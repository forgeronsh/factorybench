//! What a pilot needs: an agent (or a person) that only has this CLI starts runs in the
//! background, follows them and reads their result. `start` returns at once; everything else
//! reads the files a run leaves in `<home>/runs/<run>/` (`docs/pilot.md`).

use std::collections::BTreeMap;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{item, plugin, schema};
use crate::text::clip;

/// Exit code of `wait` when the run is still going at the end of `--timeout`.
pub const STILL_RUNNING: u8 = 5;

/// How a named agent is run: the command and the options of `loopless run`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    argv: Vec<String>,
    usage: Option<String>,
    stdin: Option<String>,
    check: Option<String>,
    overlay: Option<PathBuf>,
    repo: Option<String>,
    workspace: Option<String>,
    timeout: Option<f64>,
    budget_usd: Option<f64>,
    max_turns: Option<u32>,
    blocked_exit: Option<i64>,
}

#[derive(Deserialize)]
struct AgentsFile {
    agents: BTreeMap<String, Profile>,
}

/// `--home`, else `LOOPLESS_HOME`, else `~/.loopless`.
pub fn home(flag: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(h) = flag {
        return Ok(h);
    }
    if let Some(h) = std::env::var_os("LOOPLESS_HOME") {
        return Ok(PathBuf::from(h));
    }
    let h = std::env::var_os("HOME").ok_or_else(|| anyhow!("no home: set LOOPLESS_HOME"))?;
    Ok(PathBuf::from(h).join(".loopless"))
}

fn run_dir(home: &Path, run: &str) -> Result<PathBuf> {
    anyhow::ensure!(
        !run.is_empty() && !run.contains(['/', '\\']) && run != "." && run != "..",
        "not a run id: {run}"
    );
    let d = home.join("runs").join(run);
    anyhow::ensure!(d.join("state.json").is_file(), "no such run: {run}");
    Ok(d)
}

fn read_json(p: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
}

fn now_s() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// True while the process lives. A zombie does not count: nobody is going to wait for it.
fn alive(pid: u64) -> bool {
    let Some(p) = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    else {
        return false;
    };
    if rustix::process::test_kill_process(p).is_err() {
        return false;
    }
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .and_then(|s| {
            s.rsplit_once(')')
                .map(|(_, rest)| rest.trim_start().starts_with('Z'))
        })
        != Some(true)
}

fn resolve_item(home: &Path, id: &str) -> Result<PathBuf> {
    let p = Path::new(id);
    if p.is_file() {
        return Ok(p.canonicalize()?);
    }
    let q = home.join("items").join(format!("{id}.json"));
    if q.is_file() {
        return Ok(q);
    }
    bail!(
        "unknown item {id}: not a file, and not {} (an item is a JSON file, see spec/item.md)",
        q.display()
    )
}

fn profile(home: &Path, name: &str) -> Result<Profile> {
    let f = home.join("agents.toml");
    let text = std::fs::read_to_string(&f)
        .with_context(|| format!("no agents: write {} (see docs/pilot.md)", f.display()))?;
    let mut all: AgentsFile =
        toml::from_str(&text).with_context(|| format!("{} is not valid", f.display()))?;
    all.agents.remove(name).ok_or_else(|| {
        let known: Vec<_> = all.agents.keys().cloned().collect();
        anyhow!(
            "unknown agent {name}; {} has: {}",
            f.display(),
            known.join(", ")
        )
    })
}

/// Starts a run in the background and says so. Exit 0 started, 3 the item is not ready,
/// 2 anything else (the caller prints the error).
pub fn start(
    home: &Path,
    item_ref: &str,
    agent: &str,
    after: Option<&str>,
    source: Option<&str>,
) -> Result<u8> {
    let prof = profile(home, agent)?;
    anyhow::ensure!(!prof.argv.is_empty(), "agent {agent} has an empty argv");
    let cfg = plugin::config(home)?;
    let source = source
        .map(str::to_owned)
        .or(cfg.source.clone())
        .unwrap_or_else(|| "file".into());
    let (mut item_path, doc) = if source == "file" {
        let p = resolve_item(home, item_ref)?;
        let d: Value = serde_json::from_str(&std::fs::read_to_string(&p)?)
            .with_context(|| format!("{} is not JSON", p.display()))?;
        (p, d)
    } else {
        let d = plugin::Plugin::load(home, &source)?.fetch_item(home, item_ref)?;
        (PathBuf::new(), d)
    };
    let problems = schema::schema_errors("item", &doc)?;
    if !problems.is_empty() {
        println!("{}", json!({"error": "item_invalid", "problems": problems}));
        return Ok(3);
    }
    let gate = item::gate(&doc);
    if gate["ready"] != true {
        println!("{}", json!({"error": "item_not_ready", "gate": gate}));
        return Ok(3);
    }
    let prev = match after {
        Some(a) => Some(run_dir(home, a)?),
        None => None,
    };

    let stem = if source == "file" {
        item_path
            .file_stem()
            .map_or("item".into(), |s| s.to_string_lossy().to_string())
    } else {
        item_ref.to_owned()
    };
    let runs = home.join("runs");
    std::fs::create_dir_all(&runs)?;
    let (id, dir) = (1u32..)
        .map(|n| format!("{stem}.{agent}.{n}"))
        .find_map(|id| {
            let d = runs.join(&id);
            std::fs::create_dir(&d).ok().map(|()| (id, d))
        })
        .ok_or_else(|| anyhow!("no free run id"))?;

    if source != "file" {
        // What the plugin gave is kept with the run, and is the input of the run.
        item_path = dir.join("source-item.json");
        std::fs::write(&item_path, serde_json::to_string_pretty(&doc)?)?;
    }
    let mut c = Command::new(std::env::current_exe()?);
    c.arg("run")
        .arg(&item_path)
        .args([
            "--json",
            "--source",
            "file",
            "--agent-name",
            agent,
            "--run-id",
            &id,
            "--out",
        ])
        .arg(&dir);
    for (flag, v) in [
        ("--usage", prof.usage.clone()),
        ("--stdin", prof.stdin.clone()),
        ("--check", prof.check.clone()),
        ("--repo", prof.repo.clone()),
        ("--workspace", prof.workspace.clone()),
        ("--timeout", prof.timeout.map(|x| x.to_string())),
        ("--budget-usd", prof.budget_usd.map(|x| x.to_string())),
        ("--max-turns", prof.max_turns.map(|x| x.to_string())),
        ("--blocked-exit", prof.blocked_exit.map(|x| x.to_string())),
    ] {
        if let Some(v) = v {
            c.arg(flag).arg(v);
        }
    }
    if let Some(o) = &prof.overlay {
        c.arg("--overlay").arg(o);
    }
    for p in &cfg.plugins {
        c.arg("--plugin").arg(p);
    }
    c.arg("--home").arg(home);
    c.arg("--").args(&prof.argv);
    if let Some(p) = &prev {
        c.env("LOOPLESS_PREV_DIR", p.canonicalize()?);
    }
    c.stdin(Stdio::null())
        .stdout(std::fs::File::create(dir.join("run.out"))?)
        .stderr(std::fs::File::create(dir.join("run.err"))?)
        .process_group(0);
    let child = c.spawn().context("cannot start loopless run")?;
    let pid = u64::from(child.id());
    // The run outlives this command: it is reaped by whoever adopts it.
    drop(child);
    std::fs::write(
        dir.join("state.json"),
        serde_json::to_string_pretty(&json!({
            "run": id, "item": item_path, "item_id": doc["id"], "agent": agent,
            "pid": pid, "started": now_s(), "after": after, "plugins": cfg.plugins,
        }))?,
    )?;
    println!(
        "{}",
        json!({"run": id, "state": "running", "item": doc["id"], "agent": agent, "dir": dir})
    );
    Ok(0)
}

fn last_work_event(dir: &Path) -> Option<String> {
    std::fs::read_to_string(dir.join("events.jsonl"))
        .ok()?
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|e| {
            e["kind"]
                .as_str()
                .and_then(|k| k.strip_prefix("work."))
                .map(String::from)
        })
        .next_back()
}

fn metric(r: &Value, k: &str) -> Value {
    r["usage"][k]["value"].clone()
}

/// The state of a run as one short JSON object. `state` is one of `running`, `done`,
/// `unproven`, `blocked`, `failed`, `crashed`, `stopped`.
pub fn status(home: &Path, run: &str) -> Result<Value> {
    let dir = run_dir(home, run)?;
    let st = read_json(&dir.join("state.json")).ok_or_else(|| anyhow!("state.json unreadable"))?;
    let pid = st["pid"].as_u64().unwrap_or(0);
    let mut out = json!({
        "run": run, "item": st["item_id"], "agent": st["agent"], "after": st["after"],
    });
    let report = read_json(&dir.join("report.json"));
    if let Some(r) = report {
        let state = last_work_event(&dir).unwrap_or_else(|| {
            r["outcome"]["exit_kind"]
                .as_str()
                .unwrap_or("failed")
                .to_owned()
        });
        let full = r["outcome"]["conclusion"]["text"].as_str().unwrap_or("");
        out["state"] = json!(state);
        out["elapsed_s"] = r["run"]["duration_s"].clone();
        out["check"] = r["outcome"]["check"]["result"].clone();
        out["exit_kind"] = r["outcome"]["exit_kind"].clone();
        out["change"] = json!({
            "files": r["outcome"]["change"]["files"],
            "insertions": r["outcome"]["change"]["insertions"],
            "deletions": r["outcome"]["change"]["deletions"],
        });
        out["usage"] = json!({
            "tokens_in": metric(&r, "tokens_in"), "tokens_out": metric(&r, "tokens_out"),
            "cost_usd": metric(&r, "cost_usd"),
        });
        out["conclusion"] = json!(clip(full, 400));
        out["report"] = json!(dir.join("report.json"));
        if st["plugins"].as_array().is_some_and(|p| !p.is_empty()) {
            out["hooks"] = read_json(&dir.join("hooks.done")).unwrap_or_else(|| json!("pending"));
        }
    } else if alive(pid) {
        out["state"] = json!("running");
        out["elapsed_s"] = json!(now_s().saturating_sub(st["started"].as_u64().unwrap_or(0)));
        if dir.join("stop").exists() {
            out["stopping"] = json!(true);
        }
    } else if dir.join("stop").exists() {
        out["state"] = json!("stopped");
    } else {
        let why = std::fs::read_to_string(dir.join("run.err"))
            .ok()
            .and_then(|e| e.lines().rfind(|l| !l.trim().is_empty()).map(str::to_owned))
            .or_else(|| {
                std::fs::read_to_string(dir.join("run.out"))
                    .ok()
                    .and_then(|e| e.lines().rfind(|l| !l.trim().is_empty()).map(str::to_owned))
            })
            .unwrap_or_default();
        out["state"] = json!("crashed");
        out["detail"] = json!(clip(&why, 300));
    }
    Ok(out)
}

fn read_pid(home: &Path, run: &str) -> u64 {
    read_json(&home.join("runs").join(run).join("state.json"))
        .and_then(|s| s["pid"].as_u64())
        .unwrap_or(0)
}

/// 0 for a finished run that is done, 1 for any other end, `STILL_RUNNING` while it runs.
pub fn exit_of(status: &Value) -> u8 {
    match status["state"].as_str() {
        Some("done") => 0,
        Some("running") => STILL_RUNNING,
        _ => 1,
    }
}

/// Waits until the run ends, or `timeout_s` passes.
pub fn wait(home: &Path, run: &str, timeout_s: Option<f64>) -> Result<Value> {
    let t0 = Instant::now();
    loop {
        let s = status(home, run)?;
        let over = timeout_s.is_some_and(|t| t0.elapsed() >= Duration::from_secs_f64(t));
        let hooks_pending = s["hooks"] == "pending" && alive(read_pid(home, run));
        if (s["state"] != "running" && !hooks_pending) || over {
            return Ok(s);
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// Asks the run to stop: the harness kills the agent and records the session as killed.
pub fn stop(home: &Path, run: &str) -> Result<Value> {
    let dir = run_dir(home, run)?;
    std::fs::write(dir.join("stop"), "")?;
    status(home, run)
}

/// The runs, oldest first.
pub fn runs(home: &Path) -> Result<Vec<Value>> {
    let d = home.join("runs");
    let mut names: Vec<String> = match std::fs::read_dir(&d) {
        Ok(rd) => rd
            .filter_map(Result::ok)
            .filter(|e| e.path().join("state.json").is_file())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect(),
        Err(_) => Vec::new(),
    };
    names.sort_by_key(|n| {
        let started = read_json(&d.join(n).join("state.json"))
            .map_or(0, |s| s["started"].as_u64().unwrap_or(0));
        (started, n.clone())
    });
    names.iter().map(|n| status(home, n)).collect()
}

/// The last `n` things the agent did, one short line each.
pub fn tail(home: &Path, run: &str, n: usize) -> Result<Vec<String>> {
    let dir = run_dir(home, run)?;
    let text = std::fs::read(dir.join("stdout.raw")).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let mut stream = crate::agent::claude::StreamState::default();
    let mut lines = Vec::new();
    for l in text.lines().filter(|l| !l.trim().is_empty()) {
        if l.trim_start().starts_with('{') {
            if let Some(shown) = stream.feed(l) {
                lines.push(shown);
            }
        } else {
            lines.push(clip(l, 160));
        }
    }
    let skip = lines.len().saturating_sub(n);
    Ok(lines.split_off(skip))
}

/// The final message of a finished run, as the agent wrote it: the activity of the item.
pub fn result(home: &Path, run: &str) -> Result<Option<String>> {
    let dir = run_dir(home, run)?;
    Ok(read_json(&dir.join("report.json")).and_then(|r| {
        r["outcome"]["conclusion"]["text"]
            .as_str()
            .map(str::to_owned)
    }))
}
