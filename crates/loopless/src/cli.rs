//! The command line: flags that override the config file, and the commands.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};

use crate::config::{AgentKind, Config, Keep};
use crate::matrix::{self, Filter};
use crate::spec::MethodSpec;
use crate::ui::UiKind;

#[derive(Debug, Parser)]
#[command(
    name = "loopless bench",
    version,
    about = "Run the loopless bench: agent methods on real tasks, in parallel, resumable."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Show what a run would do: the cells, the limits, the command of a session.
    Plan(RunArgs),
    /// Run the benchmark.
    Run(RunCmd),
    /// Continue an interrupted run: the cells that finished are not run again.
    Resume(ResumeCmd),
    /// Print the results of a run, and write report.md and report.json next to it.
    Report(ReportCmd),
    /// Check the session reports of a run and derive the cells' numbers from them alone.
    Sessions {
        run_dir: PathBuf,
        /// Role name of the reviewer sessions.
        #[arg(long, default_value = "reviewer")]
        reviewer: String,
    },
    /// Calibration constants of a run: per method and model, the medians of speed, tokens and
    /// cost, and the pass rate. Written to baseline.json; rerun on a new model to compare.
    Baseline {
        run_dir: PathBuf,
        /// Print JSON instead of the table.
        #[arg(long)]
        json: bool,
    },
    /// List the tasks of the bench.
    Tasks {
        #[arg(long, default_value = "tasks")]
        dir: PathBuf,
    },
    /// Check that what a real run needs is there: claude, the harness, the hidden pack.
    Doctor(RunArgs),
    /// Print the prompt of a role for a cell, for a skill that drives subagents by hand.
    Prompt(PromptCmd),
    /// Check method specs, and the files they read.
    Validate {
        /// Spec files or names (`old` is `methods/old.toml`). Default: every spec of `methods/`.
        methods: Vec<String>,
    },
}

#[derive(Debug, Args)]
pub struct RunCmd {
    #[command(flatten)]
    pub args: RunArgs,
    #[command(flatten)]
    pub show: ShowArgs,
    /// Continue the run already in the output directory.
    #[arg(long)]
    pub resume: bool,
    /// With --resume: continue even if a method changed since.
    #[arg(long)]
    pub force: bool,
}

#[derive(Debug, Args)]
pub struct PromptCmd {
    /// Method spec file or name.
    pub method: String,
    pub task: String,
    /// author, coder, reviewer, fixer…
    pub role: String,
    /// The run directory made by `./bench prepare`.
    #[arg(long)]
    pub run_dir: PathBuf,
    /// Run number (names the branch nf-<n>).
    #[arg(short, long, default_value_t = 1)]
    pub n: u32,
    #[arg(long, default_value_t = 1)]
    pub round: u32,
    #[arg(short = 'M', long, default_value = "sonnet")]
    pub model: String,
    /// JSON instead of text.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ShowArgs {
    #[arg(long, value_enum, default_value_t = UiKind::Auto)]
    pub ui: UiKind,
    /// Plain mode: print every log line of the sessions too.
    #[arg(short, long)]
    pub verbose: bool,
}

#[derive(Debug, Args)]
pub struct ResumeCmd {
    /// Output directory of the run.
    pub out: PathBuf,
    #[command(flatten)]
    pub show: ShowArgs,
    #[arg(long)]
    pub force: bool,
    /// Cells at once (default: as in the first part).
    #[arg(short = 'j', long)]
    pub max_cells: Option<usize>,
}

#[derive(Debug, Args)]
pub struct ReportCmd {
    /// Output directory of a run, or a runs.jsonl file (also those of report.py).
    pub path: PathBuf,
    #[arg(long, default_value = "tasks")]
    pub tasks_dir: PathBuf,
    /// Do not write report.md and report.json.
    #[arg(long)]
    pub no_files: bool,
    /// Only print JSON.
    #[arg(long)]
    pub json: bool,
}

/// Everything a run is made of. A flag wins over the config file, the file over the defaults.
#[derive(Debug, Args, Default)]
pub struct RunArgs {
    /// Config file (TOML). Without it, the defaults and the flags.
    #[arg(short, long)]
    pub config: Option<PathBuf>,
    /// Name of the run; the default output is runs/<name>.
    #[arg(long)]
    pub name: Option<String>,
    /// Output directory: events, runs.jsonl, reports, state to resume from.
    #[arg(short, long)]
    pub out: Option<PathBuf>,
    /// Where run directories are made (big).
    #[arg(long)]
    pub work: Option<PathBuf>,
    #[arg(long, value_enum)]
    pub agent: Option<AgentKind>,
    /// Directory of the tasks (default tasks).
    #[arg(long)]
    pub tasks_dir: Option<PathBuf>,
    /// Tasks: globs on ids, repeatable (`ts-*`).
    #[arg(short, long = "task")]
    pub tasks: Vec<String>,
    #[arg(long = "lang")]
    pub langs: Vec<String>,
    #[arg(long = "tier")]
    pub tiers: Vec<u32>,
    /// Methods: spec files or names, repeatable.
    #[arg(short, long = "method")]
    pub methods: Vec<String>,
    /// Models: aliases or ids, repeatable.
    #[arg(short = 'M', long = "model")]
    pub models: Vec<String>,
    /// Runs per cell.
    #[arg(short, long)]
    pub runs: Option<u32>,
    /// Cells running at once.
    #[arg(short = 'j', long)]
    pub max_cells: Option<usize>,
    /// Distinct tasks in flight at once.
    #[arg(long)]
    pub max_tasks: Option<usize>,
    /// Sessions at once on a model, `model=N`, repeatable.
    #[arg(long = "per-model", value_parser = parse_per_model)]
    pub per_model: Vec<(String, usize)>,
    /// Stop starting cells once the cost reaches this.
    #[arg(long)]
    pub budget_usd: Option<f64>,
    /// Wall time of a cell, in seconds.
    #[arg(long)]
    pub timeout: Option<u64>,
    #[arg(long, value_enum)]
    pub keep: Option<Keep>,
    /// Harness program (default ./bench).
    #[arg(long)]
    pub bench: Option<PathBuf>,
    /// Private pack of hidden tests.
    #[arg(long)]
    pub hidden: Option<PathBuf>,
    /// `loopless bench doctor` only: send one tiny real request to `claude -p` (a fraction of a cent) to
    /// prove the login works.
    #[arg(long)]
    pub probe: bool,
    /// Seed of the mock agent.
    #[arg(long)]
    pub mock_seed: Option<u64>,
    /// Simulated seconds per real second of the mock agent.
    #[arg(long)]
    pub mock_speed: Option<f64>,
    /// Probability that a mock session hits an infrastructure error.
    #[arg(long)]
    pub mock_error_rate: Option<f64>,
}

fn parse_per_model(s: &str) -> Result<(String, usize), String> {
    let (m, n) = s.split_once('=').ok_or("expected model=N")?;
    Ok((
        m.to_owned(),
        n.parse().map_err(|_| "N must be a number".to_owned())?,
    ))
}

/// A spec given by file or by name.
pub fn method_path(arg: &str, base: &Path) -> PathBuf {
    let p = PathBuf::from(arg);
    if p.extension().is_some() || p.components().count() > 1 {
        return p;
    }
    base.join("methods").join(format!("{arg}.toml"))
}

impl RunArgs {
    /// The config: file, then flags, then defaults filled in.
    pub fn config(&self) -> Result<Config> {
        let mut cfg = match &self.config {
            Some(p) => Config::load(p)?,
            None => Config::default(),
        };
        let base = std::env::current_dir()?;
        if let Some(v) = &self.name {
            cfg.name.clone_from(v);
        }
        if let Some(v) = &self.out {
            cfg.out.clone_from(v);
        }
        if let Some(v) = &self.work {
            cfg.work = Some(v.clone());
        }
        if let Some(v) = self.agent {
            cfg.agent = v;
        }
        if let Some(v) = &self.tasks_dir {
            cfg.tasks_dir.clone_from(v);
        }
        if !self.tasks.is_empty() {
            cfg.select.tasks.clone_from(&self.tasks);
        }
        if !self.langs.is_empty() {
            cfg.select.langs.clone_from(&self.langs);
        }
        if !self.tiers.is_empty() {
            cfg.select.tiers.clone_from(&self.tiers);
        }
        if !self.methods.is_empty() {
            cfg.select.methods = self.methods.iter().map(|m| method_path(m, &base)).collect();
        }
        if !self.models.is_empty() {
            cfg.select.models.clone_from(&self.models);
        }
        if let Some(v) = self.runs {
            cfg.select.runs = v;
        }
        if let Some(v) = self.max_cells {
            cfg.concurrency.cells = v;
        }
        if let Some(v) = self.max_tasks {
            cfg.concurrency.tasks = Some(v);
        }
        for (m, n) in &self.per_model {
            cfg.concurrency.per_model.insert(m.clone(), *n);
        }
        if let Some(v) = self.budget_usd {
            cfg.limits.budget_usd = Some(v);
        }
        if let Some(v) = self.timeout {
            cfg.limits.cell_timeout_secs = v;
        }
        if let Some(v) = self.keep {
            cfg.limits.keep_workdirs = v;
        }
        if let Some(v) = &self.bench {
            cfg.bench.program.clone_from(v);
        }
        if let Some(v) = &self.hidden {
            cfg.bench.hidden = Some(v.clone());
        }
        if let Some(v) = self.mock_seed {
            cfg.mock.seed = v;
        }
        if let Some(v) = self.mock_speed {
            cfg.mock.speed = v;
        }
        if let Some(v) = self.mock_error_rate {
            cfg.mock.error_rate = v;
        }
        if cfg.select.methods.is_empty() {
            bail!("no method: give --method <name or file> or select.methods in the config");
        }
        cfg.finish()?;
        Ok(cfg)
    }
}

pub fn env_lookup(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// The specs of a config, loaded.
pub fn load_methods(cfg: &Config) -> Result<Vec<MethodSpec>> {
    let mut specs: Vec<MethodSpec> = Vec::new();
    for p in &cfg.select.methods {
        let s = MethodSpec::load(p)?;
        if specs.iter().any(|o| o.name == s.name) {
            bail!("two methods are named {}", s.name);
        }
        specs.push(s);
    }
    Ok(specs)
}

pub fn plan(args: &RunArgs) -> Result<()> {
    let cfg = args.config()?;
    let specs = load_methods(&cfg)?;
    let tasks: Vec<_> = matrix::load_tasks(&cfg.tasks_dir)?
        .into_iter()
        .filter(|t| {
            Filter {
                tasks: cfg.select.tasks.clone(),
                langs: cfg.select.langs.clone(),
                tiers: cfg.select.tiers.clone(),
            }
            .keep(t)
        })
        .collect();
    if tasks.is_empty() {
        bail!(
            "no task matches the selection in {}",
            cfg.tasks_dir.display()
        );
    }
    let names: Vec<String> = specs.iter().map(|s| s.name.clone()).collect();
    let cells = matrix::expand(&tasks, &names, &cfg.select.models, cfg.select.runs);
    println!("run      {} ({:?} agent)", cfg.name, cfg.agent);
    println!("output   {}", cfg.out.display());
    println!("work     {}", cfg.work_dir().display());
    println!(
        "cells    {} = {} tasks x {} methods x {} models x {} runs",
        cells.len(),
        tasks.len(),
        specs.len(),
        cfg.select.models.len(),
        cfg.select.runs
    );
    println!(
        "limits   {} cells at once{}, scoring {} at once, cell timeout {}s{}",
        cfg.concurrency.cells,
        cfg.concurrency
            .tasks
            .map_or_else(String::new, |n| format!(", {n} tasks"))
            + &cfg
                .concurrency
                .per_model
                .iter()
                .map(|(m, n)| format!(", {m}: {n}"))
                .collect::<String>(),
        cfg.concurrency.score,
        cfg.limits.cell_timeout_secs,
        cfg.limits
            .budget_usd
            .map_or_else(String::new, |b| format!(", budget ${b}"))
    );
    for s in &specs {
        println!("method   {} ({})", s.name, s.summary());
    }
    for model in &cfg.select.models {
        println!("model    {model}");
    }
    for c in cells.iter().take(8) {
        println!("  {}", c.id());
    }
    if cells.len() > 8 {
        println!("  … {} more", cells.len() - 8);
    }
    Ok(())
}

pub fn validate(methods: &[String]) -> Result<()> {
    let base = std::env::current_dir()?;
    let paths: Vec<PathBuf> = if methods.is_empty() {
        let mut v: Vec<PathBuf> = std::fs::read_dir(base.join("methods"))
            .context("no methods/ directory")?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "toml"))
            .collect();
        v.sort();
        v
    } else {
        methods.iter().map(|m| method_path(m, &base)).collect()
    };
    let mut bad = 0;
    for p in paths {
        match MethodSpec::load(&p) {
            Ok(spec) => {
                let mut problems = Vec::new();
                for role in spec.roles.keys() {
                    if let Err(e) = spec.instructions_text(role, &env_lookup) {
                        problems.push(format!("{e:#}"));
                    }
                }
                if problems.is_empty() {
                    println!("ok       {} ({})", spec.name, spec.summary());
                } else {
                    bad += 1;
                    println!("files?   {} ({})", spec.name, spec.summary());
                    for p in problems {
                        println!("           {p}");
                    }
                }
            }
            Err(e) => {
                bad += 1;
                println!("invalid  {}: {e:#}", p.display());
            }
        }
    }
    if bad > 0 {
        bail!("{bad} spec(s) with a problem");
    }
    Ok(())
}

pub fn prompt(cmd: &PromptCmd) -> Result<()> {
    let base = std::env::current_dir()?;
    let spec = MethodSpec::load(&method_path(&cmd.method, &base))?;
    let (m, _) = crate::engine::LoadedMethod::load(spec, &env_lookup, false)?;
    let role = m
        .spec
        .roles
        .get(&cmd.role)
        .with_context(|| format!("method {} has no role {}", m.spec.name, cmd.role))?;
    let model = role.model.clone().unwrap_or_else(|| cmd.model.clone());
    let r = crate::prompt::render_role(
        &m,
        &cmd.task,
        cmd.n,
        &cmd.role,
        cmd.round,
        &cmd.run_dir,
        &model,
    )?;
    if cmd.json {
        let v = serde_json::json!({
            "model": model, "prompt": r.prompt, "system": r.system,
            "add_dirs": r.add_dirs, "max_turns": role.max_turns, "max_budget_usd": role.max_budget_usd,
            "allowed_tools": role.allowed_tools,
        });
        println!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(());
    }
    println!("MODEL: {model}");
    if !r.add_dirs.is_empty() {
        println!(
            "ALSO READABLE: {}",
            r.add_dirs
                .iter()
                .map(|d| d.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    if let Some(sys) = &r.system {
        println!("\n=== METHOD INSTRUCTIONS (give them to the agent before the prompt) ===\n{sys}");
    }
    println!("=== PROMPT ===\n{}", r.prompt);
    Ok(())
}
