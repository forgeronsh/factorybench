//! Puts a run together from a config: the methods, the tasks, the agent, the workspace, the
//! store, and what an earlier part of the same run already finished.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

use crate::agent::Agent;
use crate::agent::claude::ClaudeAgent;
use crate::agent::cloud::CloudAgent;
use crate::agent::mock::MockAgent;
use crate::cli::{env_lookup, load_methods};
use crate::config::{AgentKind, Config};
use crate::engine::{Control, Engine, LoadedMethod, RunSummary};
use crate::events::Event;
use crate::matrix::{self, Cell, Filter, Task};
use crate::store::{CellResult, Manifest, Store, now_ms};
use crate::workspace::{BenchWorkspace, MockWorkspace, Workspace};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// A new output directory: refuses one that already holds a run.
    Fresh,
    /// Continues the run of the output directory, skipping the cells that are done.
    Resume,
    /// As `Resume`, even if a method changed since the first part (the results are then
    /// not comparable: you were warned).
    Force,
}

pub struct Prepared {
    pub cfg: Arc<Config>,
    pub methods: BTreeMap<String, Arc<LoadedMethod>>,
    pub tasks: Vec<Task>,
    pub cells: Vec<Cell>,
    pub store: Store,
    pub cached: BTreeMap<String, CellResult>,
    pub warnings: Vec<String>,
}

pub fn build(cfg: Config, mode: Mode) -> Result<Prepared> {
    let specs = load_methods(&cfg)?;
    let mut methods = BTreeMap::new();
    let mut warnings = Vec::new();
    for s in specs {
        let name = s.name.clone();
        let (m, notes) = LoadedMethod::load(s, &env_lookup, cfg.agent == AgentKind::Mock)
            .with_context(|| format!("method {name}"))?;
        warnings.extend(notes.into_iter().map(|n| {
            format!(
                "{name}: {} (the mock agent reads no instruction file)",
                crate::text::clip(&n, 160)
            )
        }));
        methods.insert(name, Arc::new(m));
    }
    crate::isolation::check(&cfg, &[])?;
    let filter = Filter {
        tasks: cfg.select.tasks.clone(),
        langs: cfg.select.langs.clone(),
        tiers: cfg.select.tiers.clone(),
    };
    let tasks: Vec<Task> = matrix::load_tasks(&cfg.tasks_dir)?
        .into_iter()
        .filter(|t| filter.keep(t))
        .collect();
    if tasks.is_empty() {
        bail!(
            "no task matches the selection in {}",
            cfg.tasks_dir.display()
        );
    }
    let names: Vec<String> = methods.keys().cloned().collect();
    let cells = matrix::expand(&tasks, &names, &cfg.select.models, cfg.select.runs);
    let store = Store::open(&cfg.out)?;
    let digests: BTreeMap<String, String> = methods
        .iter()
        .map(|(k, m)| (k.clone(), m.digest()))
        .collect();
    let old = store.load_manifest()?;
    match (&old, mode) {
        (Some(_), Mode::Fresh) => bail!(
            "{} already holds a run: continue it with `loopless bench resume {0}` or pick another --out",
            cfg.out.display()
        ),
        (Some(m), Mode::Resume) => {
            for (name, d) in &digests {
                if let Some(was) = m.methods.get(name)
                    && was != d
                {
                    bail!(
                        "method {name} changed since this run started (digest {was} then, {d} now): results would not be comparable. Use --force to continue anyway"
                    );
                }
            }
        }
        (Some(m), Mode::Force) => {
            for (name, d) in &digests {
                if m.methods.get(name).is_some_and(|was| was != d) {
                    warnings.push(format!(
                        "method {name} changed since the run started: its results are mixed"
                    ));
                }
            }
        }
        (None, Mode::Resume | Mode::Force) => {
            warnings.push("nothing to resume here: starting a new run".to_owned())
        }
        (None, Mode::Fresh) => {}
    }
    store.save_manifest(&Manifest {
        name: cfg.name.clone(),
        created_ms: old.as_ref().map_or_else(now_ms, |m| m.created_ms),
        config: cfg.clone(),
        methods: digests,
        cells: cells.clone(),
    })?;
    let (cached, bad) = store.load_results()?;
    for b in bad {
        warnings.push(format!("unreadable result, the cell runs again: {b}"));
    }
    Ok(Prepared {
        cfg: Arc::new(cfg),
        methods,
        tasks,
        cells,
        store,
        cached,
        warnings,
    })
}

pub fn agent_for(cfg: &Config) -> (Arc<dyn Agent>, Arc<dyn Workspace>) {
    let bench = |timeout: u64| -> Arc<dyn Workspace> {
        Arc::new(BenchWorkspace {
            program: cfg.bench.program.clone(),
            hidden: cfg.bench.hidden.clone(),
            cache: cfg.bench.cache.clone(),
            timeout: Duration::from_secs(timeout),
        })
    };
    match cfg.agent {
        AgentKind::Mock => (
            Arc::new(MockAgent::new(cfg.mock.clone())),
            Arc::new(MockWorkspace),
        ),
        AgentKind::Claude => (Arc::new(ClaudeAgent::new(cfg.claude.clone())), bench(3600)),
        AgentKind::Cloud => (
            Arc::new(CloudAgent::new(cfg.cloud.clone(), cfg.claude.clone())),
            bench(3600),
        ),
    }
}

impl Prepared {
    pub async fn execute(
        self,
        events: UnboundedSender<Event>,
        cancel: CancellationToken,
        control: Arc<Control>,
    ) -> RunSummary {
        let (agent, ws) = agent_for(&self.cfg);
        let engine = Arc::new(Engine::new(
            self.cfg,
            self.methods,
            self.tasks,
            agent,
            ws,
            self.store.clone(),
            events,
            cancel,
            control,
        ));
        let summary = Arc::clone(&engine).run(self.cells, self.cached).await;
        // runs.jsonl follows the results: a cell run again leaves one row, not two.
        if let Ok((all, _)) = self.store.load_results() {
            self.store.rebuild_rows(&all).ok();
        }
        summary
    }
}
