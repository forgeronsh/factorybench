//! The commands that run things: `run`, `resume`, `report`, `doctor`, `tasks`.

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::cli::{ReportCmd, ResumeCmd, RunArgs, RunCmd, ShowArgs};
use crate::config::{AgentKind, Config};
use crate::engine::{Control, RunSummary};
use crate::events::Event;
use crate::matrix::{self, Task};
use crate::report;
use crate::runner::{self, Mode};
use crate::scoring::RunRow;
use crate::store::{CellResult, Store};
use crate::ui::{self, UiKind};

pub async fn run(cmd: RunCmd) -> Result<ExitCode> {
    let cfg = cmd.args.config()?;
    let mode = match (cmd.resume, cmd.force) {
        (false, _) => Mode::Fresh,
        (true, false) => Mode::Resume,
        (true, true) => Mode::Force,
    };
    go(cfg, mode, &cmd.show).await
}

pub async fn resume(cmd: ResumeCmd) -> Result<ExitCode> {
    let store = Store::open(&cmd.out)?;
    let manifest = store
        .load_manifest()?
        .with_context(|| format!("{} holds no run (no run.json)", cmd.out.display()))?;
    let mut cfg = manifest.config;
    cfg.out = cmd.out;
    if let Some(n) = cmd.max_cells {
        cfg.concurrency.cells = n;
    }
    go(
        cfg,
        if cmd.force { Mode::Force } else { Mode::Resume },
        &cmd.show,
    )
    .await
}

async fn go(cfg: Config, mode: Mode, show: &ShowArgs) -> Result<ExitCode> {
    let cfg_tasks_dir = cfg.tasks_dir.clone();
    let parallel = cfg.concurrency.cells;
    let name = cfg.name.clone();
    let prepared = runner::build(cfg, mode)?;
    for w in &prepared.warnings {
        eprintln!("loopless: {w}");
    }
    let store = prepared.store.clone();
    let kind = match show.ui {
        UiKind::Auto if std::io::stdout().is_terminal() => UiKind::Tui,
        UiKind::Auto => UiKind::Plain,
        k => k,
    };

    let (tx, rx) = mpsc::unbounded_channel::<Event>();
    let cancel = CancellationToken::new();
    let control = Arc::new(Control::default());
    spawn_signal_handler(cancel.clone());

    let ui_task = match kind {
        UiKind::Tui => {
            let (c, k) = (cancel.clone(), Arc::clone(&control));
            tokio::task::spawn_blocking(move || ui::tui::run(rx, c, k, parallel))
        }
        UiKind::Plain => {
            let verbose = show.verbose;
            tokio::task::spawn_blocking(move || {
                tokio::runtime::Handle::current().block_on(ui::plain::run(rx, verbose, parallel));
                Ok(())
            })
        }
        UiKind::Json => tokio::task::spawn_blocking(move || {
            tokio::runtime::Handle::current().block_on(ui::json::run(rx));
            Ok(())
        }),
        UiKind::Snapshot => tokio::task::spawn_blocking(move || {
            let mut rx = rx;
            let mut view = crate::events::RunView::default();
            let mut half_shown = false;
            let t0 = std::time::Instant::now();
            while let Some(e) = rx.blocking_recv() {
                view.now_ms = u64::try_from(t0.elapsed().as_millis()).unwrap_or(u64::MAX);
                view.apply(&e);
                if !half_shown && view.done() * 2 >= view.cells.len() && view.running() > 0 {
                    half_shown = true;
                    println!("{}", ui::tui::snapshot(&view, 130, 34, ui::tui::Tab::Cells));
                }
            }
            println!("{}", ui::tui::snapshot(&view, 130, 34, ui::tui::Tab::Cells));
            println!(
                "{}",
                ui::tui::snapshot(&view, 130, 34, ui::tui::Tab::Results)
            );
            Ok(())
        }),
        UiKind::Quiet | UiKind::Auto => tokio::task::spawn_blocking(move || {
            let mut rx = rx;
            while rx.blocking_recv().is_some() {}
            Ok(())
        }),
    };
    let summary = prepared.execute(tx, cancel.clone(), control).await;
    ui_task.await.context("the UI stopped")??;

    finish(
        &store,
        &name,
        &cfg_tasks_dir,
        &summary,
        kind != UiKind::Json,
    )
}

fn spawn_signal_handler(cancel: CancellationToken) {
    tokio::spawn(async move {
        let mut presses = 0;
        loop {
            if tokio::signal::ctrl_c().await.is_err() {
                return;
            }
            presses += 1;
            if presses == 1 {
                eprintln!(
                    "\nfb: stopping the sessions, results are kept (Ctrl-C again to quit now). Continue with `loopless bench resume`."
                );
                cancel.cancel();
            } else {
                std::process::exit(130);
            }
        }
    });
}

/// Writes the reports and prints the end of a run; the exit code says how it went.
fn finish(
    store: &Store,
    name: &str,
    tasks_dir: &Path,
    summary: &RunSummary,
    print: bool,
) -> Result<ExitCode> {
    let (results, _) = store.load_results()?;
    let all: Vec<CellResult> = results.into_values().collect();
    let tasks = matrix::load_tasks(tasks_dir).unwrap_or_default();
    let rows = rows_of(&all, &tasks);
    let rep = report::build(name, &rows, &all);
    std::fs::write(store.root.join("report.md"), rep.markdown(&rows))?;
    std::fs::write(store.root.join("report.json"), rep.json())?;
    if print {
        if rows.is_empty() {
            println!("\nNo finished cell yet.");
        } else {
            println!("{}", rep.terminal());
        }
        println!(
            "Reports: {}/report.md, report.json; rows: runs.jsonl",
            store.root.display()
        );
    }
    if summary.cancelled {
        println!(
            "Cancelled with {} cell(s) unfinished. Continue: loopless bench resume {}",
            summary.stopped,
            store.root.display()
        );
        return Ok(ExitCode::from(130));
    }
    if summary.budget_stop {
        println!(
            "Stopped by the budget with {} cell(s) not run. Raise it and `fb resume {}`.",
            summary.stopped,
            store.root.display()
        );
        return Ok(ExitCode::from(3));
    }
    Ok(if summary.error > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

fn rows_of(results: &[CellResult], tasks: &[Task]) -> Vec<RunRow> {
    let mut rows: Vec<RunRow> = results.iter().filter_map(|r| r.row.clone()).collect();
    for r in &mut rows {
        r.apply_scope(tasks);
    }
    rows.sort_by(|a, b| {
        (a.run, &a.task, &a.method, &a.model).cmp(&(b.run, &b.task, &b.method, &b.model))
    });
    rows
}

pub fn report_cmd(cmd: ReportCmd) -> Result<ExitCode> {
    let tasks = matrix::load_tasks(&cmd.tasks_dir).unwrap_or_default();
    let (rows, all, name, dir): (Vec<RunRow>, Vec<CellResult>, String, Option<PathBuf>) =
        if cmd.path.is_dir() {
            let store = Store::open(&cmd.path)?;
            let (results, _) = store.load_results()?;
            let all: Vec<CellResult> = results.into_values().collect();
            let name = store
                .load_manifest()?
                .map_or_else(|| "run".to_owned(), |m| m.name);
            (rows_of(&all, &tasks), all, name, Some(cmd.path.clone()))
        } else {
            // A runs.jsonl, from this tool or from report.py.
            let text = std::fs::read_to_string(&cmd.path)
                .with_context(|| format!("cannot read {}", cmd.path.display()))?;
            let mut rows = Vec::new();
            for (i, l) in text
                .lines()
                .enumerate()
                .filter(|(_, l)| !l.trim().is_empty())
            {
                let mut r: RunRow = serde_json::from_str(l)
                    .with_context(|| format!("line {} is not a run", i + 1))?;
                r.apply_scope(&tasks);
                if r.model.is_empty() {
                    r.model = "unknown".to_owned();
                }
                rows.push(r);
            }
            let name = cmd
                .path
                .file_stem()
                .map_or_else(|| "runs".to_owned(), |s| s.to_string_lossy().into_owned());
            (rows, vec![], name, None)
        };
    if rows.is_empty() {
        bail!("no finished run in {}", cmd.path.display());
    }
    let rep = report::build(&name, &rows, &all);
    if cmd.json {
        println!("{}", rep.json());
    } else {
        println!("{}", rep.terminal());
    }
    if let (Some(dir), false) = (dir, cmd.no_files) {
        std::fs::write(dir.join("report.md"), rep.markdown(&rows))?;
        std::fs::write(dir.join("report.json"), rep.json())?;
        if !cmd.json {
            println!("Wrote {}/report.md and report.json", dir.display());
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// The bench as a consumer of `loopless.session/0`: every session report of the run is checked
/// against the contract, and each cell's tokens, seconds, tool calls and cost are derived from
/// the reports only and compared with what the engine wrote. Exit 1 on any difference.
pub fn sessions_cmd(run_dir: &Path, reviewer: &str) -> Result<ExitCode> {
    use crate::config::TokenBasis;
    use crate::loopless::consume;
    let store = Store::open(run_dir)?;
    let (results, _) = store.load_results()?;
    let (mut bad, mut cells, mut sessions) = (0, 0, 0);
    for (id, r) in &results {
        let Some(row) = &r.row else { continue };
        let loaded = match consume::load_cell(&store.cell_dir(id)) {
            Ok(l) => l,
            Err(e) => {
                println!("{id}: INVALID {e:#}");
                bad += 1;
                continue;
            }
        };
        if loaded.is_empty() {
            println!("{id}: no session reports");
            continue;
        }
        cells += 1;
        sessions += loaded.len();
        let d = consume::derive(&loaded, reviewer, TokenBasis::Billable);
        let near = |a: Option<f64>, b: f64| a.is_none_or(|a| (a - b).abs() < 1e-3);
        let ok = near(d.tokens, row.tokens)
            && near(d.review_tokens, row.review_tokens)
            && near(d.tool_calls, row.tool_calls)
            && near(d.cost_usd, row.cost_usd)
            && (d.seconds - row.seconds).abs() < 0.01 * loaded.len() as f64
            && d.timed_out == r.timed_out;
        println!(
            "{id}: {} sessions, tokens {:?} (row {}), seconds {:.2} (row {:.2}), cost {:?} (row {:.4}) {}",
            loaded.len(),
            d.tokens,
            row.tokens,
            d.seconds,
            row.seconds,
            d.cost_usd,
            row.cost_usd,
            if ok { "ok" } else { "DIFFERENT" }
        );
        bad += i32::from(!ok);
    }
    println!("{cells} cells, {sessions} session reports, {bad} problems");
    Ok(if bad == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    match v.len() {
        0 => 0.0,
        n if n % 2 == 1 => v[n / 2],
        n => f64::midpoint(v[n / 2 - 1], v[n / 2]),
    }
}

/// Calibration constants: what a method costs and how fast and reliable it is, per model, as
/// medians over the cells of a run (medians, not rankings: a few cells are noise). The file is
/// the thing to rerun and compare when a model or an agent changes.
pub fn baseline_cmd(run_dir: &Path, json: bool) -> Result<ExitCode> {
    use std::collections::BTreeMap;
    let store = Store::open(run_dir)?;
    let (results, _) = store.load_results()?;
    let mut groups: BTreeMap<(String, String), Vec<&RunRow>> = BTreeMap::new();
    for r in results.values() {
        if let Some(row) = &r.row {
            groups
                .entry((row.method.clone(), row.model.clone()))
                .or_default()
                .push(row);
        }
    }
    let mut out = Vec::new();
    for ((method, model), rows) in &groups {
        let n = rows.len();
        let passes = rows.iter().filter(|r| r.pass).count();
        let pass_rows: Vec<&&RunRow> = rows.iter().filter(|r| r.pass).collect();
        out.push(serde_json::json!({
            "method": method, "model": model, "cells": n,
            "pass_rate": passes as f64 / n as f64,
            "median_seconds": median(pass_rows.iter().map(|r| r.seconds).collect()),
            "median_tokens": median(pass_rows.iter().map(|r| r.tokens + r.review_tokens).collect()),
            "median_cost_usd": median(pass_rows.iter().map(|r| r.cost_usd).collect()),
            "note": "medians over passing cells",
        }));
    }
    let doc = serde_json::json!({"schema": "loopless.baseline/0", "run": run_dir.display().to_string(), "groups": out});
    std::fs::write(
        run_dir.join("baseline.json"),
        serde_json::to_string_pretty(&doc)? + "\n",
    )?;
    if json {
        println!("{}", serde_json::to_string_pretty(&doc)?);
    } else {
        println!(
            "{:<14} {:<10} {:>5} {:>6} {:>9} {:>10} {:>8}",
            "method", "model", "cells", "pass", "seconds", "tokens", "cost"
        );
        for g in &out {
            println!(
                "{:<14} {:<10} {:>5} {:>5.0}% {:>9.1} {:>10.0} {:>8.3}",
                g["method"].as_str().unwrap_or(""),
                g["model"].as_str().unwrap_or(""),
                g["cells"].as_u64().unwrap_or(0),
                g["pass_rate"].as_f64().unwrap_or(0.0) * 100.0,
                g["median_seconds"].as_f64().unwrap_or(0.0),
                g["median_tokens"].as_f64().unwrap_or(0.0),
                g["median_cost_usd"].as_f64().unwrap_or(0.0)
            );
        }
        println!("written: {}", run_dir.join("baseline.json").display());
    }
    Ok(ExitCode::SUCCESS)
}

pub fn tasks_cmd(dir: &Path) -> Result<ExitCode> {
    for t in matrix::load_tasks(dir)? {
        println!("{:<44} tier {} {}", t.id, t.tier, t.lang);
    }
    Ok(ExitCode::SUCCESS)
}

/// Checks what a real run needs, and says what is missing.
pub async fn doctor(args: &RunArgs) -> Result<ExitCode> {
    let mut cfg = args.config().or_else(|_| {
        let mut c = Config::default();
        c.finish()?;
        Ok::<Config, anyhow::Error>(c)
    })?;
    if args.agent.is_none() && args.config.is_none() {
        cfg.agent = AgentKind::Claude;
    }
    let bad = std::cell::Cell::new(0_u32);
    let check = |ok: bool, what: &str, fix: &str| {
        println!("{} {what}", if ok { "ok     " } else { "MISSING" });
        if !ok {
            println!("         {fix}");
            bad.set(bad.get() + 1);
        }
    };
    let which = |p: &str| {
        std::env::var_os("PATH")
            .is_some_and(|paths| std::env::split_paths(&paths).any(|d| d.join(p).exists()))
    };
    check(
        which(&cfg.claude.binary) || Path::new(&cfg.claude.binary).exists(),
        &format!("`{}` on PATH", cfg.claude.binary),
        "install Claude Code: https://code.claude.com/docs/en/quickstart",
    );
    check(
        std::env::var_os("ANTHROPIC_API_KEY").is_some()
            || std::env::var_os("CLAUDE_CODE_OAUTH_TOKEN").is_some()
            || Path::new(&std::env::var("HOME").unwrap_or_default())
                .join(".claude")
                .exists(),
        "authentication (ANTHROPIC_API_KEY, CLAUDE_CODE_OAUTH_TOKEN or a `claude auth login`)",
        "run `claude auth login`, or export ANTHROPIC_API_KEY (needed by --bare)",
    );
    check(
        cfg.bench.program.exists(),
        &format!("the harness {}", cfg.bench.program.display()),
        "run loopless bench from the loopless checkout, or give --bench",
    );
    let hidden = crate::isolation::hidden_pack(&cfg);
    check(
        hidden.join("tasks").exists(),
        &format!("the hidden pack at {}", hidden.display()),
        "get the private pack and set FACTORYBENCH_HIDDEN or --hidden (see README)",
    );
    check(
        which("git") && which("python3"),
        "git and python3",
        "the harness needs both",
    );
    check(
        cfg.tasks_dir.exists(),
        &format!("tasks in {}", cfg.tasks_dir.display()),
        "run loopless bench from the loopless checkout",
    );
    if args.probe && bad.get() == 0 {
        let out = tokio::process::Command::new(&cfg.claude.binary)
            .args([
                "-p",
                "Reply with the single word ok.",
                "--max-turns",
                "1",
                "--output-format",
                "json",
                "--no-session-persistence",
            ])
            .output()
            .await;
        let (ok, what) = match out {
            Ok(o) => {
                let text = String::from_utf8_lossy(&o.stdout).into_owned();
                let v: serde_json::Value = text
                    .lines()
                    .rev()
                    .find_map(|l| serde_json::from_str(l).ok())
                    .unwrap_or_default();
                let is_error = v["is_error"].as_bool().unwrap_or(true);
                let cost = v["total_cost_usd"].as_f64().unwrap_or(0.0);
                if o.status.success() && !is_error {
                    (
                        true,
                        format!("a real `claude -p` request answered (${cost:.4})"),
                    )
                } else {
                    let msg = v["result"].as_str().unwrap_or(text.trim());
                    (
                        false,
                        format!(
                            "a real `claude -p` request: {}",
                            crate::text::clip(msg, 120)
                        ),
                    )
                }
            }
            Err(e) => (false, format!("a real `claude -p` request: {e}")),
        };
        check(
            ok,
            &what,
            "run `claude auth login`, or export ANTHROPIC_API_KEY",
        );
    }
    let bad = bad.get();
    if bad > 0 {
        println!("\n{bad} thing(s) to fix before a real run. `--agent mock` needs none of them.");
        return Ok(ExitCode::from(1));
    }
    println!("\nReady. Try: fb plan -m raw -t ts-01* then fb run -m raw -t ts-01* --runs 1");
    Ok(ExitCode::SUCCESS)
}
