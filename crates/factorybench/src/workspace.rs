//! The part of a cell that is not the agent: making the task directory, and scoring it.
//!
//! `BenchWorkspace` calls the harness (`bench prepare`, `bench score`): the only place that
//! knows about clones, caches and hidden tests. `MockWorkspace` makes a fake directory and
//! scores it from the file the mock agent leaves.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use serde::Deserialize;
use tokio_util::sync::CancellationToken;

use crate::agent::mock::OUTCOME_FILE;
use crate::agent::proc::{self, ProcSpec};
use crate::matrix::Task;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Metrics {
    #[serde(default)]
    pub files_changed: u32,
    #[serde(default)]
    pub lines: u32,
    #[serde(default)]
    pub out_of_scope_files: Vec<String>,
    #[serde(default)]
    pub test_files_touched: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Score {
    pub pass: bool,
    pub tail: String,
    pub metrics: Metrics,
}

#[async_trait]
pub trait Workspace: Send + Sync {
    /// Makes `dir` ready for an agent: `dir/repo`, `dir/tickets/<task>.md`.
    async fn prepare(&self, task: &Task, dir: &Path, cancel: &CancellationToken) -> Result<()>;
    /// Scores what the agents left in `dir`.
    async fn score(&self, task: &Task, dir: &Path, cancel: &CancellationToken) -> Result<Score>;
}

pub struct BenchWorkspace {
    pub program: PathBuf,
    pub hidden: Option<PathBuf>,
    pub cache: Option<PathBuf>,
    pub timeout: Duration,
}

impl BenchWorkspace {
    fn env(&self) -> BTreeMap<String, String> {
        let mut e = BTreeMap::new();
        if let Some(h) = &self.hidden {
            e.insert(
                "FACTORYBENCH_HIDDEN".to_owned(),
                h.to_string_lossy().into_owned(),
            );
        }
        if let Some(c) = &self.cache {
            e.insert("BENCH_CACHE".to_owned(), c.to_string_lossy().into_owned());
        }
        e
    }

    async fn call(
        &self,
        args: &[String],
        cancel: &CancellationToken,
    ) -> Result<(String, String, Option<i32>)> {
        let program = self.program.to_string_lossy().into_owned();
        let env = self.env();
        let cwd = self
            .program
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut out = String::new();
        let r = proc::run(
            ProcSpec {
                program: &program,
                args,
                cwd,
                env: &env,
                stdin: None,
                timeout: self.timeout,
            },
            cancel,
            |l| {
                out.push_str(l);
                out.push('\n');
            },
        )
        .await?;
        if r.cancelled {
            bail!("cancelled");
        }
        if r.timed_out {
            bail!(
                "the harness did not answer within {}s: bench {}",
                self.timeout.as_secs(),
                args.join(" ")
            );
        }
        Ok((out, r.stderr_tail, r.exit_code))
    }
}

#[async_trait]
impl Workspace for BenchWorkspace {
    async fn prepare(&self, task: &Task, dir: &Path, cancel: &CancellationToken) -> Result<()> {
        if let Some(p) = dir.parent() {
            tokio::fs::create_dir_all(p).await?;
        }
        let args = vec![
            "prepare".to_owned(),
            task.id.clone(),
            dir.to_string_lossy().into_owned(),
        ];
        let (_, err, code) = self.call(&args, cancel).await?;
        if code != Some(0) {
            bail!(
                "bench prepare {} failed: {}",
                task.id,
                crate::text::clip(err.trim(), 300)
            );
        }
        Ok(())
    }

    async fn score(&self, task: &Task, dir: &Path, cancel: &CancellationToken) -> Result<Score> {
        let args = vec![
            "score".to_owned(),
            task.id.clone(),
            dir.to_string_lossy().into_owned(),
        ];
        let (out, err, code) = self.call(&args, cancel).await?;
        if code != Some(0) {
            bail!(
                "bench score {} failed: {}",
                task.id,
                crate::text::clip(err.trim(), 300)
            );
        }
        parse_score(&out).with_context(|| {
            format!(
                "bench score {} printed something else than its JSON",
                task.id
            )
        })
    }
}

/// The JSON `bench score` prints: `{"task":…,"hidden":{"pass":…,"tail":…},"metrics":{…}}`.
pub fn parse_score(out: &str) -> Result<Score> {
    #[derive(Deserialize)]
    struct Hidden {
        pass: bool,
        #[serde(default)]
        tail: String,
    }
    #[derive(Deserialize)]
    struct Out {
        hidden: Hidden,
        metrics: Metrics,
    }
    let o: Out = serde_json::from_str(out)?;
    Ok(Score {
        pass: o.hidden.pass,
        tail: o.hidden.tail,
        metrics: o.metrics,
    })
}

pub struct MockWorkspace;

#[async_trait]
impl Workspace for MockWorkspace {
    async fn prepare(&self, task: &Task, dir: &Path, _cancel: &CancellationToken) -> Result<()> {
        if dir.exists() {
            tokio::fs::remove_dir_all(dir).await?;
        }
        tokio::fs::create_dir_all(dir.join("repo")).await?;
        tokio::fs::create_dir_all(dir.join("tickets")).await?;
        tokio::fs::write(
            dir.join("tickets").join(format!("{}.md", task.id)),
            format!("# {}\n\nMock ticket.\n", task.id),
        )
        .await?;
        tokio::fs::write(
            dir.join("tickets").join(format!("{}.comments.md", task.id)),
            format!("# comments of {} (append only)\n", task.id),
        )
        .await?;
        Ok(())
    }

    async fn score(&self, _task: &Task, dir: &Path, _cancel: &CancellationToken) -> Result<Score> {
        let v = tokio::fs::read_to_string(dir.join("repo").join(OUTCOME_FILE))
            .await
            .unwrap_or_default();
        let pass = v.trim() == "pass";
        Ok(Score {
            pass,
            tail: if pass {
                "mock: hidden tests pass".to_owned()
            } else {
                "mock: hidden tests fail".to_owned()
            },
            metrics: Metrics {
                files_changed: 2,
                lines: 40,
                out_of_scope_files: vec![],
                test_files_touched: vec![],
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_what_bench_score_prints() {
        let out = r#"{"task":"ts-01","hidden":{"pass":true,"exit":0,"seconds":5.2,"tail":"40 passed","retried":false},
          "metrics":{"files_changed":2,"lines":89,"branch":"nf-1","out_of_scope_files":["a.md"],"test_files_touched":["t.ts"],"gold_files_missed":[]}}"#;
        let s = parse_score(out).unwrap();
        assert!(s.pass);
        assert_eq!(s.metrics.out_of_scope_files, ["a.md"]);
        assert_eq!(s.metrics.lines, 89);
    }

    #[test]
    fn refuses_other_output() {
        assert!(parse_score("hello").is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn drives_a_harness_program() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("bench");
        std::fs::write(
            &p,
            "#!/bin/sh\ncase $1 in prepare) mkdir -p \"$3/repo\" ;; score) echo '{\"hidden\":{\"pass\":false,\"tail\":\"x\"},\"metrics\":{}}' ;; esac\n",
        )
        .unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        let ws = BenchWorkspace {
            program: p,
            hidden: None,
            cache: None,
            timeout: Duration::from_secs(10),
        };
        let task = Task {
            id: "t".into(),
            lang: "rust".into(),
            tier: 1,
            scope_extra: vec![],
        };
        let run = d.path().join("runs/r1");
        let c = CancellationToken::new();
        ws.prepare(&task, &run, &c).await.unwrap();
        assert!(run.join("repo").exists());
        let s = ws.score(&task, &run, &c).await.unwrap();
        assert!(!s.pass);
    }
}
