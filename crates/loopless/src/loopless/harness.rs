//! `loopless run`: one item, one agent command, one workspace, one session report.
//!
//! The agent is never asked anything. The harness reads the clock, the repository and the exit
//! code, runs the closing check after the agent is gone, and writes `report.json` last.

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};

use super::backend::Files;
use super::extract;
use super::hooks::{self, EventCtx};
use super::item;
use super::schema;
use super::util::{digest, git, rfc3339, round3, tree_id};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Worktree,
    Full,
    Shallow,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Worktree => "worktree",
            Mode::Full => "full",
            Mode::Shallow => "shallow",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RunOpts {
    pub item_file: PathBuf,
    /// Backend root: the item is `<root>/<item_file>.json` and hooks run after the session.
    pub backend: Option<PathBuf>,
    pub run_id: Option<String>,
    pub repo: Option<String>,
    pub argv: Vec<String>,
    pub mode: Mode,
    pub dir: Option<PathBuf>,
    pub keep: bool,
    pub out: PathBuf,
    pub check: Option<String>,
    pub overlay: Option<PathBuf>,
    pub usage: String,
    pub stdin: String,
    pub timeout_s: Option<f64>,
    pub budget_usd: Option<f64>,
    pub max_turns: Option<u32>,
    pub require_ready: bool,
    pub blocked_exit: Option<i64>,
    pub close_on_pass: bool,
    pub clean_env: bool,
    /// The name written in `agent.name`; default: the command (or the script an interpreter runs).
    pub agent_name: Option<String>,
    /// Plugins whose hooks get the events after the session, and the home they live in.
    pub plugins: Vec<String>,
    pub home: Option<PathBuf>,
}

#[derive(Debug)]
pub struct RunOutcome {
    pub report: Value,
    pub out: PathBuf,
    /// 0 a session ran, 3 the gate refused, 4 infrastructure.
    pub code: i32,
}

/// A hash of what the working tree looks like to `git status`, plus size and mtime of the files
/// it lists: cheap, and it moves when a file is written again.
fn observe(dir: &Path) -> String {
    let head = git(dir, &["rev-parse", "HEAD"]).unwrap_or_default();
    let st = Command::new("git")
        .current_dir(dir)
        .args(["status", "--porcelain=v1", "-z", "-uall"])
        .output()
        .map(|o| o.stdout)
        .unwrap_or_default();
    let mut s = format!("{head}\n");
    for entry in st.split(|b| *b == 0).filter(|e| e.len() > 3) {
        let rel = String::from_utf8_lossy(&entry[3..]).to_string();
        s.push_str(&String::from_utf8_lossy(entry));
        if let Ok(m) = std::fs::metadata(dir.join(&rel)) {
            let t = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            s.push_str(&format!(":{}:{t}", m.len()));
        }
        s.push('\n');
    }
    s
}

fn prepare(o: &RunOpts, repo: &str, base: &str, dir: &Path) -> Result<()> {
    match o.mode {
        Mode::Worktree => {
            let d = dir.to_string_lossy().to_string();
            git(Path::new(repo), &["worktree", "add", "--detach", &d, base])?;
        }
        Mode::Full | Mode::Shallow => {
            std::fs::create_dir_all(dir)?;
            git(dir, &["init", "-q"])?;
            let depth = ["--depth", "1"];
            let mut a = vec!["fetch", "-q"];
            if o.mode == Mode::Shallow {
                a.extend(depth);
            }
            a.extend([repo, base]);
            git(dir, &a)?;
            git(dir, &["checkout", "-q", "--detach", "FETCH_HEAD"])?;
        }
    }
    Ok(())
}

fn kill_group(pgid: i32, sig: rustix::process::Signal) {
    if let Some(p) = rustix::process::Pid::from_raw(pgid) {
        // The group may be gone already: that is the success case.
        let _gone = rustix::process::kill_process_group(p, sig);
    }
}

fn run_shell(dir: &Path, cmd: &str, timeout: Duration, log: Option<&Path>) -> (Option<i32>, f64) {
    let t = Instant::now();
    let out = log.and_then(|p| std::fs::File::create(p).ok());
    let mut c = Command::new("sh");
    c.args(["-c", cmd])
        .current_dir(dir)
        .stdin(Stdio::null())
        .process_group(0);
    if let Some(f) = out.and_then(|f| f.try_clone().ok().map(|g| (f, g))) {
        c.stdout(f.0).stderr(f.1);
    } else {
        c.stdout(Stdio::null()).stderr(Stdio::null());
    }
    let Ok(mut child) = c.spawn() else {
        return (None, t.elapsed().as_secs_f64());
    };
    let pgid = i32::try_from(child.id()).unwrap_or(0);
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return (s.code(), t.elapsed().as_secs_f64()),
            Ok(None) if t.elapsed() > timeout => {
                kill_group(pgid, rustix::process::Signal::KILL);
                drop(child.wait());
                return (None, t.elapsed().as_secs_f64());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => return (None, t.elapsed().as_secs_f64()),
        }
    }
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    let ok = Command::new("cp")
        .arg("-a")
        .arg(from)
        .arg(to)
        .status()?
        .success();
    if !ok {
        bail!("cannot copy {}", from.display());
    }
    Ok(())
}

fn overlay_files(dir: &Path, base: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                overlay_files(&p, base, out);
            } else if let Ok(rel) = p.strip_prefix(base) {
                out.push(rel.to_path_buf());
            }
        }
    }
}

pub fn run(o: &RunOpts) -> Result<RunOutcome> {
    std::fs::create_dir_all(&o.out)?;
    let (item_bytes, item): (Vec<u8>, Value) = if let Some(root) = &o.backend {
        let b = Files::new(root);
        let id = o.item_file.to_string_lossy().to_string();
        let bytes = b.raw_item(&id)?;
        let v = serde_json::from_slice(&bytes)?;
        (bytes, v)
    } else {
        let bytes = std::fs::read(&o.item_file)
            .with_context(|| format!("cannot read {}", o.item_file.display()))?;
        let v = serde_json::from_slice(&bytes)?;
        (bytes, v)
    };
    let problems = schema::schema_errors("item", &item)?;
    if !problems.is_empty() {
        bail!("item is not valid: {}", problems.join("; "));
    }
    let gate = item::gate(&item);
    let mut warnings: Vec<Value> = Vec::new();
    if gate["ready"] != true {
        if o.require_ready {
            return Ok(RunOutcome {
                report: json!({"gate": gate}),
                out: o.out.clone(),
                code: 3,
            });
        }
        warnings.push(json!({"code": "item_not_ready", "detail": gate.to_string()}));
    }
    let item_id = item["id"].as_str().unwrap_or("item").to_string();
    let run_id = o.run_id.clone().unwrap_or_else(|| {
        format!(
            "{item_id}-{}",
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs())
        )
    });
    let backend = o.backend.as_ref().map(Files::new);
    let hook_defs = o
        .backend
        .as_ref()
        .map(|r| hooks::load_hooks(r, o.close_on_pass, true));

    // Workspace (exit 4 on failure). The base of the item is always the base.
    let repo = o
        .repo
        .clone()
        .unwrap_or_else(|| item["repo"]["url"].as_str().unwrap_or("").to_string());
    let base = item["repo"]["base"].as_str().unwrap_or("").to_string();
    let dir = o.dir.clone().unwrap_or_else(|| {
        std::env::temp_dir().join(format!("loopless-ws-{run_id}-{}", std::process::id()))
    });
    let overlap = match &o.overlay {
        Some(ov) => {
            let (a, b) = (ov.canonicalize().unwrap_or(ov.clone()), dir.clone());
            Some(a.starts_with(&b) || b.starts_with(&a))
        }
        None => None,
    };
    if overlap == Some(true) {
        bail!("overlay and workspace overlap (H2)");
    }
    // Resources are staged before anything is cloned: a missing file refuses the run (I12).
    std::fs::create_dir_all(&o.out)?;
    let item_dir = match &o.backend {
        Some(root) => root.clone(),
        None => o
            .item_file
            .parent()
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf),
    };
    let staged = match super::resources::stage(&item, &item_dir, &o.out) {
        Ok(s) => s,
        Err(e) => {
            return Ok(RunOutcome {
                report: json!({"error": format!("{e:#}")}),
                out: o.out.clone(),
                code: 4,
            });
        }
    };
    let t_prep = Instant::now();
    if let Err(e) = prepare(o, &repo, &base, &dir) {
        return Ok(RunOutcome {
            report: json!({"error": format!("{e:#}")}),
            out: o.out.clone(),
            code: 4,
        });
    }
    let prep_s = t_prep.elapsed().as_secs_f64();
    let head = git(&dir, &["rev-parse", "HEAD"])?;
    if o.mode == Mode::Shallow && head != base {
        warnings.push(json!({"code": "base_rewritten", "detail": format!("HEAD is {head}")}));
    }
    let commits_at_start: u64 = git(&dir, &["rev-list", "--count", "HEAD"])?
        .parse()
        .unwrap_or(1);

    // What the agent is given.
    let item_path = o.out.join("item.json");
    let item_md = o.out.join("item.md");
    std::fs::write(&item_path, &item_bytes)?;
    std::fs::write(&item_md, item::render_md(&item, &staged))?;
    let run_dir_abs = o.out.canonicalize()?;
    let started_wall = SystemTime::now();

    let (events_dir, hooks_ready) = (o.out.clone(), backend.is_some());
    if let (Some(b), Some(h)) = (&backend, &hook_defs) {
        // The item goes active when the session starts (A13), before the agent runs.
        let ctx0 = EventCtx {
            run: &run_id,
            item: &item_id,
            message: None,
            exit_kind: "",
            exit_code: None,
            check: "none",
            blocked_exit: None,
        };
        let first = hooks::events(&ctx0)
            .into_iter()
            .take(1)
            .map(|e| e.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(events_dir.join("events.jsonl"), format!("{first}\n"))?;
        drop(hooks::deliver(&events_dir, b, h));
    }

    let tree_start = tree_id(&dir)?;
    let start_obs = observe(&dir);
    let t0 = Instant::now();
    let stdout_file = std::fs::File::create(o.out.join("stdout.raw"))?;
    let stderr_file = std::fs::File::create(o.out.join("stderr.log"))?;
    let (prog, args) = o
        .argv
        .split_first()
        .ok_or_else(|| anyhow!("empty agent command"))?;
    let mut cmd = Command::new(prog);
    cmd.args(args)
        .current_dir(&dir)
        .stdout(stdout_file)
        .stderr(stderr_file)
        .process_group(0);
    if o.clean_env {
        cmd.env_clear();
        for k in ["PATH", "HOME", "LANG", "TERM", "TMPDIR"] {
            if let Ok(v) = std::env::var(k) {
                cmd.env(k, v);
            }
        }
    }
    // `LOOPLESS_PREV_*` (the run this one follows, set by `loopless start --after`) passes through.
    for (k, _) in std::env::vars()
        .filter(|(k, _)| k.starts_with("LOOPLESS_") && !k.starts_with("LOOPLESS_PREV_"))
    {
        cmd.env_remove(k);
    }
    // The limits of the run request reach the agent: it applies them (a script reads these).
    if let Some(t) = o.max_turns {
        cmd.env("LOOPLESS_MAX_TURNS", t.to_string());
    }
    if let Some(b) = o.budget_usd {
        cmd.env("LOOPLESS_BUDGET_USD", b.to_string());
    }
    if let Some(t) = o.timeout_s {
        cmd.env("LOOPLESS_TIMEOUT_S", t.to_string());
    }
    cmd.env("LOOPLESS_ITEM", run_dir_abs.join("item.json"))
        .env("LOOPLESS_ITEM_MD", run_dir_abs.join("item.md"))
        .env("LOOPLESS_WORKDIR", &dir)
        .env("LOOPLESS_BASE", &head);
    if let Some(first) = staged.first()
        && let Some(folder) = first.path.parent()
    {
        cmd.env("LOOPLESS_RESOURCES", folder);
    }
    let stdin_data: Option<Vec<u8>> = match o.stdin.as_str() {
        "item-json" => Some(item_bytes.clone()),
        "item-md" => Some(item::render_md(&item, &staged).into_bytes()),
        _ => None,
    };
    cmd.stdin(if stdin_data.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return Ok(RunOutcome {
                report: json!({"error": format!("cannot start agent: {e}")}),
                out: o.out.clone(),
                code: 4,
            });
        }
    };
    if let (Some(data), Some(mut si)) = (stdin_data, child.stdin.take()) {
        use std::io::Write;
        std::thread::spawn(move || {
            let w = si.write_all(&data);
            drop(w); // the agent may exit without reading
        });
    }
    let pgid = i32::try_from(child.id()).unwrap_or(0);

    // Observe while it runs.
    let mut cur = start_obs.clone();
    let (mut first_change, mut last_change): (Option<f64>, Option<f64>) = (None, None);
    let timeout = o.timeout_s.map(Duration::from_secs_f64);
    let mut timed_out = false;
    let mut turn_limit_hit: Option<u64> = None;
    let mut last_turn_check = Instant::now();
    let status = loop {
        match child.try_wait()? {
            Some(s) => break s,
            None => {
                let now = t0.elapsed();
                // A pilot asks for a stop by creating `<out>/stop`: same kill as a timeout, but
                // the session is recorded as killed.
                if o.out.join("stop").exists() {
                    kill_group(pgid, rustix::process::Signal::TERM);
                    std::thread::sleep(Duration::from_millis(500));
                    kill_group(pgid, rustix::process::Signal::KILL);
                    break child.wait()?;
                }
                if timeout.is_some_and(|t| now >= t) {
                    timed_out = true;
                    kill_group(pgid, rustix::process::Signal::TERM);
                    std::thread::sleep(Duration::from_millis(500));
                    kill_group(pgid, rustix::process::Signal::KILL);
                    break child.wait()?;
                }
                // The agent is given `max_turns` and is expected to stop itself. With a stream the
                // harness can read, it also counts the turns and kills the agent past the limit.
                if let (Some(limit), "claude-stream-json") = (o.max_turns, o.usage.as_str())
                    && last_turn_check.elapsed() >= Duration::from_millis(500)
                {
                    last_turn_check = Instant::now();
                    let seen = turns_seen(&o.out.join("stdout.raw"));
                    if seen > u64::from(limit) {
                        turn_limit_hit = Some(seen);
                        kill_group(pgid, rustix::process::Signal::TERM);
                        std::thread::sleep(Duration::from_millis(500));
                        kill_group(pgid, rustix::process::Signal::KILL);
                        break child.wait()?;
                    }
                }
                let s = observe(&dir);
                if s != cur {
                    cur = s;
                    last_change = Some(now.as_secs_f64());
                    first_change.get_or_insert(now.as_secs_f64());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    };
    let agent_end = t0.elapsed().as_secs_f64();
    kill_group(pgid, rustix::process::Signal::KILL);

    // Measure the change (H7).
    if observe(&dir) != cur {
        last_change = Some(agent_end);
        first_change.get_or_insert(agent_end);
    }
    let tree_end = tree_id(&dir)?;
    let commits: u64 = git(&dir, &["rev-list", "--count", &format!("{head}..HEAD")])
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if (tree_end != tree_start || commits > 0) && first_change.is_none() {
        first_change = Some(agent_end);
        last_change = Some(agent_end);
    }
    let (mut files, mut ins, mut del) = (0u64, 0u64, 0u64);
    if tree_end != tree_start
        && let Ok(ns) = git(&dir, &["diff", "--numstat", &tree_start, &tree_end])
    {
        for l in ns.lines() {
            let mut p = l.split('\t');
            files += 1;
            ins += p.next().and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
            del += p.next().and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
        }
        if let Ok(patch) = git(&dir, &["diff", &tree_start, &tree_end]) {
            std::fs::write(o.out.join("diff.patch"), patch + "\n")?;
        }
    }

    // Proofs, then the closing check on a copy with the overlay (H1, H2, I11).
    let rest = Duration::from_secs(600);
    let mut proofs = String::new();
    for (i, c) in item["acceptance"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let code = match c["proof"]["command"].as_str() {
            Some(cmd) => {
                let (code, secs) = run_shell(&dir, cmd, rest, None);
                json!({"index": i, "id": c["id"], "exit_code": code, "seconds": round3(secs)})
            }
            None => json!({"index": i, "id": c["id"], "exit_code": null, "seconds": 0}),
        };
        proofs.push_str(&format!("{code}\n"));
    }
    if !proofs.is_empty() {
        std::fs::write(o.out.join("proofs.jsonl"), proofs)?;
    }
    let check_cmd = o
        .check
        .clone()
        .or_else(|| item["check"].as_str().map(String::from));
    let mut leak = "not_run";
    let (mut check_phase, mut check_result, mut check_code) = (Value::Null, "none", Value::Null);
    if let Some(cmd) = &check_cmd {
        let t_check = t0.elapsed().as_secs_f64();
        let mut check_dir = dir.clone();
        let copy = o.overlay.as_ref().map(|ov| {
            let c = std::env::temp_dir()
                .join(format!("loopless-check-{run_id}-{}", std::process::id()));
            (ov.clone(), c)
        });
        if let Some((ov, c)) = &copy {
            copy_dir(&dir, c)?;
            if ov.is_dir() {
                let mut files_ov = Vec::new();
                overlay_files(ov, ov, &mut files_ov);
                leak = "clean";
                for rel in &files_ov {
                    if let (Ok(a), Ok(b)) =
                        (std::fs::read(ov.join(rel)), std::fs::read(dir.join(rel)))
                        && a == b
                    {
                        leak = "leak";
                    }
                }
                copy_dir(&ov.join("."), c)?;
            } else {
                // As SWE-bench does: the files the hidden patch touches go back to the base
                // before it applies, so an agent that edited the same test file cannot block it.
                let p = ov.to_string_lossy().to_string();
                let text = std::fs::read_to_string(ov).unwrap_or_default();
                for f in text.lines().filter_map(|l| l.strip_prefix("--- a/")) {
                    drop(git(c, &["checkout", &head, "--", f]));
                }
                git(c, &["apply", &p])?;
            }
            check_dir = c.clone();
        }
        let (code, _) = run_shell(&check_dir, cmd, rest, Some(&o.out.join("check.log")));
        if let Some((_, c)) = &copy {
            drop(std::fs::remove_dir_all(c));
        }
        let end_check = t0.elapsed().as_secs_f64();
        check_phase = json!({"start_s": round3(t_check), "dur_s": round3(end_check - t_check), "source": "observed"});
        check_result = if code == Some(0) { "pass" } else { "fail" };
        check_code = json!(code.unwrap_or(-1));
    }
    let duration = t0.elapsed().as_secs_f64();
    if !o.keep {
        if o.mode == Mode::Worktree {
            drop(git(
                Path::new(&repo),
                &["worktree", "remove", "--force", &dir.to_string_lossy()],
            ));
        } else if o.dir.is_none() {
            drop(std::fs::remove_dir_all(&dir));
        }
    }

    // Usage and the final message, from the raw stdout (A3).
    let raw = std::fs::read(o.out.join("stdout.raw")).unwrap_or_default();
    let ex = extract::by_name(&o.usage, &raw);
    let exit_code = status.code().map(i64::from);
    let claim_detail = ex.claim.as_ref().map(|c| c.1.clone()).unwrap_or_default();
    let exit_kind = if timed_out {
        "timeout"
    } else if turn_limit_hit.is_some() {
        "budget"
    } else if status.code().is_none() {
        "killed"
    } else if exit_code == Some(0)
        && !matches!(ex.claim.as_ref().map(|c| c.0.as_str()), Some("failed"))
    {
        "done"
    } else if ["error_max_turns", "error_max_budget_usd"].contains(&claim_detail.as_str())
        && (o.max_turns.is_some() || o.budget_usd.is_some())
    {
        "budget"
    } else {
        "error"
    };
    let claim_infra = ex.claim.as_ref().is_some_and(|c| c.0 == "infra");
    if exit_kind == "error" && exit_code == Some(0) {
        warnings.push(json!({"code": "claim_failed", "detail": claim_detail}));
    }
    // Limits the harness cannot enforce itself are checked after the fact (never silently).
    if let Some(n) = turn_limit_hit {
        warnings.push(json!({"code": "turn_limit_killed",
            "detail": format!("killed after {n} turns, max_turns is {}", o.max_turns.unwrap_or(0))}));
    }
    let used = |k: &str| ex.usage[k]["value"].as_f64();
    if let (Some(limit), Some(turns)) = (o.max_turns, used("turns"))
        && turns > f64::from(limit)
    {
        warnings.push(json!({"code": "limit_exceeded",
            "detail": format!("{turns} turns, max_turns is {limit}")}));
    }
    if let (Some(limit), Some(cost)) = (o.budget_usd, used("cost_usd"))
        && cost > limit * 1.05
    {
        warnings.push(json!({"code": "limit_exceeded",
            "detail": format!("cost {cost:.4} USD, budget_usd is {limit}")}));
    }
    let can_see = ex.adapter.is_some();
    if (o.max_turns.is_some() || o.budget_usd.is_some()) && !can_see {
        warnings.push(json!({"code": "limit_unverified",
            "detail": "max_turns and budget_usd are passed to the agent (LOOPLESS_MAX_TURNS, LOOPLESS_BUDGET_USD); with no usage adapter the harness cannot see whether it applied them"}));
    }
    // `done` needs exit 0, and `error` a non-zero exit: an agent that exits 0 but claims failure
    // is recorded as done with a warning, its claim never overrides the evidence (A7).
    let exit_kind = if exit_kind == "error" && exit_code == Some(0) {
        "done"
    } else {
        exit_kind
    };

    let (c_orient, c_change, c_settle) = match first_change {
        None => (agent_end, None, None),
        Some(fc) => {
            let lc = last_change.unwrap_or(fc).min(agent_end).max(fc);
            (fc, Some((fc, lc - fc)), Some((lc, agent_end - lc)))
        }
    };
    let ph =
        |s: f64, d: f64| json!({"start_s": round3(s), "dur_s": round3(d), "source": "observed"});
    let phases = json!({
        "orient": ph(0.0, c_orient),
        "change": c_change.map_or(Value::Null, |(s, d)| ph(s, d)),
        "settle": c_settle.map_or(Value::Null, |(s, d)| ph(s, d)),
        "check": check_phase,
    });
    // Phases must be contiguous after rounding (R1): rebuild each start from the previous end.
    let mut phases = phases;
    if let (Some(oe), Some(cd)) = (
        phases["orient"]["dur_s"].as_f64(),
        phases["change"]["dur_s"].as_f64(),
    ) {
        phases["change"]["start_s"] = json!(oe);
        phases["settle"]["start_s"] = json!(round3(oe + cd));
    }

    let item_closed: Value = if backend.is_some() {
        json!(o.close_on_pass && check_result == "pass")
    } else {
        Value::Null
    };
    let claimed = item_closed.as_bool().unwrap_or(exit_kind == "done");
    let message = ex.final_message.clone();
    let conclusion = message.as_ref().map_or(Value::Null, |m| {
        let t: String = m.chars().take(4000).collect();
        json!({"text": t, "truncated": m.chars().count() > 4000})
    });
    let overlap_flag = overlap.map_or(Value::Null, Value::Bool);
    let mut report = json!({
        "schema": "loopless.session/0",
        "run": {"id": run_id, "started": rfc3339(started_wall),
                "ended": rfc3339(started_wall + Duration::from_secs_f64(duration)),
                "duration_s": round3(duration)},
        "item": {"id": item_id, "title": item["title"], "digest": digest(&item_bytes)},
        "harness": {"name": "loopless", "version": env!("CARGO_PKG_VERSION")},
        "agent": {"name": agent_name(o),
                  "model": ex.model, "command_digest": digest(o.argv.join("\0").as_bytes()),
                  "adapter": ex.adapter},
        "workspace": {"mode": o.mode.name(), "prep_s": round3(prep_s), "base_sha": base, "commits_at_start": commits_at_start},
        "phases": phases,
        "outcome": {"exit_code": exit_code, "exit_kind": exit_kind, "item_closed": item_closed,
                    "check": {"result": check_result, "exit_code": check_code},
                    "change": {"tree_start": tree_start, "tree_end": tree_end, "files": files,
                               "insertions": ins, "deletions": del, "commits": commits},
                    "conclusion": conclusion},
        "usage": ex.usage,
        "limits": {"timeout_s": o.timeout_s, "budget_usd": o.budget_usd, "max_turns": o.max_turns,
                   "enforced": enforced_by(o)},
        "flags": {"claimed_done_check_failed": claimed && check_result == "fail",
                  "leak_check": leak, "workspace_overlap": overlap_flag, "warnings": warnings},
    });
    if let Some(g) = item.get("group") {
        report["group"] = g.clone();
    }
    if !staged.is_empty() {
        report["resources"] = super::resources::report(&staged, ex.reads.as_deref());
    }
    if claim_infra {
        return Ok(RunOutcome {
            report,
            out: o.out.clone(),
            code: 4,
        });
    }
    let probs = schema::check_as("session", &report)?;
    if !probs.is_empty() {
        std::fs::write(
            o.out.join("report.invalid.json"),
            serde_json::to_string_pretty(&report)?,
        )?;
        bail!("the report breaks the contract: {}", probs.join("; "));
    }

    // Events, then the report last (H9), then the hooks (E6).
    let ctx = EventCtx {
        run: report["run"]["id"].as_str().unwrap_or(""),
        item: &item_id,
        message: message.as_deref(),
        exit_kind,
        exit_code,
        check: check_result,
        blocked_exit: o.blocked_exit,
    };
    let evs = hooks::events(&ctx);
    std::fs::write(
        o.out.join("events.jsonl"),
        evs.iter().map(|e| format!("{e}\n")).collect::<String>(),
    )?;
    std::fs::write(
        o.out.join("run.json"),
        serde_json::to_string_pretty(&json!({
            "schema": "loopless.run/0", "run_id": report["run"]["id"], "item": item_path.to_string_lossy(),
            "agent": {"command": o.argv, "usage": o.usage, "stdin": o.stdin},
            "out": o.out.to_string_lossy(),
        }))?,
    )?;
    let tmp = o.out.join("report.json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(&report)? + "\n")?;
    std::fs::rename(&tmp, o.out.join("report.json"))?;
    if hooks_ready && let Some(b) = &backend {
        let defs = hooks::load_hooks(
            o.backend.as_deref().unwrap_or(Path::new(".")),
            o.close_on_pass,
            check_result == "pass",
        );
        drop(hooks::deliver(&o.out, b, &defs));
    }
    if !o.plugins.is_empty()
        && let Some(h) = &o.home
    {
        super::plugin::deliver_all(h, &o.out, &o.plugins);
    }
    Ok(RunOutcome {
        report,
        out: o.out.clone(),
        code: 0,
    })
}

/// `--agent-name`, else the command's file name, or the script's stem when the command is an
/// interpreter (`sh claude.sh` is `claude`).
fn agent_name(o: &RunOpts) -> String {
    agent_name_of(o.agent_name.as_deref(), &o.argv)
}

pub fn agent_name_of(given: Option<&str>, argv: &[String]) -> String {
    if let Some(n) = given {
        return n.to_owned();
    }
    let base = |p: &str| {
        Path::new(p)
            .file_name()
            .map_or(p.to_owned(), |n| n.to_string_lossy().to_string())
    };
    let prog = argv.first().map_or(String::new(), |p| base(p));
    let interpreter = [
        "sh", "bash", "zsh", "dash", "python", "python3", "node", "ruby",
    ];
    match argv.get(1) {
        Some(script) if interpreter.contains(&prog.as_str()) && !script.starts_with('-') => {
            Path::new(script)
                .file_stem()
                .map_or(prog, |n| n.to_string_lossy().to_string())
        }
        _ => prog,
    }
}

/// Distinct assistant messages in a Claude stream so far: the turns the agent has taken.
fn turns_seen(stdout: &Path) -> u64 {
    let text = std::fs::read_to_string(stdout).unwrap_or_default();
    let ids: std::collections::BTreeSet<String> = text
        .lines()
        .filter(|l| l.contains("\"type\":\"assistant\""))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| v["message"]["id"].as_str().map(String::from))
        .collect();
    ids.len() as u64
}

/// Who holds each limit: `harness` kills the agent, `agent` is told and expected to stop itself,
/// `harness+agent` both (turns of a Claude stream). Only the limits that were set appear.
fn enforced_by(o: &RunOpts) -> Value {
    let mut m = serde_json::Map::new();
    if o.timeout_s.is_some() {
        m.insert("timeout_s".into(), json!("harness"));
    }
    if o.max_turns.is_some() {
        let by = if o.usage == "claude-stream-json" {
            "harness+agent"
        } else {
            "agent"
        };
        m.insert("max_turns".into(), json!(by));
    }
    if o.budget_usd.is_some() {
        m.insert("budget_usd".into(), json!("agent"));
    }
    Value::Object(m)
}
