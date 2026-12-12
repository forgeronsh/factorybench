//! Events of a run, and the state they build. The engine sends events; the terminal UI, the
//! plain log and the JSON stream all read the same events and the same `RunView`.

use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::matrix::Cell;
use crate::store::{CellResult, Verdict};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    RunStarted {
        name: String,
        agent: String,
        out: String,
        cells: Vec<Cell>,
        cached: Vec<CellResult>,
    },
    CellStarted {
        id: String,
    },
    Stage {
        id: String,
        role: String,
        round: u32,
        model: String,
    },
    Log {
        id: String,
        line: String,
    },
    Progress {
        id: String,
        tokens: u64,
        cost_usd: f64,
        tool_calls: u32,
    },
    Retry {
        id: String,
        attempt: u32,
        error: String,
    },
    CellFinished {
        id: String,
        result: Box<CellResult>,
    },
    /// A cell stopped before a result: cancelled, or left unstarted. It runs again on resume.
    CellStopped {
        id: String,
    },
    Note {
        text: String,
    },
    Paused {
        paused: bool,
    },
    RunFinished {
        cancelled: bool,
        budget_stop: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Queued,
    Preparing,
    Running,
    Scoring,
    Pass,
    Fail,
    Error,
    Stopped,
}

impl Status {
    pub fn is_done(self) -> bool {
        matches!(self, Status::Pass | Status::Fail | Status::Error)
    }

    pub fn is_active(self) -> bool {
        matches!(self, Status::Preparing | Status::Running | Status::Scoring)
    }
}

#[derive(Debug, Clone)]
pub struct CellView {
    pub cell: Cell,
    pub id: String,
    pub status: Status,
    pub stage: String,
    pub model: String,
    /// Millis since the run started when the cell started.
    pub started_at_ms: Option<u64>,
    pub ended_at_ms: Option<u64>,
    pub tokens: u64,
    pub cost_usd: f64,
    pub tool_calls: u32,
    pub timed_out: bool,
    pub cached: bool,
    pub attempts: u32,
    pub error: Option<String>,
    pub logs: VecDeque<String>,
    pub result: Option<CellResult>,
}

const LOG_KEEP: usize = 1000;

impl CellView {
    fn new(cell: Cell) -> Self {
        let model = cell.model.clone();
        Self {
            id: cell.id(),
            cell,
            status: Status::Queued,
            stage: String::new(),
            model,
            started_at_ms: None,
            ended_at_ms: None,
            tokens: 0,
            cost_usd: 0.0,
            tool_calls: 0,
            timed_out: false,
            cached: false,
            attempts: 1,
            error: None,
            logs: VecDeque::new(),
            result: None,
        }
    }

    pub fn elapsed_ms(&self, now_ms: u64) -> u64 {
        match (self.started_at_ms, self.ended_at_ms) {
            (Some(s), Some(e)) => e.saturating_sub(s),
            (Some(s), None) => now_ms.saturating_sub(s),
            _ => 0,
        }
    }

    fn push_log(&mut self, line: String) {
        if self.logs.len() >= LOG_KEEP {
            self.logs.pop_front();
        }
        self.logs.push_back(line);
    }
}

/// Everything a screen shows, built from events only.
#[derive(Debug, Clone, Default)]
pub struct RunView {
    pub name: String,
    pub agent: String,
    pub out: String,
    pub cells: Vec<CellView>,
    pub index: BTreeMap<String, usize>,
    pub notes: VecDeque<String>,
    pub paused: bool,
    pub cancelling: bool,
    pub finished: bool,
    pub budget_stop: bool,
    /// Millis since the run started: the UI sets it from its clock before drawing.
    pub now_ms: u64,
    /// Cells finished during this session (not read from a previous one): the basis of the ETA.
    pub finished_now: u32,
    pub busy_ms_finished_now: u64,
}

impl RunView {
    pub fn apply(&mut self, e: &Event) {
        match e {
            Event::RunStarted {
                name,
                agent,
                out,
                cells,
                cached,
            } => {
                self.name.clone_from(name);
                self.agent.clone_from(agent);
                self.out.clone_from(out);
                self.cells = cells.iter().cloned().map(CellView::new).collect();
                self.index = self
                    .cells
                    .iter()
                    .enumerate()
                    .map(|(i, c)| (c.id.clone(), i))
                    .collect();
                for r in cached {
                    if let Some(c) = self.get(&r.id) {
                        Self::finish(c, r, true);
                    }
                }
            }
            Event::CellStarted { id } => {
                let now = self.now_ms;
                if let Some(c) = self.get(id) {
                    c.status = Status::Preparing;
                    c.started_at_ms.get_or_insert(now);
                    c.stage = "prepare".to_owned();
                }
            }
            Event::Stage {
                id,
                role,
                round,
                model,
            } => {
                if let Some(c) = self.get(id) {
                    c.status = Status::Running;
                    c.stage = if *round > 1 {
                        format!("{role} r{round}")
                    } else {
                        role.clone()
                    };
                    c.model.clone_from(model);
                    let line = format!("── {} ({}) ──", c.stage, model);
                    c.push_log(line);
                }
            }
            Event::Log { id, line } => {
                if let Some(c) = self.get(id) {
                    if line == "scoring" {
                        c.status = Status::Scoring;
                        c.stage = "score".to_owned();
                    }
                    c.push_log(line.clone());
                }
            }
            Event::Progress {
                id,
                tokens,
                cost_usd,
                tool_calls,
            } => {
                if let Some(c) = self.get(id) {
                    c.tokens = *tokens;
                    c.cost_usd = *cost_usd;
                    c.tool_calls = *tool_calls;
                }
            }
            Event::Retry { id, attempt, error } => {
                if let Some(c) = self.get(id) {
                    c.attempts = *attempt + 1;
                    c.push_log(format!("retry {attempt}: {error}"));
                    c.tokens = 0;
                    c.cost_usd = 0.0;
                }
            }
            Event::CellFinished { id, result } => {
                let now = self.now_ms;
                if let Some(c) = self.get(id) {
                    c.ended_at_ms = Some(now);
                    Self::finish(c, result, false);
                    let busy = c.elapsed_ms(now);
                    self.finished_now += 1;
                    self.busy_ms_finished_now += busy;
                }
            }
            Event::CellStopped { id } => {
                let now = self.now_ms;
                if let Some(c) = self.get(id) {
                    c.status = Status::Stopped;
                    c.ended_at_ms = Some(now);
                }
            }
            Event::Note { text } => {
                if self.notes.len() >= 50 {
                    self.notes.pop_front();
                }
                self.notes.push_back(text.clone());
            }
            Event::Paused { paused } => self.paused = *paused,
            Event::RunFinished { budget_stop, .. } => {
                self.finished = true;
                self.budget_stop = *budget_stop;
            }
        }
    }

    fn get(&mut self, id: &str) -> Option<&mut CellView> {
        let i = *self.index.get(id)?;
        self.cells.get_mut(i)
    }

    fn finish(c: &mut CellView, r: &CellResult, cached: bool) {
        c.status = match r.verdict {
            Verdict::Pass => Status::Pass,
            Verdict::Fail => Status::Fail,
            Verdict::Error => Status::Error,
        };
        c.cached = cached;
        c.timed_out = r.timed_out;
        c.cost_usd = r.cost_usd;
        c.error.clone_from(&r.error);
        c.attempts = r.attempts;
        if let Some(row) = &r.row {
            c.tokens = (row.tokens + row.review_tokens) as u64;
            c.tool_calls = row.tool_calls as u32;
        }
        c.stage = if r.timed_out {
            "timeout".to_owned()
        } else {
            String::new()
        };
        if cached {
            c.ended_at_ms = Some(0);
            c.started_at_ms = Some(0);
        }
        c.result = Some(r.clone());
    }

    pub fn count(&self, f: impl Fn(Status) -> bool) -> usize {
        self.cells.iter().filter(|c| f(c.status)).count()
    }

    pub fn done(&self) -> usize {
        self.count(Status::is_done)
    }

    pub fn running(&self) -> usize {
        self.count(Status::is_active)
    }

    pub fn total_cost(&self) -> f64 {
        self.cells.iter().fold(0.0, |s, c| s + c.cost_usd)
    }

    pub fn total_tokens(&self) -> u64 {
        self.cells.iter().map(|c| c.tokens).sum()
    }

    /// Time left, from the average wall time of the cells finished in this session and the
    /// parallelism seen: `None` until one has finished.
    pub fn eta_ms(&self, parallel: usize) -> Option<u64> {
        if self.finished_now == 0 {
            return None;
        }
        let left = self
            .cells
            .iter()
            .filter(|c| !c.status.is_done() && c.status != Status::Stopped)
            .count() as u64;
        let avg = self.busy_ms_finished_now / u64::from(self.finished_now);
        Some(left * avg / parallel.max(1) as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::CellResult;

    fn cell(t: &str) -> Cell {
        Cell {
            task: t.into(),
            method: "raw".into(),
            model: "sonnet".into(),
            run: 1,
        }
    }

    fn done(c: &Cell, v: Verdict) -> CellResult {
        CellResult {
            id: c.id(),
            cell: c.clone(),
            verdict: v,
            timed_out: false,
            row: None,
            error: None,
            stages: vec![],
            cost_usd: 1.5,
            started_ms: 0,
            wall_seconds: 3.0,
            attempts: 1,
        }
    }

    #[test]
    fn follows_a_cell_from_queue_to_result() {
        let (a, b) = (cell("a"), cell("b"));
        let mut v = RunView::default();
        v.apply(&Event::RunStarted {
            name: "n".into(),
            agent: "mock".into(),
            out: "o".into(),
            cells: vec![a.clone(), b.clone()],
            cached: vec![done(&b, Verdict::Pass)],
        });
        assert_eq!(v.cells[0].status, Status::Queued);
        assert_eq!(v.cells[1].status, Status::Pass);
        assert!(v.cells[1].cached);
        v.now_ms = 1000;
        v.apply(&Event::CellStarted { id: a.id() });
        v.apply(&Event::Stage {
            id: a.id(),
            role: "coder".into(),
            round: 1,
            model: "sonnet".into(),
        });
        v.apply(&Event::Progress {
            id: a.id(),
            tokens: 5000,
            cost_usd: 0.2,
            tool_calls: 4,
        });
        assert_eq!(v.running(), 1);
        assert_eq!(v.cells[0].stage, "coder");
        v.now_ms = 4000;
        v.apply(&Event::CellFinished {
            id: a.id(),
            result: Box::new(done(&a, Verdict::Fail)),
        });
        assert_eq!(v.cells[0].status, Status::Fail);
        assert_eq!(v.cells[0].elapsed_ms(9999), 3000);
        assert_eq!(v.done(), 2);
        assert!((v.total_cost() - 3.0).abs() < 1e-9);
        assert_eq!(v.eta_ms(2), Some(0));
    }

    #[test]
    fn eta_uses_this_sessions_average() {
        let cells: Vec<Cell> = (0..5).map(|i| cell(&format!("t{i}"))).collect();
        let mut v = RunView::default();
        v.apply(&Event::RunStarted {
            name: "n".into(),
            agent: "m".into(),
            out: "o".into(),
            cells: cells.clone(),
            cached: vec![],
        });
        v.now_ms = 0;
        v.apply(&Event::CellStarted { id: cells[0].id() });
        v.now_ms = 10_000;
        v.apply(&Event::CellFinished {
            id: cells[0].id(),
            result: Box::new(done(&cells[0], Verdict::Pass)),
        });
        // 4 left, 10 s each, 2 at once
        assert_eq!(v.eta_ms(2), Some(20_000));
    }

    #[test]
    fn logs_are_bounded() {
        let c = cell("a");
        let mut v = RunView::default();
        v.apply(&Event::RunStarted {
            name: "n".into(),
            agent: "m".into(),
            out: "o".into(),
            cells: vec![c.clone()],
            cached: vec![],
        });
        for i in 0..1500 {
            v.apply(&Event::Log {
                id: c.id(),
                line: format!("l{i}"),
            });
        }
        assert_eq!(v.cells[0].logs.len(), 1000);
        assert_eq!(v.cells[0].logs.back().map(String::as_str), Some("l1499"));
    }
}
