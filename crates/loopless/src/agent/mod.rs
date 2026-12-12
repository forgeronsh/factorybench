//! The adapter trait: how the runner drives an agent.
//!
//! One adapter per agent tool. The runner builds an `AgentRequest` (what to run, with which
//! limits) and gets an `AgentOutcome` (what happened, what it cost). Today there is the
//! deterministic `mock`, `claude` (headless `claude -p`) and `cloud` (a Claude Code cloud
//! session). Adding another agent (Codex, a custom script) is one more implementation of
//! `Agent`: see docs/adapters.md.

pub mod claude;
pub mod cloud;
pub mod mock;
pub mod proc;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

use crate::config::TokenBasis;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_creation: u64,
    pub cache_read: u64,
}

impl Usage {
    pub fn tokens(&self, basis: TokenBasis) -> u64 {
        match basis {
            TokenBasis::Billable => self.input + self.output + self.cache_creation,
            TokenBasis::All => self.input + self.output + self.cache_creation + self.cache_read,
            TokenBasis::Output => self.output,
        }
    }

    pub fn add(&mut self, o: &Usage) {
        self.input += o.input;
        self.output += o.output;
        self.cache_creation += o.cache_creation;
        self.cache_read += o.cache_read;
    }
}

/// What the runner asks of an agent for one stage of a cell.
#[derive(Debug, Clone)]
pub struct AgentRequest {
    pub cell_id: String,
    pub role: String,
    /// Review round or fix round of this session, 1 for the first.
    pub round: u32,
    /// Attempt at the cell, 1 for the first: a retry after an infrastructure failure.
    pub attempt: u32,
    pub model: String,
    pub prompt: String,
    /// Text appended to the system prompt: the instruction files of the role.
    pub system_append: Option<String>,
    /// Where the agent works: the repository of the cell.
    pub cwd: PathBuf,
    pub add_dirs: Vec<PathBuf>,
    pub max_turns: Option<u32>,
    pub max_budget_usd: Option<f64>,
    pub allowed_tools: Vec<String>,
    pub disallowed_tools: Vec<String>,
    pub permission_mode: String,
    pub effort: Option<String>,
    pub timeout: Duration,
    /// Raw output of the session is kept here.
    pub log_path: PathBuf,
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    /// The session ended on its own and reported success.
    Ok,
    /// It ended on its own and reported a failure: an error, the turn limit, the budget.
    Failed,
    TimedOut,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentOutcome {
    pub status: AgentStatus,
    /// The final answer of the agent.
    pub text: String,
    pub usage: Usage,
    pub cost_usd: f64,
    pub turns: u32,
    pub tool_calls: u32,
    /// Seconds of the session. A mock reports simulated seconds.
    pub seconds: f64,
    pub session_id: Option<String>,
    /// Why a `Failed` session failed, as the agent said it (`error_max_turns`).
    pub detail: Option<String>,
}

/// What a running session reports on the way.
#[derive(Debug, Clone)]
pub enum Signal {
    Log(String),
    Progress {
        usage: Usage,
        cost_usd: f64,
        tool_calls: u32,
    },
}

/// The ways out of a session: a cancel token, and a sink for log lines and progress.
#[derive(Clone)]
pub struct AgentIo {
    pub cancel: CancellationToken,
    pub signals: UnboundedSender<Signal>,
}

impl AgentIo {
    pub fn log(&self, line: impl Into<String>) {
        // The receiver is gone only when the run is over.
        self.signals.send(Signal::Log(line.into())).ok();
    }

    pub fn progress(&self, usage: Usage, cost_usd: f64, tool_calls: u32) {
        self.signals
            .send(Signal::Progress {
                usage,
                cost_usd,
                tool_calls,
            })
            .ok();
    }
}

#[async_trait]
pub trait Agent: Send + Sync {
    fn name(&self) -> &str;

    /// Runs one session. `Err` is for a failure of the infrastructure (the program is not
    /// there, its output makes no sense): the runner may retry it. A session that the agent
    /// failed is `Ok` with `AgentStatus::Failed`.
    async fn run(&self, req: &AgentRequest, io: &AgentIo) -> Result<AgentOutcome>;

    /// The command a session would run, for `fb plan` and logs. `None` when there is none.
    fn describe(&self, _req: &AgentRequest) -> Option<Vec<String>> {
        None
    }
}
