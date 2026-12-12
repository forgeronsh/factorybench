//! The run configuration: a TOML file, overridden flag by flag on the command line.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum AgentKind {
    Claude,
    Mock,
    Cloud,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Keep {
    None,
    Failed,
    All,
}

/// What counts as the tokens of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum TokenBasis {
    /// input + output + cache creation. Cache reads are left out: they repeat the context
    /// on every turn and would put every run off the anchors of the cost scale.
    Billable,
    /// Everything, cache reads included.
    All,
    /// Output tokens only.
    Output,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Config {
    /// Names the run; the default output directory is `runs/<name>`.
    pub name: String,
    pub out: PathBuf,
    /// Where run directories (repository copies) are made. They are big: keep them out of
    /// the output directory.
    pub work: Option<PathBuf>,
    pub agent: AgentKind,
    pub tasks_dir: PathBuf,
    pub bench: BenchCfg,
    pub select: Select,
    pub concurrency: Concurrency,
    pub limits: Limits,
    pub claude: ClaudeCfg,
    pub mock: MockCfg,
    pub cloud: CloudCfg,
    pub scoring: ScoringCfg,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct BenchCfg {
    /// The harness: prepares a task directory and scores it with the hidden tests.
    pub program: PathBuf,
    /// The private pack, as `FACTORYBENCH_HIDDEN` for the harness.
    pub hidden: Option<PathBuf>,
    /// The harness cache, as `BENCH_CACHE`.
    pub cache: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Select {
    /// Globs on task ids. Empty: every task.
    pub tasks: Vec<String>,
    pub langs: Vec<String>,
    pub tiers: Vec<u32>,
    /// Method spec files.
    pub methods: Vec<PathBuf>,
    /// Model aliases or ids given to `--model`. A role pinned to a model ignores them.
    pub models: Vec<String>,
    pub runs: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Concurrency {
    /// Cells running at once.
    pub cells: usize,
    /// Distinct tasks in flight at once: tasks that share a repository cache or a build
    /// directory do not all start together. Absent: no limit beyond `cells`.
    pub tasks: Option<usize>,
    /// Agent sessions at once per model: a rate limit is per model.
    pub per_model: BTreeMap<String, usize>,
    /// Limit for a model not in `per_model`. Absent: `cells`.
    pub model_default: Option<usize>,
    /// Workspace preparations at once (clone, copy, install).
    pub prepare: usize,
    /// Scorings at once. The harness found parallel Rust scoring flaky: leave it at 1.
    pub score: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Limits {
    /// Wall time of a cell, scoring excluded.
    pub cell_timeout_secs: u64,
    /// Stops starting cells once the cost so far reaches it.
    pub budget_usd: Option<f64>,
    /// Retries of a cell that failed for a reason of the infrastructure, not of the agent.
    pub retries: u32,
    pub keep_workdirs: Keep,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ClaudeCfg {
    pub binary: String,
    /// `--bare`: no hooks, skills, CLAUDE.md, auto memory. Needs `ANTHROPIC_API_KEY`.
    pub bare: bool,
    /// Without it, `--no-session-persistence`: runs leave no session on the machine.
    pub persist_sessions: bool,
    /// Used by a role that does not set its own.
    pub permission_mode: String,
    pub allowed_tools: Vec<String>,
    pub extra_args: Vec<String>,
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct MockCfg {
    pub seed: u64,
    /// Simulated seconds per real second: 60 makes a 3 minute session last 3 seconds.
    pub speed: f64,
    pub pass_rate: f64,
    /// Pass rate by method name, over `pass_rate`.
    pub method_pass_rate: BTreeMap<String, f64>,
    pub timeout_rate: f64,
    pub error_rate: f64,
    /// Share of reviews that find a blocking defect.
    pub review_invalid_rate: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CloudCfg {
    /// GitHub repository the cloud session clones, `owner/name`. Each cell pushes its
    /// branch there; see docs/cloud.md.
    pub repo: Option<String>,
    /// How long to wait for the session to push its branch.
    pub timeout_secs: Option<u64>,
    pub poll_secs: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ScoringCfg {
    pub token_basis: TokenBasis,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            name: "run".to_owned(),
            out: PathBuf::new(),
            work: None,
            agent: AgentKind::Claude,
            tasks_dir: PathBuf::from("tasks"),
            bench: BenchCfg::default(),
            select: Select {
                runs: 1,
                ..Select::default()
            },
            concurrency: Concurrency::default(),
            limits: Limits::default(),
            claude: ClaudeCfg::default(),
            mock: MockCfg::default(),
            cloud: CloudCfg::default(),
            scoring: ScoringCfg::default(),
        }
    }
}

impl Default for ScoringCfg {
    fn default() -> Self {
        Self {
            token_basis: TokenBasis::Billable,
        }
    }
}

impl Default for BenchCfg {
    fn default() -> Self {
        Self {
            program: PathBuf::from("bench"),
            hidden: None,
            cache: None,
        }
    }
}

impl Default for Concurrency {
    fn default() -> Self {
        Self {
            cells: 2,
            tasks: None,
            per_model: BTreeMap::new(),
            model_default: None,
            prepare: 2,
            score: 1,
        }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            cell_timeout_secs: 3600,
            budget_usd: None,
            retries: 1,
            keep_workdirs: Keep::Failed,
        }
    }
}

impl Default for ClaudeCfg {
    fn default() -> Self {
        Self {
            binary: "claude".to_owned(),
            bare: false,
            persist_sessions: false,
            permission_mode: "acceptEdits".to_owned(),
            allowed_tools: ["Bash", "Read", "Edit", "Write", "Glob", "Grep"]
                .map(str::to_owned)
                .to_vec(),
            extra_args: Vec::new(),
            env: BTreeMap::new(),
        }
    }
}

impl Default for MockCfg {
    fn default() -> Self {
        Self {
            seed: 1,
            speed: 60.0,
            pass_rate: 0.8,
            method_pass_rate: BTreeMap::new(),
            timeout_rate: 0.03,
            error_rate: 0.03,
            review_invalid_rate: 0.3,
        }
    }
}

impl Config {
    /// Reads a config file. Relative paths in it are relative to the file.
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read config {}", path.display()))?;
        let mut cfg: Self =
            toml::from_str(&text).with_context(|| format!("{} is not valid", path.display()))?;
        let base = path.parent().unwrap_or_else(|| Path::new("."));
        cfg.rebase(base);
        Ok(cfg)
    }

    /// Makes the paths that name files absolute, from `base`, without `x/..` detours.
    pub fn rebase(&mut self, base: &Path) {
        let fix = |p: &mut PathBuf| {
            if !p.as_os_str().is_empty() && p.is_relative() {
                *p = lexical_clean(&base.join(&*p));
            }
        };
        fix(&mut self.tasks_dir);
        if self.bench.program.components().count() > 1 {
            fix(&mut self.bench.program);
        } else {
            // A bare name is looked up in the base directory first, as `./bench`.
            let local = base.join(&self.bench.program);
            if local.exists() {
                self.bench.program = local;
            }
        }
        for m in &mut self.select.methods {
            fix(m);
        }
        fix(&mut self.out);
        if let Some(w) = &mut self.work {
            fix(w);
        }
        if let Some(h) = &mut self.bench.hidden {
            fix(h);
        }
    }

    /// Fills what a flag or the file left out, then checks.
    pub fn finish(&mut self) -> Result<()> {
        if self.out.as_os_str().is_empty() {
            self.out = PathBuf::from("runs").join(&self.name);
        }
        anyhow::ensure!(self.select.runs >= 1, "select.runs must be at least 1");
        anyhow::ensure!(
            self.concurrency.cells >= 1,
            "concurrency.cells must be at least 1"
        );
        anyhow::ensure!(
            self.concurrency.prepare >= 1,
            "concurrency.prepare must be at least 1"
        );
        anyhow::ensure!(
            self.concurrency.score >= 1,
            "concurrency.score must be at least 1"
        );
        anyhow::ensure!(self.mock.speed > 0.0, "mock.speed must be positive");
        if self.select.models.is_empty() {
            self.select.models.push("sonnet".to_owned());
        }
        Ok(())
    }

    pub fn work_dir(&self) -> PathBuf {
        self.work
            .clone()
            .unwrap_or_else(|| std::env::temp_dir().join("loopless").join(&self.name))
    }

    /// Sessions allowed at once on `model`.
    pub fn model_limit(&self, model: &str) -> usize {
        self.concurrency
            .per_model
            .get(model)
            .copied()
            .or(self.concurrency.model_default)
            .unwrap_or(self.concurrency.cells)
            .max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_finish() {
        let mut c = Config {
            name: "x".into(),
            ..Config::default()
        };
        c.finish().unwrap();
        assert_eq!(c.out, PathBuf::from("runs/x"));
        assert_eq!(c.select.models, ["sonnet"]);
    }

    #[test]
    fn parses_a_file_and_rebases() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("fb.toml");
        std::fs::write(
            &p,
            r#"
name = "demo"
agent = "mock"
[select]
tasks = ["ts-*"]
methods = ["methods/raw.toml"]
models = ["sonnet", "opus"]
runs = 3
[concurrency]
cells = 6
per_model = { opus = 1 }
"#,
        )
        .unwrap();
        let c = Config::load(&p).unwrap();
        assert_eq!(c.agent, AgentKind::Mock);
        assert_eq!(c.select.methods[0], d.path().join("methods/raw.toml"));
        assert_eq!(c.model_limit("opus"), 1);
        assert_eq!(c.model_limit("sonnet"), 6);
    }

    #[test]
    fn refuses_unknown_keys() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("fb.toml");
        std::fs::write(&p, "[concurrency]\ncell = 3\n").unwrap();
        assert!(Config::load(&p).is_err());
    }
}

/// Removes `.` and `x/..` from a path without touching the file system, so
/// that `evals/../runs/a` prints as `runs/a`.
fn lexical_clean(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                let pops = matches!(out.components().next_back(), Some(Component::Normal(_)));
                if pops {
                    out.pop();
                } else {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

#[cfg(test)]
mod clean_tests {
    use super::lexical_clean;
    use std::path::Path;

    #[test]
    fn drops_detours() {
        assert_eq!(
            lexical_clean(Path::new("evals/../runs/a")).to_str(),
            Some("runs/a")
        );
        assert_eq!(lexical_clean(Path::new("./a/./b")).to_str(), Some("a/b"));
        assert_eq!(lexical_clean(Path::new("../a")).to_str(), Some("../a"));
    }
}
