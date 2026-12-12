//! The scheduler and the life of a cell.
//!
//! A cell goes: prepare the task directory, run the stages of the method (author, coder), run
//! the review rounds (reviewer, then the fixer when the review blocks), score with the hidden
//! tests, write the result. Cells run in parallel under four limits: cells at once, distinct
//! tasks at once, sessions per model, and scorings at once. A cancel stops every session
//! (their process groups) and leaves the unfinished cells without a result, so a resume runs
//! them again; a finished cell is never run twice.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use tokio::sync::{Notify, Semaphore, mpsc};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::agent::{Agent, AgentIo, AgentOutcome, AgentRequest, AgentStatus, Signal};
use crate::config::{Config, Keep};
use crate::events::Event;
use crate::matrix::{Cell, Task};
use crate::scoring::RunRow;
use crate::spec::MethodSpec;
use crate::store::{CellResult, StageRecord, Store, Verdict, now_ms};
use crate::text;
use crate::workspace::{Score, Workspace};

/// A method with what it needs to run: its variables and the text of its instruction files.
pub struct LoadedMethod {
    pub spec: MethodSpec,
    pub vars: BTreeMap<String, String>,
    pub instructions: BTreeMap<String, String>,
}

impl LoadedMethod {
    /// `lenient`: an instruction file that cannot be read is replaced by nothing and listed
    /// in the second value, instead of failing. For the mock agent, which reads none.
    pub fn load(
        spec: MethodSpec,
        lookup: &impl Fn(&str) -> Option<String>,
        lenient: bool,
    ) -> Result<(Self, Vec<String>)> {
        let mut notes = Vec::new();
        let vars = match spec.resolved_vars(lookup) {
            Ok(v) => v,
            Err(e) if lenient => {
                notes.push(format!("{e:#}"));
                BTreeMap::new()
            }
            Err(e) => return Err(e),
        };
        let mut instructions = BTreeMap::new();
        for role in spec.roles.keys() {
            match spec.instructions_text(role, lookup) {
                Ok(t) => {
                    instructions.insert(role.clone(), t);
                }
                Err(e) if lenient => {
                    notes.push(format!("{e:#}"));
                    instructions.insert(role.clone(), String::new());
                }
                Err(e) => return Err(e),
            }
        }
        Ok((
            Self {
                spec,
                vars,
                instructions,
            },
            notes,
        ))
    }

    /// A digest of everything that decides what the method does: a resumed run refuses to mix
    /// results of two different methods under one name.
    pub fn digest(&self) -> String {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut feed = |s: &str| {
            for b in s.bytes().chain(std::iter::once(0xff)) {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        };
        feed(&serde_json::to_string(&self.spec).unwrap_or_default());
        for (k, v) in &self.vars {
            feed(k);
            feed(v);
        }
        for (k, v) in &self.instructions {
            feed(k);
            feed(v);
        }
        format!("{h:016x}")
    }
}

/// Pause and resume of the scheduling, from the UI.
#[derive(Default)]
pub struct Control {
    pub paused: AtomicBool,
    pub wake: Notify,
}

impl Control {
    pub fn set_paused(&self, p: bool) {
        self.paused.store(p, Ordering::SeqCst);
        self.wake.notify_waiters();
    }
}

#[derive(Debug, Clone, Default)]
pub struct RunSummary {
    pub total: usize,
    pub pass: usize,
    pub fail: usize,
    pub error: usize,
    pub stopped: usize,
    pub cost_usd: f64,
    pub cancelled: bool,
    pub budget_stop: bool,
}

pub struct Engine {
    pub cfg: Arc<Config>,
    pub methods: BTreeMap<String, Arc<LoadedMethod>>,
    pub tasks: BTreeMap<String, Task>,
    pub agent: Arc<dyn Agent>,
    pub ws: Arc<dyn Workspace>,
    pub store: Store,
    pub events: mpsc::UnboundedSender<Event>,
    pub cancel: CancellationToken,
    pub control: Arc<Control>,
    prepare_sem: Arc<Semaphore>,
    score_sem: Arc<Semaphore>,
    model_slots: Mutex<HashMap<String, Arc<Semaphore>>>,
    event_log: Mutex<Option<std::fs::File>>,
}

struct CellEnd {
    id: String,
    task: String,
    result: Option<CellResult>,
}

impl Engine {
    #[expect(clippy::too_many_arguments, reason = "the parts of a run, built once")]
    pub fn new(
        cfg: Arc<Config>,
        methods: BTreeMap<String, Arc<LoadedMethod>>,
        tasks: Vec<Task>,
        agent: Arc<dyn Agent>,
        ws: Arc<dyn Workspace>,
        store: Store,
        events: mpsc::UnboundedSender<Event>,
        cancel: CancellationToken,
        control: Arc<Control>,
    ) -> Self {
        let event_log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(store.root.join("events.jsonl"))
            .ok();
        Self {
            prepare_sem: Arc::new(Semaphore::new(cfg.concurrency.prepare)),
            score_sem: Arc::new(Semaphore::new(cfg.concurrency.score)),
            model_slots: Mutex::new(HashMap::new()),
            event_log: Mutex::new(event_log),
            tasks: tasks.into_iter().map(|t| (t.id.clone(), t)).collect(),
            cfg,
            methods,
            agent,
            ws,
            store,
            events,
            cancel,
            control,
        }
    }

    fn emit(&self, e: Event) {
        if let Ok(mut guard) = self.event_log.lock()
            && let Some(f) = guard.as_mut()
            && let Ok(mut v) = serde_json::to_value(&e)
        {
            use std::io::Write;
            if let Some(o) = v.as_object_mut() {
                o.insert("t".to_owned(), now_ms().into());
            }
            // The log is a convenience for people; a full disk must not stop the run.
            writeln!(f, "{v}").ok();
        }
        // The UI may be gone (a plain run, a closed terminal).
        self.events.send(e).ok();
    }

    fn model_sem(&self, model: &str) -> Arc<Semaphore> {
        let limit = self.cfg.model_limit(model);
        let mut m = self
            .model_slots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Arc::clone(
            m.entry(model.to_owned())
                .or_insert_with(|| Arc::new(Semaphore::new(limit))),
        )
    }

    /// Runs `cells`, skipping those with a result in `cached` (an `Error` is run again).
    pub async fn run(
        self: Arc<Self>,
        cells: Vec<Cell>,
        cached: BTreeMap<String, CellResult>,
    ) -> RunSummary {
        let cached: BTreeMap<String, CellResult> = cached
            .into_iter()
            .filter(|(_, r)| r.verdict != Verdict::Error)
            .collect();
        let shown: Vec<CellResult> = cells
            .iter()
            .filter_map(|c| cached.get(&c.id()).cloned())
            .collect();
        self.emit(Event::RunStarted {
            name: self.cfg.name.clone(),
            agent: self.agent.name().to_owned(),
            out: self.store.root.display().to_string(),
            cells: cells.clone(),
            cached: shown.clone(),
        });
        let mut summary = RunSummary {
            total: cells.len(),
            ..RunSummary::default()
        };
        let mut spent: f64 = shown.iter().map(|r| r.cost_usd).sum();
        for r in &shown {
            tally(&mut summary, r);
        }
        let mut pending: VecDeque<Cell> = cells
            .into_iter()
            .filter(|c| !cached.contains_key(&c.id()))
            .collect();
        let mut running: JoinSet<CellEnd> = JoinSet::new();
        let mut tasks_in_flight: HashMap<String, usize> = HashMap::new();
        let max_cells = self.cfg.concurrency.cells;
        let max_tasks = self.cfg.concurrency.tasks.unwrap_or(usize::MAX);

        loop {
            let over_budget = self.cfg.limits.budget_usd.is_some_and(|b| spent >= b);
            if over_budget && !summary.budget_stop {
                summary.budget_stop = true;
                self.emit(Event::Note {
                    text: format!(
                        "budget of ${:.2} reached: no new cell starts",
                        self.cfg.limits.budget_usd.unwrap_or(0.0)
                    ),
                });
            }
            let may_start = !self.cancel.is_cancelled()
                && !over_budget
                && !self.control.paused.load(Ordering::SeqCst);
            while may_start && running.len() < max_cells {
                let pos = pending.iter().position(|c| {
                    tasks_in_flight.contains_key(&c.task) || tasks_in_flight.len() < max_tasks
                });
                let Some(cell) = pos.and_then(|i| pending.remove(i)) else {
                    break;
                };
                *tasks_in_flight.entry(cell.task.clone()).or_insert(0) += 1;
                let me = Arc::clone(&self);
                running.spawn(async move {
                    let id = cell.id();
                    let task = cell.task.clone();
                    let result = me.run_cell(cell).await;
                    CellEnd { id, task, result }
                });
            }
            if running.is_empty()
                && (pending.is_empty() || self.cancel.is_cancelled() || over_budget)
            {
                break;
            }
            let wake = self.control.wake.notified();
            tokio::pin!(wake);
            tokio::select! {
                Some(joined) = running.join_next(), if !running.is_empty() => {
                    if let Ok(end) = joined {
                        if let Some(n) = tasks_in_flight.get_mut(&end.task) {
                            *n -= 1;
                            if *n == 0 {
                                tasks_in_flight.remove(&end.task);
                            }
                        }
                        match end.result {
                            Some(r) => {
                                spent += r.cost_usd;
                                tally(&mut summary, &r);
                            }
                            None => {
                                summary.stopped += 1;
                                self.emit(Event::CellStopped { id: end.id });
                            }
                        }
                    }
                }
                () = &mut wake => {}
                () = self.cancel.cancelled(), if !summary.cancelled => {
                    summary.cancelled = true;
                    self.emit(Event::Note { text: "cancelling: stopping the sessions".to_owned() });
                }
            }
        }
        for c in pending {
            summary.stopped += 1;
            self.emit(Event::CellStopped { id: c.id() });
        }
        summary.cancelled = self.cancel.is_cancelled();
        summary.cost_usd = spent;
        self.emit(Event::RunFinished {
            cancelled: summary.cancelled,
            budget_stop: summary.budget_stop,
        });
        summary
    }

    /// One cell, with its retries. `None` when it was cancelled.
    async fn run_cell(&self, cell: Cell) -> Option<CellResult> {
        let id = cell.id();
        let started_ms = now_ms();
        let started = Instant::now();
        let mut attempt = 1;
        let result = loop {
            if self.cancel.is_cancelled() {
                return None;
            }
            match self.attempt(&cell, attempt).await {
                Ok(Some(mut r)) => {
                    r.attempts = attempt;
                    break r;
                }
                Ok(None) => return None,
                Err(e) => {
                    let msg = format!("{e:#}");
                    if self.cancel.is_cancelled() {
                        return None;
                    }
                    if attempt > self.cfg.limits.retries {
                        break CellResult {
                            id: id.clone(),
                            cell: cell.clone(),
                            verdict: Verdict::Error,
                            timed_out: false,
                            row: None,
                            error: Some(msg),
                            stages: vec![],
                            cost_usd: 0.0,
                            started_ms,
                            wall_seconds: 0.0,
                            attempts: attempt,
                        };
                    }
                    self.emit(Event::Retry {
                        id: id.clone(),
                        attempt,
                        error: msg,
                    });
                    tokio::select! {
                        () = tokio::time::sleep(Duration::from_secs(u64::from(attempt) * 2)) => {}
                        () = self.cancel.cancelled() => return None,
                    }
                    attempt += 1;
                }
            }
        };
        let mut result = result;
        result.started_ms = started_ms;
        result.wall_seconds = started.elapsed().as_secs_f64();
        if let Err(e) = self.store.save_result(&result) {
            self.emit(Event::Note {
                text: format!("cannot write the result of {id}: {e:#}"),
            });
        }
        let keep = match self.cfg.limits.keep_workdirs {
            Keep::All => true,
            Keep::Failed => result.verdict != Verdict::Pass,
            Keep::None => false,
        };
        if !keep {
            tokio::fs::remove_dir_all(self.run_dir(&id)).await.ok();
        }
        self.emit(Event::CellFinished {
            id,
            result: Box::new(result.clone()),
        });
        Some(result)
    }

    fn run_dir(&self, id: &str) -> PathBuf {
        self.cfg.work_dir().join(id)
    }

    /// One attempt at a cell. `Err` is an infrastructure failure (worth a retry); `Ok(None)`
    /// is a cancel.
    async fn attempt(&self, cell: &Cell, attempt: u32) -> Result<Option<CellResult>> {
        let id = cell.id();
        let method = self.methods.get(&cell.method).context("unknown method")?;
        let task = self.tasks.get(&cell.task).context("unknown task")?;
        let spec = &method.spec;
        let dir = self.run_dir(&id);
        let started = Instant::now();
        self.emit(Event::CellStarted { id: id.clone() });

        {
            let _p = tokio::select! {
                p = self.prepare_sem.acquire() => p?,
                () = self.cancel.cancelled() => return Ok(None),
            };
            self.ws
                .prepare(task, &dir, &self.cancel)
                .await
                .with_context(|| format!("preparing {}", task.id))?;
        }
        if self.cancel.is_cancelled() {
            return Ok(None);
        }

        let mut cx = CellRun {
            cell,
            attempt,
            dir: dir.clone(),
            stages: Vec::new(),
            timed_out: false,
            author_failed: false,
        };
        let deadline = Duration::from_secs(self.cfg.limits.cell_timeout_secs);

        for stage in &spec.pipeline.stages {
            if started.elapsed() >= deadline {
                cx.timed_out = true;
                break;
            }
            let out = self
                .session(&mut cx, method, stage, 1, started, deadline)
                .await?;
            let Some(out) = out else { return Ok(None) };
            if stage == "author" {
                let produced = dir.join("ticket-out.md");
                if produced.exists() && out.status != AgentStatus::TimedOut {
                    let ticket = dir.join("tickets").join(format!("{}.md", task.id));
                    let raw = dir.join("tickets").join(format!("{}.raw.md", task.id));
                    tokio::fs::copy(&ticket, &raw).await.ok();
                    tokio::fs::copy(&produced, &ticket).await?;
                } else {
                    cx.author_failed = true;
                    self.emit(Event::Log {
                        id: id.clone(),
                        line: "the author wrote no ticket: the cell fails".to_owned(),
                    });
                    break;
                }
            }
        }

        let mut review_rounds = None;
        if let Some(policy) = spec
            .review
            .as_ref()
            .filter(|_| !cx.author_failed && !cx.timed_out)
        {
            let mut round = 1;
            loop {
                let out = self
                    .session(&mut cx, method, &policy.reviewer, round, started, deadline)
                    .await?;
                let Some(out) = out else { return Ok(None) };
                if cx.timed_out {
                    break;
                }
                match parse_verdict(&out.text) {
                    Some(true) => {
                        review_rounds = Some(round);
                        break;
                    }
                    verdict => {
                        if verdict.is_none() {
                            self.emit(Event::Log {
                                id: id.clone(),
                                line: "the reviewer gave no VERDICT line: counted as INVALID"
                                    .to_owned(),
                            });
                        }
                        if round >= policy.max_rounds {
                            review_rounds = Some(policy.max_rounds + 1);
                            break;
                        }
                        let fixer = spec.fixer_role().to_owned();
                        let fixed = self
                            .session(&mut cx, method, &fixer, round + 1, started, deadline)
                            .await?;
                        if fixed.is_none() {
                            return Ok(None);
                        }
                        if cx.timed_out {
                            break;
                        }
                        round += 1;
                    }
                }
            }
        }

        // The hidden tests.
        let score = if cx.author_failed {
            Score {
                pass: false,
                tail: "no ticket".to_owned(),
                metrics: Default::default(),
            }
        } else {
            self.emit(Event::Log {
                id: id.clone(),
                line: "scoring".to_owned(),
            });
            let _s = tokio::select! {
                s = self.score_sem.acquire() => s?,
                () = self.cancel.cancelled() => return Ok(None),
            };
            self.ws
                .score(task, &dir, &self.cancel)
                .await
                .with_context(|| format!("scoring {}", task.id))?
        };
        if self.cancel.is_cancelled() {
            return Ok(None);
        }

        let basis = self.cfg.scoring.token_basis;
        let is_review = |s: &&StageRecord| {
            s.role
                == spec
                    .review
                    .as_ref()
                    .map_or("reviewer", |r| r.reviewer.as_str())
        };
        let work: Vec<&StageRecord> = cx.stages.iter().filter(|s| !is_review(s)).collect();
        let rev: Vec<&StageRecord> = cx.stages.iter().filter(is_review).collect();
        let comments = dir.join("tickets").join(format!("{}.comments.md", task.id));
        let mut row = RunRow {
            task: task.id.clone(),
            tier: task.tier,
            lang: task.lang.clone(),
            method: cell.method.clone(),
            run: cell.run,
            model: cell.model.clone(),
            pass: score.pass,
            tokens: work.iter().map(|s| s.usage.tokens(basis)).sum::<u64>() as f64,
            tool_calls: work.iter().map(|s| f64::from(s.tool_calls)).sum(),
            seconds: work.iter().map(|s| s.seconds).sum(),
            review_rounds,
            review_tokens: rev.iter().map(|s| s.usage.tokens(basis)).sum::<u64>() as f64,
            comment_words: count_words(&comments).await,
            out_of_scope_files: score.metrics.out_of_scope_files.clone(),
            files_changed: score.metrics.files_changed,
            lines: score.metrics.lines,
            tests_touched: u32::try_from(score.metrics.test_files_touched.len())
                .unwrap_or(u32::MAX),
            cost_usd: cx.stages.iter().map(|s| s.cost_usd).sum(),
            hidden_tail: text::clip(&score.tail, 300),
        };
        row.apply_scope(&self.tasks.values().cloned().collect::<Vec<_>>());
        let cost = row.cost_usd;
        Ok(Some(CellResult {
            id,
            cell: cell.clone(),
            verdict: if score.pass {
                Verdict::Pass
            } else {
                Verdict::Fail
            },
            timed_out: cx.timed_out,
            row: Some(row),
            error: None,
            stages: cx.stages,
            cost_usd: cost,
            started_ms: now_ms(),
            wall_seconds: started.elapsed().as_secs_f64(),
            attempts: attempt,
        }))
    }

    /// One agent session of `role`. `None` when cancelled. A timeout is recorded in `cx` and the
    /// stage is kept: what the agent did before the time ran out is scored.
    async fn session(
        &self,
        cx: &mut CellRun<'_>,
        method: &LoadedMethod,
        role: &str,
        round: u32,
        started: Instant,
        deadline: Duration,
    ) -> Result<Option<AgentOutcome>> {
        let cell = cx.cell;
        let id = cell.id();
        let spec = &method.spec;
        let role_spec = spec
            .roles
            .get(role)
            .with_context(|| format!("no role {role}"))?;
        let model = role_spec
            .model
            .clone()
            .unwrap_or_else(|| cell.model.clone());
        let remaining = deadline.saturating_sub(started.elapsed());
        let timeout = role_spec
            .timeout_secs
            .map_or(remaining, |t| Duration::from_secs(t).min(remaining));

        let rendered =
            crate::prompt::render_role(method, &cell.task, cell.run, role, round, &cx.dir, &model)?;
        crate::isolation::check(&self.cfg, &rendered.add_dirs)?;
        let req = AgentRequest {
            cell_id: id.clone(),
            role: role.to_owned(),
            round,
            attempt: cx.attempt,
            model: model.clone(),
            prompt: rendered.prompt,
            system_append: rendered.system,
            cwd: cx.dir.join("repo"),
            add_dirs: rendered.add_dirs,
            max_turns: role_spec.max_turns,
            max_budget_usd: role_spec.max_budget_usd,
            allowed_tools: role_spec.allowed_tools.clone(),
            disallowed_tools: {
                let mut d = role_spec.disallowed_tools.clone();
                d.extend(crate::isolation::deny_rules(&self.cfg));
                d
            },
            permission_mode: role_spec
                .permission_mode
                .clone()
                .unwrap_or_else(|| self.cfg.claude.permission_mode.clone()),
            effort: role_spec.effort.clone(),
            timeout,
            log_path: self.store.log_path(&id, role, round),
            env: BTreeMap::new(),
        };

        self.emit(Event::Stage {
            id: id.clone(),
            role: role.to_owned(),
            round,
            model: model.clone(),
        });
        let sem = self.model_sem(&model);
        let _permit = tokio::select! {
            p = sem.acquire() => p?,
            () = self.cancel.cancelled() => return Ok(None),
        };
        // Progress and log lines of the session go to events, tokens counted for the whole cell.
        let (tx, mut rx) = mpsc::unbounded_channel::<Signal>();
        let io = AgentIo {
            cancel: self.cancel.clone(),
            signals: tx,
        };
        let base_tokens: u64 = cx
            .stages
            .iter()
            .map(|s| s.usage.tokens(self.cfg.scoring.token_basis))
            .sum();
        let base_cost: f64 = cx.stages.iter().map(|s| s.cost_usd).sum();
        let base_tools: u32 = cx.stages.iter().map(|s| s.tool_calls).sum();
        let events = self.events.clone();
        let basis = self.cfg.scoring.token_basis;
        let eid = id.clone();
        let forward = tokio::spawn(async move {
            while let Some(s) = rx.recv().await {
                let e = match s {
                    Signal::Log(line) => Event::Log {
                        id: eid.clone(),
                        line,
                    },
                    Signal::Progress {
                        usage,
                        cost_usd,
                        tool_calls,
                    } => Event::Progress {
                        id: eid.clone(),
                        tokens: base_tokens + usage.tokens(basis),
                        cost_usd: base_cost + cost_usd,
                        tool_calls: base_tools + tool_calls,
                    },
                };
                events.send(e).ok();
            }
        });
        let repo = req.cwd.clone();
        let before = crate::loopless::util::tree_id(&repo)
            .ok()
            .zip(crate::loopless::util::git(&repo, &["rev-parse", "HEAD"]).ok());
        let outcome = self.agent.run(&req, &io).await;
        drop(io);
        forward.await.ok();
        let out = outcome.with_context(|| format!("{role} session of {id}"))?;
        self.write_session_report(&req, &out, cell, &repo, before);
        cx.stages.push(StageRecord {
            role: role.to_owned(),
            round,
            model,
            status: out.status,
            usage: out.usage,
            cost_usd: out.cost_usd,
            turns: out.turns,
            tool_calls: out.tool_calls,
            seconds: out.seconds,
            session_id: out.session_id.clone(),
            detail: out.detail.clone(),
        });
        match out.status {
            AgentStatus::Cancelled => Ok(None),
            AgentStatus::TimedOut => {
                cx.timed_out = true;
                self.emit(Event::Log {
                    id,
                    line: format!("{role} timed out"),
                });
                Ok(Some(out))
            }
            AgentStatus::Failed => {
                self.emit(Event::Log {
                    id,
                    line: format!(
                        "{role} failed: {}",
                        out.detail.as_deref().unwrap_or("error")
                    ),
                });
                Ok(Some(out))
            }
            AgentStatus::Ok => Ok(Some(out)),
        }
    }
}

impl Engine {
    /// The session as a `loopless.session/0` report in `sessions/` of the cell: what the bench
    /// derives its numbers from (`loopless::consume`). A report that cannot be made or breaks
    /// the contract is logged and left out; it never fails the cell.
    fn write_session_report(
        &self,
        req: &AgentRequest,
        out: &AgentOutcome,
        cell: &Cell,
        repo: &std::path::Path,
        before: Option<(String, String)>,
    ) {
        use crate::loopless::{schema, stage, util};
        // A workspace that is not a git repository (the mock agent's) has no tree to read: the
        // empty tree stands in, and the report carries the warning `no_git`.
        let no_git = before.is_none();
        let empty = "4b825dc642cb6eb9a060e54bf8d3f1a2d68db1b0".to_owned();
        let (tree_start, head) = before.unwrap_or((empty.clone(), "0".repeat(40)));
        let tree_end = if no_git {
            empty
        } else if let Ok(t) = util::tree_id(repo) {
            t
        } else {
            return;
        };
        let commits: u64 = util::git(repo, &["rev-list", "--count", &format!("{head}..HEAD")])
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let at_start: u64 = util::git(repo, &["rev-list", "--count", &head])
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(1);
        let (mut files, mut ins, mut del) = (0, 0, 0);
        if tree_end != tree_start
            && let Ok(ns) = util::git(repo, &["diff", "--numstat", &tree_start, &tree_end])
        {
            for l in ns.lines() {
                let mut p = l.split('\t');
                files += 1;
                ins += p.next().and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
                del += p.next().and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
            }
        }
        let report = stage::session_report(&stage::StageInput {
            req,
            outcome: out,
            agent_name: self.agent.name(),
            task: &cell.task,
            base_sha: &head,
            commits_at_start: at_start,
            tree_start: &tree_start,
            tree_end: &tree_end,
            commits,
            files,
            insertions: ins,
            deletions: del,
            no_git,
        });
        let problems =
            schema::check_as("session", &report).unwrap_or_else(|e| vec![format!("{e:#}")]);
        if !problems.is_empty() {
            self.emit(Event::Log {
                id: cell.id(),
                line: format!("session report left out: {}", problems.join("; ")),
            });
            return;
        }
        let dir = self.store.cell_dir(&cell.id()).join("sessions");
        let name = format!("{}-{}.json", req.role, req.round);
        if std::fs::create_dir_all(&dir).is_ok()
            && let Ok(text) = serde_json::to_string_pretty(&report)
        {
            drop(std::fs::write(dir.join(name), text + "\n"));
        }
    }
}

struct CellRun<'a> {
    cell: &'a Cell,
    attempt: u32,
    dir: PathBuf,
    stages: Vec<StageRecord>,
    timed_out: bool,
    author_failed: bool,
}

fn tally(s: &mut RunSummary, r: &CellResult) {
    match r.verdict {
        Verdict::Pass => s.pass += 1,
        Verdict::Fail => s.fail += 1,
        Verdict::Error => s.error += 1,
    }
}

/// `Some(true)` for `VERDICT: VALID`, `Some(false)` for `INVALID`, the last such line wins.
pub fn parse_verdict(text: &str) -> Option<bool> {
    text.lines().rev().find_map(|l| {
        let l = l.trim().trim_matches('*').to_uppercase();
        let v = l
            .strip_prefix("VERDICT:")?
            .trim()
            .trim_matches('*')
            .trim()
            .to_owned();
        match v.as_str() {
            "VALID" => Some(true),
            "INVALID" => Some(false),
            _ => None,
        }
    })
}

/// Words of a comments file, without its first line (the title), as `report.py` counts.
async fn count_words(path: &std::path::Path) -> f64 {
    match tokio::fs::read_to_string(path).await {
        Ok(t) => t
            .split_once('\n')
            .map_or(0, |(_, rest)| rest.split_whitespace().count()) as f64,
        Err(_) => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdict_parsing() {
        assert_eq!(parse_verdict("x\nVERDICT: VALID\nBLOCKING: 0"), Some(true));
        assert_eq!(parse_verdict("VERDICT: INVALID\nBLOCKING: 2"), Some(false));
        assert_eq!(parse_verdict("**VERDICT: invalid**"), Some(false));
        assert_eq!(
            parse_verdict("VERDICT: INVALID\nlater\nVERDICT: VALID"),
            Some(true)
        );
        assert_eq!(parse_verdict("looks fine"), None);
    }
}
