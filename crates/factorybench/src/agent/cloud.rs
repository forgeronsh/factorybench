//! A Claude Code cloud session: `claude --cloud "<task>"`.
//!
//! NOT TESTED against the real service: it cannot be run from where this was written. What is
//! tested is the command construction and the parsing of the output; the flow is specified in
//! `notes/cloud.md`, with what it needs and what is unknown.
//!
//! The flow of one session, from the documentation (code.claude.com/docs/en/claude-code-on-the-web):
//! 1. push the cell's repository to a GitHub repository (`cloud.repo`) on a branch of ours,
//! 2. in a clone of that branch, run `claude --cloud "<prompt>"`: it creates a cloud session whose
//!    VM clones the GitHub remote at the current branch,
//! 3. the prompt tells the session to push its work to a result branch we choose,
//! 4. poll `git ls-remote` for that branch, fetch it into the cell's repository, and go on.
//!
//! What a cloud session cannot give: tokens and cost are not reported to the CLI, so the
//! outcome has none, and the cost, tokens and speed scores of a cloud run are not comparable
//! with a local run's. The report says so.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use async_trait::async_trait;

use super::proc::{self, ProcSpec};
use super::{Agent, AgentIo, AgentOutcome, AgentRequest, AgentStatus, Usage};
use crate::config::{ClaudeCfg, CloudCfg};

pub struct CloudAgent {
    cloud: CloudCfg,
    claude: ClaudeCfg,
}

impl CloudAgent {
    pub fn new(cloud: CloudCfg, claude: ClaudeCfg) -> Self {
        Self { cloud, claude }
    }
}

/// Branch names of a session, from the cell id. Git refuses spaces and a few characters.
pub fn branches(cell_id: &str, role: &str, round: u32) -> (String, String) {
    let safe: String = cell_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    (
        format!("fb/{safe}-{role}-{round}-start"),
        format!("fb/{safe}-{role}-{round}-done"),
    )
}

/// The task given to the cloud session: the prompt, and where to leave the work.
pub fn cloud_prompt(prompt: &str, result_branch: &str) -> String {
    format!(
        "{prompt}\n\nWhen you are done, commit your work and push it to the branch `{result_branch}` of the same \
         repository (git push origin HEAD:refs/heads/{result_branch}). Do not open a pull request."
    )
}

/// `claude --cloud` arguments. Unlike `-p`, the task is an argument.
pub fn build_args(task: &str, model: &str) -> Vec<String> {
    vec![
        "--cloud".to_owned(),
        task.to_owned(),
        "--model".to_owned(),
        model.to_owned(),
    ]
}

/// The session id and the link in what `claude --cloud` printed, if it printed them.
pub fn parse_session(out: &str) -> (Option<String>, Option<String>) {
    let mut id = None;
    let mut url = None;
    for tok in out.split_whitespace() {
        let t = tok.trim_matches(|c: char| {
            !c.is_ascii_alphanumeric()
                && c != ':'
                && c != '/'
                && c != '.'
                && c != '_'
                && c != '-'
                && c != '?'
                && c != '='
                && c != '&'
        });
        if t.starts_with("session_") || t.starts_with("cse_") {
            id.get_or_insert_with(|| t.to_owned());
        }
        if t.starts_with("https://claude.ai/code/") {
            url.get_or_insert_with(|| t.to_owned());
            if id.is_none()
                && let Some(last) = t
                    .trim_start_matches("https://claude.ai/code/")
                    .split(['?', '/'])
                    .next()
                && (last.starts_with("session_") || last.starts_with("cse_"))
            {
                id = Some(last.to_owned());
            }
        }
    }
    (id, url)
}

async fn git(args: &[&str], cwd: &Path, io: &AgentIo) -> Result<String> {
    let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    let env = std::collections::BTreeMap::new();
    let mut out = String::new();
    let r = proc::run(
        ProcSpec {
            program: "git",
            args: &args,
            cwd,
            env: &env,
            stdin: None,
            timeout: Duration::from_secs(300),
        },
        &io.cancel,
        |l| {
            out.push_str(l);
            out.push('\n');
        },
    )
    .await?;
    if r.exit_code != Some(0) {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            crate::text::clip(r.stderr_tail.trim(), 300)
        );
    }
    Ok(out)
}

#[async_trait]
impl Agent for CloudAgent {
    fn name(&self) -> &str {
        "cloud"
    }

    fn describe(&self, req: &AgentRequest) -> Option<Vec<String>> {
        let (_, done) = branches(&req.cell_id, &req.role, req.round);
        let mut v = vec![self.claude.binary.clone()];
        v.extend(build_args(&cloud_prompt(&req.prompt, &done), &req.model));
        Some(v)
    }

    async fn run(&self, req: &AgentRequest, io: &AgentIo) -> Result<AgentOutcome> {
        let repo = self.cloud.repo.as_deref().context(
            "cloud.repo is not set: the GitHub repository (owner/name) the cloud session clones",
        )?;
        let url = format!("https://github.com/{repo}.git");
        let (start, done) = branches(&req.cell_id, &req.role, req.round);
        let started = Instant::now();
        let timeout = Duration::from_secs(self.cloud.timeout_secs.unwrap_or(req.timeout.as_secs()));

        io.log(format!("pushing {start} to {repo}"));
        git(
            &["push", "--force", &url, &format!("HEAD:refs/heads/{start}")],
            &req.cwd,
            io,
        )
        .await?;
        let checkout = req.log_path.with_extension("cloud-checkout");
        if checkout.exists() {
            tokio::fs::remove_dir_all(&checkout).await?;
        }
        let parent = checkout.parent().unwrap_or(Path::new("."));
        tokio::fs::create_dir_all(parent).await?;
        git(
            &[
                "clone",
                "--quiet",
                "--branch",
                &start,
                "--single-branch",
                &url,
                &checkout.to_string_lossy(),
            ],
            parent,
            io,
        )
        .await?;

        io.log("starting the cloud session");
        let args = build_args(&cloud_prompt(&req.prompt, &done), &req.model);
        let env = self.claude.env.clone();
        let mut out = String::new();
        let r = proc::run(
            ProcSpec {
                program: &self.claude.binary,
                args: &args,
                cwd: &checkout,
                env: &env,
                stdin: None,
                timeout: Duration::from_secs(120),
            },
            &io.cancel,
            |l| {
                out.push_str(l);
                out.push('\n');
            },
        )
        .await?;
        if r.cancelled {
            return Ok(outcome(AgentStatus::Cancelled, None, started));
        }
        if r.exit_code != Some(0) {
            bail!(
                "claude --cloud failed: {}",
                crate::text::clip(&format!("{} {}", out.trim(), r.stderr_tail.trim()), 300)
            );
        }
        let (id, link) = parse_session(&out);
        io.log(format!(
            "session {} {}",
            id.as_deref().unwrap_or("?"),
            link.as_deref().unwrap_or("")
        ));

        // Wait for the result branch.
        let poll = Duration::from_secs(self.cloud.poll_secs.unwrap_or(30));
        loop {
            tokio::select! {
                () = tokio::time::sleep(poll) => {}
                () = io.cancel.cancelled() => return Ok(outcome(AgentStatus::Cancelled, id, started)),
            }
            let refs = git(
                &["ls-remote", &url, &format!("refs/heads/{done}")],
                &req.cwd,
                io,
            )
            .await
            .unwrap_or_default();
            if !refs.trim().is_empty() {
                break;
            }
            if started.elapsed() >= timeout {
                return Ok(outcome(AgentStatus::TimedOut, id, started));
            }
            io.log(format!(
                "waiting for {done} ({}s)",
                started.elapsed().as_secs()
            ));
        }
        // Bring the work back into the cell's repository, for the hidden tests.
        git(
            &[
                "fetch",
                "--quiet",
                &url,
                &format!("refs/heads/{done}:refs/heads/{done}"),
            ],
            &req.cwd,
            io,
        )
        .await?;
        git(&["checkout", "--quiet", &done], &req.cwd, io).await?;
        Ok(outcome(AgentStatus::Ok, id, started))
    }
}

fn outcome(status: AgentStatus, session_id: Option<String>, started: Instant) -> AgentOutcome {
    AgentOutcome {
        status,
        text: String::new(),
        usage: Usage::default(),
        cost_usd: 0.0,
        turns: 0,
        tool_calls: 0,
        seconds: started.elapsed().as_secs_f64(),
        session_id,
        detail: Some("cloud sessions report no tokens or cost".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_names_are_git_safe() {
        let (s, d) = branches("ts-01__v2__sonnet__r1", "coder", 1);
        assert_eq!(s, "fb/ts-01__v2__sonnet__r1-coder-1-start");
        assert_eq!(d, "fb/ts-01__v2__sonnet__r1-coder-1-done");
        assert!(!branches("a b/c", "coder", 2).0.contains(' '));
    }

    #[test]
    fn the_task_says_where_to_push() {
        let t = cloud_prompt("Fix it.", "fb/x-done");
        assert!(
            t.starts_with("Fix it.") && t.contains("git push origin HEAD:refs/heads/fb/x-done")
        );
        let a = build_args(&t, "sonnet");
        assert_eq!(a[0], "--cloud");
        assert_eq!(a[2], "--model");
    }

    #[test]
    fn parses_the_session_from_the_documented_output() {
        let out = "Sent to cloud session.\nSession ID: session_01HJKLMNOPQRSTUVWXYZ\nView: https://claude.ai/code/session_01HJKLMNOPQRSTUVWXYZ?from=cli&m=0\n";
        let (id, url) = parse_session(out);
        assert_eq!(id.as_deref(), Some("session_01HJKLMNOPQRSTUVWXYZ"));
        assert!(url.unwrap().starts_with("https://claude.ai/code/session_"));
        assert_eq!(parse_session("nothing"), (None, None));
    }

    #[tokio::test]
    async fn needs_a_repository() {
        let agent = CloudAgent::new(CloudCfg::default(), ClaudeCfg::default());
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let io = AgentIo {
            cancel: tokio_util::sync::CancellationToken::new(),
            signals: tx,
        };
        let req = AgentRequest {
            cell_id: "c".into(),
            role: "coder".into(),
            round: 1,
            attempt: 1,
            model: "sonnet".into(),
            prompt: "p".into(),
            system_append: None,
            cwd: std::env::temp_dir(),
            add_dirs: vec![],
            max_turns: None,
            max_budget_usd: None,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            permission_mode: String::new(),
            effort: None,
            timeout: Duration::from_secs(5),
            log_path: std::env::temp_dir().join("x.log"),
            env: Default::default(),
        };
        let e = agent.run(&req, &io).await.unwrap_err().to_string();
        assert!(e.contains("cloud.repo"));
    }
}
