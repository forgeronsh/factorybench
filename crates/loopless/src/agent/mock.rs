//! A deterministic fake agent: no model, no network. It simulates success, failure, timeouts,
//! infrastructure errors, tokens and cost, from a seed, so the whole runner (scheduling,
//! resume, cancel, scoring, UI, reports) can be exercised without `claude`.
//!
//! The same cell and the same seed always give the same story. A coder leaves its verdict in
//! the file `.mock-outcome` of the repository (`pass` or `fail`); `MockWorkspace` reads it to
//! score the cell, as the real harness reads the hidden tests.

use std::time::Duration;

use anyhow::{Result, bail};
use async_trait::async_trait;

use super::{Agent, AgentIo, AgentOutcome, AgentRequest, AgentStatus, Usage};
use crate::config::MockCfg;

pub const OUTCOME_FILE: &str = ".mock-outcome";

pub struct MockAgent {
    cfg: MockCfg,
}

impl MockAgent {
    pub fn new(cfg: MockCfg) -> Self {
        Self { cfg }
    }
}

/// FNV-1a over the parts, then splitmix64: a stable hash that no library version changes.
fn hash(seed: u64, parts: &[&str]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ seed;
    for p in parts {
        for b in p.bytes().chain(std::iter::once(0xff)) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    let mut z = h.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A number in [0, 1) from a hash and a slot.
fn unit(h: u64, slot: u32) -> f64 {
    let mut z = h.wrapping_add(u64::from(slot).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

/// Price per million tokens (input, output) of a model, only for the mock.
fn price(model: &str) -> (f64, f64) {
    if model.contains("opus") {
        (15.0, 75.0)
    } else if model.contains("haiku") {
        (1.0, 5.0)
    } else {
        (3.0, 15.0)
    }
}

/// Tokens a role uses on average, and how much a method adds to it.
fn base_tokens(role: &str) -> f64 {
    match role {
        "author" => 25_000.0,
        "reviewer" => 30_000.0,
        "fixer" => 25_000.0,
        _ => 55_000.0,
    }
}

fn method_factor(method: &str) -> f64 {
    match method {
        "raw" => 1.0,
        "old" => 1.6,
        "v2" => 1.1,
        _ => 1.3,
    }
}

const TOOLS: &[&str] = &[
    "Read src/lib.rs",
    "Grep fn parse",
    "Bash ./scripts/check",
    "Edit src/lib.rs",
    "Read tests/main.rs",
    "Bash git diff --stat",
    "Edit tests/main.rs",
    "Bash git commit -am work",
];

#[async_trait]
impl Agent for MockAgent {
    fn name(&self) -> &str {
        "mock"
    }

    async fn run(&self, req: &AgentRequest, io: &AgentIo) -> Result<AgentOutcome> {
        let c = &self.cfg;
        // cell ids read task__method__model__rN
        let mut parts = req.cell_id.split("__");
        let (_task, method) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let round = req.round.to_string();
        let h = hash(c.seed, &[&req.cell_id, &req.role, &round]);
        let hcell = hash(c.seed, &[&req.cell_id]);

        // What happens to this session.
        // Only the infrastructure failures change with the attempt: a retry can succeed.
        let roll = unit(
            hash(
                c.seed,
                &[&req.cell_id, &req.role, &round, &req.attempt.to_string()],
            ),
            0,
        );
        let infra_error = roll < c.error_rate;
        let timed_out = !infra_error && roll < c.error_rate + c.timeout_rate;

        // Simulated length and real sleeping time.
        let base = base_tokens(&req.role) * method_factor(method);
        let tokens = (base * (0.6 + 0.9 * unit(h, 1))) as u64;
        let sim_secs = (35.0 + 150.0 * unit(h, 2)) * (tokens as f64 / 60_000.0).max(0.4);
        let steps = 6 + (unit(h, 3) * 6.0) as u32;
        let real_total = (sim_secs / c.speed).clamp(0.0, 60.0);
        let step_sleep = Duration::from_secs_f64(real_total / f64::from(steps));

        io.log(format!(
            "mock {} on {} (seed {})",
            req.role, req.model, c.seed
        ));
        let (pin, pout) = price(&req.model);
        let mut usage = Usage::default();
        let mut tool_calls = 0;
        for i in 0..steps {
            tokio::select! {
                () = tokio::time::sleep(step_sleep) => {}
                () = io.cancel.cancelled() => {
                    return Ok(self.outcome(AgentStatus::Cancelled, "", usage, pin, pout, i, tool_calls, sim_secs * f64::from(i) / f64::from(steps)));
                }
            }
            let frac = f64::from(i + 1) / f64::from(steps);
            usage = Usage {
                input: (tokens as f64 * 0.02 * frac) as u64,
                output: (tokens as f64 * 0.08 * frac) as u64,
                cache_creation: (tokens as f64 * 0.9 * frac) as u64,
                cache_read: (tokens as f64 * 3.0 * frac) as u64,
            };
            let tool =
                TOOLS[((unit(h, 10 + i) * TOOLS.len() as f64) as usize).min(TOOLS.len() - 1)];
            tool_calls += 1;
            io.log(tool);
            io.progress(usage, cost_of(&usage, pin, pout), tool_calls);
            if infra_error && i == steps / 2 {
                bail!("mock: simulated infrastructure error (connection reset)");
            }
            if timed_out && i == steps / 2 {
                io.log("mock: simulating a session that never ends");
                return Ok(self.outcome(
                    AgentStatus::TimedOut,
                    "",
                    usage,
                    pin,
                    pout,
                    i + 1,
                    tool_calls,
                    req.timeout.as_secs_f64(),
                ));
            }
        }

        // What the session leaves behind.
        let mut text = String::new();
        let mut status = AgentStatus::Ok;
        let mut detail = None;
        match req.role.as_str() {
            "author" => {
                let run_dir = req.cwd.parent().unwrap_or(&req.cwd);
                tokio::fs::write(
                    run_dir.join("ticket-out.md"),
                    format!("# Ticket (mock author)\n\nGenerated by {}.\n", req.cell_id),
                )
                .await?;
                text.push_str("Ticket written.");
            }
            "reviewer" => {
                let outcome = tokio::fs::read_to_string(req.cwd.join(OUTCOME_FILE))
                    .await
                    .unwrap_or_default();
                let broken = outcome.trim() != "pass";
                let invalid = if broken {
                    unit(h, 4) < 0.9
                } else {
                    unit(h, 4) < c.review_invalid_rate * 0.3
                };
                let blocking = if invalid {
                    1 + (unit(h, 5) * 2.0) as u32
                } else {
                    0
                };
                text = format!(
                    "Reviewed.\nVERDICT: {}\nBLOCKING: {blocking}",
                    if invalid { "INVALID" } else { "VALID" }
                );
                let run_dir = req.cwd.parent().unwrap_or(&req.cwd);
                let tickets = run_dir.join("tickets");
                tokio::fs::create_dir_all(&tickets).await.ok();
                let name = req.cell_id.split("__").next().unwrap_or("task");
                let mut f = tokio::fs::read_to_string(tickets.join(format!("{name}.Review.md")))
                    .await
                    .unwrap_or_default();
                f.push_str(&format!("\n## Round {}\n{text}\n", req.round));
                tokio::fs::write(tickets.join(format!("{name}.Review.md")), f).await?;
            }
            _ => {
                // coder or fixer
                let rate = c
                    .method_pass_rate
                    .get(method)
                    .copied()
                    .unwrap_or(c.pass_rate);
                let pass = if req.role == "fixer" {
                    unit(h, 6) < 0.85
                } else {
                    unit(hcell, 7) < rate
                };
                tokio::fs::write(
                    req.cwd.join(OUTCOME_FILE),
                    if pass { "pass" } else { "fail" },
                )
                .await?;
                let run_dir = req.cwd.parent().unwrap_or(&req.cwd);
                let name = req.cell_id.split("__").next().unwrap_or("task");
                let comments = run_dir.join("tickets").join(format!("{name}.comments.md"));
                let words =
                    (40.0 + 200.0 * unit(h, 8) * if method == "old" { 1.5 } else { 0.5 }) as usize;
                let mut body = tokio::fs::read_to_string(&comments)
                    .await
                    .unwrap_or_else(|_| "# comments\n".to_owned());
                body.push_str(&format!("\n**Done.** {}\n", vec!["word"; words].join(" ")));
                tokio::fs::create_dir_all(comments.parent().unwrap_or(run_dir))
                    .await
                    .ok();
                tokio::fs::write(&comments, body).await?;
                if !pass && unit(h, 9) < 0.25 {
                    status = AgentStatus::Failed;
                    detail = Some("error_max_turns".to_owned());
                }
                text.push_str(if pass {
                    "Fixed. Branch nf-1."
                } else {
                    "Could not finish."
                });
            }
        }
        let mut o = self.outcome(status, &text, usage, pin, pout, steps, tool_calls, sim_secs);
        o.detail = detail;
        Ok(o)
    }
}

fn cost_of(u: &Usage, pin: f64, pout: f64) -> f64 {
    // cache reads are billed at a tenth, cache writes at 1.25 times the input price
    (u.input as f64 * pin
        + u.output as f64 * pout
        + u.cache_creation as f64 * pin * 1.25
        + u.cache_read as f64 * pin * 0.1)
        / 1e6
}

impl MockAgent {
    #[expect(clippy::too_many_arguments, reason = "builds one value")]
    fn outcome(
        &self,
        status: AgentStatus,
        text: &str,
        usage: Usage,
        pin: f64,
        pout: f64,
        turns: u32,
        tool_calls: u32,
        seconds: f64,
    ) -> AgentOutcome {
        AgentOutcome {
            status,
            text: text.to_owned(),
            usage,
            cost_usd: cost_of(&usage, pin, pout),
            turns,
            tool_calls,
            seconds,
            session_id: Some("mock-session".to_owned()),
            detail: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use tokio_util::sync::CancellationToken;

    fn req(dir: &std::path::Path, cell: &str, role: &str) -> AgentRequest {
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        AgentRequest {
            cell_id: cell.into(),
            role: role.into(),
            round: 1,
            attempt: 1,
            model: "sonnet".into(),
            prompt: String::new(),
            system_append: None,
            cwd: repo,
            add_dirs: vec![],
            max_turns: None,
            max_budget_usd: None,
            allowed_tools: vec![],
            disallowed_tools: vec![],
            permission_mode: String::new(),
            effort: None,
            timeout: Duration::from_secs(600),
            log_path: PathBuf::new(),
            env: BTreeMap::new(),
        }
    }

    fn fast() -> MockCfg {
        MockCfg {
            speed: 1e9,
            error_rate: 0.0,
            timeout_rate: 0.0,
            ..MockCfg::default()
        }
    }

    fn io() -> (
        AgentIo,
        tokio::sync::mpsc::UnboundedReceiver<super::super::Signal>,
    ) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        (
            AgentIo {
                cancel: CancellationToken::new(),
                signals: tx,
            },
            rx,
        )
    }

    #[tokio::test]
    async fn same_seed_same_story() {
        let (io, _rx) = io();
        let mut seen = Vec::new();
        for _ in 0..2 {
            let d = tempfile::tempdir().unwrap();
            let o = MockAgent::new(fast())
                .run(&req(d.path(), "t__old__sonnet__r1", "coder"), &io)
                .await
                .unwrap();
            seen.push((
                o.usage,
                o.seconds.to_bits(),
                std::fs::read_to_string(d.path().join("repo").join(OUTCOME_FILE)).unwrap(),
            ));
        }
        assert_eq!(seen[0], seen[1]);
    }

    #[tokio::test]
    async fn pass_rate_is_respected_over_many_cells() {
        let (io, _rx) = io();
        let mut pass = 0;
        for i in 0..200 {
            let d = tempfile::tempdir().unwrap();
            let cell = format!("t{i}__raw__sonnet__r1");
            MockAgent::new(MockCfg {
                pass_rate: 0.7,
                ..fast()
            })
            .run(&req(d.path(), &cell, "coder"), &io)
            .await
            .unwrap();
            if std::fs::read_to_string(d.path().join("repo").join(OUTCOME_FILE)).unwrap() == "pass"
            {
                pass += 1;
            }
        }
        assert!((110..170).contains(&pass), "{pass}");
    }

    #[tokio::test]
    async fn can_simulate_errors_and_timeouts() {
        let (io, _rx) = io();
        let d = tempfile::tempdir().unwrap();
        let err = MockAgent::new(MockCfg {
            error_rate: 1.0,
            ..fast()
        })
        .run(&req(d.path(), "t__raw__sonnet__r1", "coder"), &io)
        .await;
        assert!(err.is_err());
        let o = MockAgent::new(MockCfg {
            timeout_rate: 1.0,
            ..fast()
        })
        .run(&req(d.path(), "t__raw__sonnet__r1", "coder"), &io)
        .await
        .unwrap();
        assert_eq!(o.status, AgentStatus::TimedOut);
    }

    #[tokio::test]
    async fn reviewer_blocks_a_broken_cell() {
        let (io, _rx) = io();
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("repo")).unwrap();
        std::fs::write(d.path().join("repo").join(OUTCOME_FILE), "fail").unwrap();
        let mut invalid = 0;
        for i in 0..40 {
            let o = MockAgent::new(fast())
                .run(
                    &req(d.path(), &format!("t{i}__raw__sonnet__r1"), "reviewer"),
                    &io,
                )
                .await
                .unwrap();
            if o.text.contains("VERDICT: INVALID") {
                invalid += 1;
            }
        }
        assert!(invalid > 30, "{invalid}");
    }

    #[tokio::test]
    async fn stops_on_cancel() {
        let (io, _rx) = io();
        let d = tempfile::tempdir().unwrap();
        let cancel = io.cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            cancel.cancel();
        });
        let slow = MockCfg {
            speed: 0.5,
            ..fast()
        };
        let o = MockAgent::new(slow)
            .run(&req(d.path(), "t__raw__sonnet__r1", "coder"), &io)
            .await
            .unwrap();
        assert_eq!(o.status, AgentStatus::Cancelled);
    }
}
