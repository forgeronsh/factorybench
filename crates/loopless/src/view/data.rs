//! What the UI reads: the runs of a loopless home, the session reports found under extra
//! folders, and the items. Everything is read, nothing is written, and an unreadable file
//! is a line in `problems`, never a crash.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

use crate::loopless::{item, pilot, rules};

/// Where a run stands, the same words as `docs/pilot.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Running,
    Done,
    Unproven,
    Blocked,
    Failed,
    Crashed,
    Stopped,
}

impl State {
    pub const ALL: [Self; 7] = [
        Self::Running,
        Self::Done,
        Self::Unproven,
        Self::Blocked,
        Self::Failed,
        Self::Crashed,
        Self::Stopped,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Done => "done",
            Self::Unproven => "unproven",
            Self::Blocked => "blocked",
            Self::Failed => "failed",
            Self::Crashed => "crashed",
            Self::Stopped => "stopped",
        }
    }

    fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.label() == word)
    }

    /// A run that ended, one way or the other.
    pub const fn ended(self) -> bool {
        match self {
            Self::Running => false,
            Self::Done
            | Self::Unproven
            | Self::Blocked
            | Self::Failed
            | Self::Crashed
            | Self::Stopped => true,
        }
    }

    /// The state a session report alone tells: what `loopless` writes in its events.
    fn of_report(report: &Value) -> Self {
        let kind = report["outcome"]["exit_kind"].as_str().unwrap_or("error");
        let check = report["outcome"]["check"]["result"]
            .as_str()
            .unwrap_or("none");
        match (kind, check) {
            ("done", "fail") => Self::Unproven,
            ("done", _) => Self::Done,
            _ => Self::Failed,
        }
    }
}

/// One run, from the home or from a loose session report.
#[derive(Debug, Clone)]
pub struct Run {
    pub id: String,
    pub item: String,
    pub title: Option<String>,
    pub agent: String,
    pub model: Option<String>,
    pub state: State,
    /// Seconds since the epoch.
    pub started: Option<u64>,
    pub elapsed_s: f64,
    pub check: Option<String>,
    pub tokens: Option<u64>,
    pub cost_usd: Option<f64>,
    /// Files, insertions, deletions.
    pub change: Option<(u64, u64, u64)>,
    pub conclusion: String,
    pub phases: Vec<(String, f64)>,
    pub warnings: Vec<String>,
    pub dir: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct ItemRow {
    pub id: String,
    pub title: String,
    pub ready: bool,
    pub runs: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub home: PathBuf,
    /// Newest first.
    pub runs: Vec<Run>,
    pub items: Vec<ItemRow>,
    pub problems: Vec<String>,
    /// Seconds since the epoch when it was read.
    pub at: u64,
}

pub fn now_s() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

fn metric(report: &Value, key: &str) -> Option<f64> {
    report["usage"][key]["value"].as_f64()
}

fn secs(v: f64) -> Option<u64> {
    (v.is_finite() && v >= 0.0).then_some(v as u64)
}

/// The fields a session report adds to a run.
fn fill(run: &mut Run, report: &Value) {
    run.model = text(&report["agent"]["model"]);
    run.check = text(&report["outcome"]["check"]["result"]);
    run.elapsed_s = report["run"]["duration_s"]
        .as_f64()
        .unwrap_or(run.elapsed_s);
    if run.started.is_none() {
        run.started = report["run"]["started"]
            .as_str()
            .and_then(rules::parse_ts)
            .and_then(secs);
    }
    let sum = [metric(report, "tokens_in"), metric(report, "tokens_out")];
    run.tokens = sum
        .iter()
        .any(Option::is_some)
        .then(|| sum.iter().flatten().sum::<f64>())
        .and_then(secs);
    run.cost_usd = metric(report, "cost_usd");
    let change = &report["outcome"]["change"];
    run.change = match (
        change["files"].as_u64(),
        change["insertions"].as_u64(),
        change["deletions"].as_u64(),
    ) {
        (Some(f), Some(i), Some(d)) => Some((f, i, d)),
        _ => None,
    };
    if let Some(conclusion) = report["outcome"]["conclusion"]["text"].as_str() {
        run.conclusion = conclusion.to_owned();
    }
    if let Some(phases) = report["phases"].as_object() {
        let mut rows: Vec<(f64, String, f64)> = phases
            .iter()
            .filter_map(|(name, p)| {
                Some((p["start_s"].as_f64()?, name.clone(), p["dur_s"].as_f64()?))
            })
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        run.phases = rows.into_iter().map(|(_, n, d)| (n, d)).collect();
    }
    if let Some(flags) = report["flags"].as_object() {
        if flags.get("claimed_done_check_failed") == Some(&Value::Bool(true)) {
            run.warnings.push("said done, the check failed".to_owned());
        }
        if flags.get("leak_check").and_then(Value::as_str) == Some("leak") {
            run.warnings.push("the agent read hidden files".to_owned());
        }
        if let Some(w) = flags.get("warnings").and_then(Value::as_array) {
            run.warnings
                .extend(w.iter().filter_map(Value::as_str).map(str::to_owned));
        }
    }
}

fn blank(id: String) -> Run {
    Run {
        id,
        item: String::new(),
        title: None,
        agent: String::new(),
        model: None,
        state: State::Failed,
        started: None,
        elapsed_s: 0.0,
        check: None,
        tokens: None,
        cost_usd: None,
        change: None,
        conclusion: String::new(),
        phases: Vec::new(),
        warnings: Vec::new(),
        dir: None,
    }
}

/// A run of `<home>/runs/`, as `loopless status` reports it, with its session report.
fn home_run(home: &Path, id: &str) -> Option<Run> {
    let status = pilot::status(home, id).ok()?;
    let dir = home.join("runs").join(id);
    let mut run = blank(id.to_owned());
    run.item = status["item"].as_str().unwrap_or("").to_owned();
    run.agent = status["agent"].as_str().unwrap_or("").to_owned();
    run.state = status["state"]
        .as_str()
        .and_then(State::parse)
        .unwrap_or(State::Failed);
    run.elapsed_s = status["elapsed_s"].as_f64().unwrap_or(0.0);
    run.started = read_json(&dir.join("state.json")).and_then(|s| s["started"].as_u64());
    if let Some(report) = read_json(&dir.join("report.json")) {
        fill(&mut run, &report);
        run.title = text(&report["item"]["title"]);
    }
    if let Some(detail) = status["detail"].as_str() {
        run.conclusion = detail.to_owned();
    }
    run.dir = Some(dir);
    Some(run)
}

/// A session report found under a folder given to `loopless ui`.
fn loose_run(path: &Path, report: &Value) -> Run {
    let id = report["run"]["id"]
        .as_str()
        .map_or_else(|| path.display().to_string(), str::to_owned);
    let mut run = blank(id);
    run.item = report["item"]["id"].as_str().unwrap_or("").to_owned();
    run.title = text(&report["item"]["title"]);
    run.agent = report["agent"]["name"].as_str().unwrap_or("").to_owned();
    run.state = State::of_report(report);
    fill(&mut run, report);
    run.dir = path.parent().map(Path::to_path_buf);
    run
}

/// Session reports (`loopless.session/0`) under `root`, at most four folders deep.
fn find_reports(root: &Path, depth: u8, out: &mut Vec<(PathBuf, Value)>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if depth > 0 {
                find_reports(&path, depth - 1, out);
            }
        } else if path.extension().is_some_and(|e| e == "json")
            && let Some(v) = read_json(&path)
            && v["schema"] == "loopless.session/0"
        {
            out.push((path, v));
        }
    }
}

fn items_of(home: &Path, runs: &[Run], problems: &mut Vec<String>) -> Vec<ItemRow> {
    let dir = home.join("items");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Some(doc) = read_json(&path) else {
            problems.push(format!("{}: not readable JSON", path.display()));
            continue;
        };
        let id = doc["id"].as_str().unwrap_or("").to_owned();
        rows.push(ItemRow {
            title: doc["title"].as_str().unwrap_or("").to_owned(),
            ready: item::gate(&doc)["ready"] == true,
            runs: runs.iter().filter(|r| r.item == id).count(),
            id,
        });
    }
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    rows
}

impl Snapshot {
    /// Reads the home and every extra folder.
    pub fn load(home: &Path, extra: &[PathBuf]) -> Self {
        let mut problems = Vec::new();
        let mut runs = Vec::new();
        if let Ok(entries) = std::fs::read_dir(home.join("runs")) {
            for entry in entries.filter_map(Result::ok) {
                let id = entry.file_name().to_string_lossy().into_owned();
                if entry.path().join("state.json").is_file() {
                    match home_run(home, &id) {
                        Some(run) => runs.push(run),
                        None => problems.push(format!("run {id}: not readable")),
                    }
                }
            }
        }
        let mut seen: BTreeSet<String> = runs.iter().map(|r| r.id.clone()).collect();
        for root in extra {
            let mut found = Vec::new();
            find_reports(root, 4, &mut found);
            for (path, report) in found {
                let run = loose_run(&path, &report);
                // A report in the home's own run folder is that run already.
                if seen.insert(run.id.clone()) {
                    runs.push(run);
                }
            }
        }
        // Newest first; runs with no time go last, by name.
        runs.sort_by(|a, b| b.started.cmp(&a.started).then_with(|| a.id.cmp(&b.id)));
        let items = items_of(home, &runs, &mut problems);
        // A run still going has no report yet: its title is its item's.
        for run in &mut runs {
            if run.title.is_none() {
                run.title = items
                    .iter()
                    .find(|i| i.id == run.item)
                    .map(|i| i.title.clone());
            }
        }
        Self {
            home: home.to_path_buf(),
            runs,
            items,
            problems,
            at: now_s(),
        }
    }

    pub fn count(&self, state: State) -> usize {
        self.runs.iter().filter(|r| r.state == state).count()
    }

    /// Seconds a run has been going, for a running one counted from its start.
    pub fn elapsed(&self, run: &Run) -> f64 {
        match (run.state, run.started) {
            (State::Running, Some(t)) => self.at.saturating_sub(t) as f64,
            _ => run.elapsed_s,
        }
    }
}

/// What the agent did last, one short line each (a running run's `stdout.raw`).
pub fn tail(run: &Run, n: usize) -> Vec<String> {
    let Some(dir) = &run.dir else {
        return Vec::new();
    };
    // `pilot::tail` wants the home and the run: the folder is `<home>/runs/<id>`.
    let Some(home) = dir.parent().and_then(Path::parent) else {
        return Vec::new();
    };
    pilot::tail(home, &run.id, n).unwrap_or_default()
}
