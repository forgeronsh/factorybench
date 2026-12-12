//! `claude -p`: Claude Code in headless mode.
//!
//! Command line from the official documentation (code.claude.com/docs/en/headless and
//! cli-reference): `-p` reads the prompt on stdin, `--output-format stream-json --verbose`
//! gives one JSON event per line, the last of type `result` holds the cost and the usage. The
//! parser is tested on fixtures (`tests/fixtures/claude/`) written from the documented
//! schema: they are not recordings, see the README there.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Result, bail};
use async_trait::async_trait;
use serde_json::Value;

use super::proc::{self, ProcSpec};
use super::{Agent, AgentIo, AgentOutcome, AgentRequest, AgentStatus, Usage};
use crate::config::ClaudeCfg;

pub struct ClaudeAgent {
    cfg: ClaudeCfg,
}

impl ClaudeAgent {
    pub fn new(cfg: ClaudeCfg) -> Self {
        Self { cfg }
    }
}

/// The arguments after the program name. The prompt is not among them: it goes on stdin, so
/// that its length is no limit. `system_file` is the file holding the text to append to the
/// system prompt.
pub fn build_args(cfg: &ClaudeCfg, req: &AgentRequest, system_file: Option<&str>) -> Vec<String> {
    let mut a: Vec<String> = ["-p", "--output-format", "stream-json", "--verbose"]
        .map(str::to_owned)
        .to_vec();
    let mut flag = |name: &str, value: String| {
        a.push(name.to_owned());
        a.push(value);
    };
    flag("--model", req.model.clone());
    if let Some(e) = &req.effort {
        flag("--effort", e.clone());
    }
    if let Some(n) = req.max_turns {
        flag("--max-turns", n.to_string());
    }
    if let Some(b) = req.max_budget_usd {
        flag("--max-budget-usd", format!("{b}"));
    }
    let allowed = if req.allowed_tools.is_empty() {
        &cfg.allowed_tools
    } else {
        &req.allowed_tools
    };
    if !allowed.is_empty() {
        flag("--allowedTools", allowed.join(","));
    }
    if !req.disallowed_tools.is_empty() {
        flag("--disallowedTools", req.disallowed_tools.join(","));
    }
    flag("--permission-mode", req.permission_mode.clone());
    if let Some(f) = system_file {
        flag("--append-system-prompt-file", f.to_owned());
    }
    for d in &req.add_dirs {
        flag("--add-dir", d.to_string_lossy().into_owned());
    }
    if cfg.bare {
        a.push("--bare".to_owned());
    }
    if !cfg.persist_sessions {
        a.push("--no-session-persistence".to_owned());
    }
    a.extend(cfg.extra_args.iter().cloned());
    a
}

/// What the stream said, line after line.
#[derive(Debug, Default)]
pub struct StreamState {
    pub session_id: Option<String>,
    pub model: Option<String>,
    pub tool_calls: u32,
    /// Usage per assistant message id: a message arrives in several events that repeat its usage.
    live: BTreeMap<String, Usage>,
    pub result: Option<ResultMsg>,
}

#[derive(Debug, Clone)]
pub struct ResultMsg {
    pub subtype: String,
    pub is_error: bool,
    pub text: String,
    pub turns: u32,
    pub duration_ms: f64,
    pub cost_usd: f64,
    pub usage: Usage,
}

fn u(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

fn usage_of(v: &Value) -> Usage {
    Usage {
        input: u(v, "input_tokens"),
        output: u(v, "output_tokens"),
        cache_creation: u(v, "cache_creation_input_tokens"),
        cache_read: u(v, "cache_read_input_tokens"),
    }
}

impl StreamState {
    /// Reads one line. Returns a short text for the log pane, if the line has one.
    pub fn feed(&mut self, line: &str) -> Option<String> {
        let v: Value = serde_json::from_str(line).ok()?;
        if let Some(s) = v.get("session_id").and_then(Value::as_str) {
            self.session_id.get_or_insert_with(|| s.to_owned());
        }
        match v.get("type").and_then(Value::as_str)? {
            "system" => match v.get("subtype").and_then(Value::as_str) {
                Some("init") => {
                    self.model = v.get("model").and_then(Value::as_str).map(str::to_owned);
                    Some(format!(
                        "session started ({})",
                        self.model.as_deref().unwrap_or("?")
                    ))
                }
                Some("api_retry") => Some(format!(
                    "api retry {} ({})",
                    v.get("attempt").and_then(Value::as_u64).unwrap_or(0),
                    v.get("error").and_then(Value::as_str).unwrap_or("?")
                )),
                _ => None,
            },
            "assistant" => {
                let msg = v.get("message")?;
                if let (Some(id), Some(us)) =
                    (msg.get("id").and_then(Value::as_str), msg.get("usage"))
                {
                    self.live.insert(id.to_owned(), usage_of(us));
                }
                let mut shown = None;
                for block in msg
                    .get("content")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    match block.get("type").and_then(Value::as_str) {
                        Some("tool_use") => {
                            self.tool_calls += 1;
                            let name = block.get("name").and_then(Value::as_str).unwrap_or("?");
                            let input = block.get("input");
                            let arg = input
                                .and_then(|i| {
                                    ["command", "file_path", "pattern", "path"]
                                        .iter()
                                        .find_map(|k| i.get(*k).and_then(Value::as_str))
                                })
                                .unwrap_or("");
                            shown = Some(format!("{name} {}", crate::text::clip(arg, 90)));
                        }
                        Some("text") => {
                            let t = block.get("text").and_then(Value::as_str).unwrap_or("");
                            let first = t.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
                            shown.get_or_insert_with(|| crate::text::clip(first, 100));
                        }
                        _ => {}
                    }
                }
                shown
            }
            "result" => {
                self.result = Some(ResultMsg {
                    subtype: v
                        .get("subtype")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    is_error: v.get("is_error").and_then(Value::as_bool).unwrap_or(false),
                    text: v
                        .get("result")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    turns: u32::try_from(u(&v, "num_turns")).unwrap_or(0),
                    duration_ms: v.get("duration_ms").and_then(Value::as_f64).unwrap_or(0.0),
                    cost_usd: v
                        .get("total_cost_usd")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0),
                    usage: v.get("usage").map(usage_of).unwrap_or_default(),
                });
                Some("session ended".to_owned())
            }
            _ => None,
        }
    }

    /// Usage so far, from the assistant messages.
    pub fn usage_so_far(&self) -> Usage {
        let mut t = Usage::default();
        for u in self.live.values() {
            t.add(u);
        }
        t
    }
}

/// True when a result says the account cannot run at all: it is no verdict on the agent.
fn is_auth_failure(r: &ResultMsg) -> bool {
    let t = r.text.to_lowercase();
    r.is_error
        && r.cost_usd == 0.0
        && [
            "invalid api key",
            "please run /login",
            "authentication",
            "credit balance",
            "not logged in",
        ]
        .iter()
        .any(|k| t.contains(k))
}

/// The outcome of a finished stream, or why there is none.
pub fn finish(
    state: &StreamState,
    exit_code: Option<i32>,
    stderr: &str,
    seconds: f64,
) -> Result<AgentOutcome> {
    let Some(r) = &state.result else {
        bail!(
            "claude ended (exit {}) without a result event: {}",
            exit_code.map_or("none".to_owned(), |c| c.to_string()),
            crate::text::clip(stderr.trim(), 300)
        );
    };
    if is_auth_failure(r) {
        bail!("claude cannot run: {}", r.text);
    }
    let failed = r.is_error || r.subtype != "success";
    Ok(AgentOutcome {
        status: if failed {
            AgentStatus::Failed
        } else {
            AgentStatus::Ok
        },
        text: r.text.clone(),
        usage: r.usage,
        cost_usd: r.cost_usd,
        turns: r.turns,
        tool_calls: state.tool_calls,
        seconds: if r.duration_ms > 0.0 {
            r.duration_ms / 1000.0
        } else {
            seconds
        },
        session_id: state.session_id.clone(),
        detail: failed.then(|| r.subtype.clone()),
    })
}

#[async_trait]
impl Agent for ClaudeAgent {
    fn name(&self) -> &str {
        "claude"
    }

    fn describe(&self, req: &AgentRequest) -> Option<Vec<String>> {
        let mut v = vec![self.cfg.binary.clone()];
        v.extend(build_args(
            &self.cfg,
            req,
            req.system_append.as_ref().map(|_| "<system.md>"),
        ));
        Some(v)
    }

    async fn run(&self, req: &AgentRequest, io: &AgentIo) -> Result<AgentOutcome> {
        let system_file: Option<PathBuf> = match &req.system_append {
            Some(text) => {
                let p = req.log_path.with_extension("system.md");
                if let Some(d) = p.parent() {
                    tokio::fs::create_dir_all(d).await?;
                }
                tokio::fs::write(&p, text).await?;
                Some(p)
            }
            None => None,
        };
        let args = build_args(
            &self.cfg,
            req,
            system_file.as_ref().map(|p| p.to_string_lossy()).as_deref(),
        );
        let mut env = self.cfg.env.clone();
        env.extend(req.env.clone());
        if let Some(d) = req.log_path.parent() {
            tokio::fs::create_dir_all(d).await?;
        }
        let mut raw = String::new();
        let mut state = StreamState::default();
        let started = Instant::now();
        let spec = ProcSpec {
            program: &self.cfg.binary,
            args: &args,
            cwd: &req.cwd,
            env: &env,
            stdin: Some(req.prompt.clone()),
            timeout: req.timeout,
        };
        let res = proc::run(spec, &io.cancel, |line| {
            raw.push_str(line);
            raw.push('\n');
            if let Some(shown) = state.feed(line) {
                io.log(shown);
            }
            let cost = state.result.as_ref().map_or(0.0, |r| r.cost_usd);
            io.progress(state.usage_so_far(), cost, state.tool_calls);
        })
        .await?;
        tokio::fs::write(&req.log_path, &raw).await.ok();
        let seconds = started.elapsed().as_secs_f64();
        let usage = state
            .result
            .as_ref()
            .map_or_else(|| state.usage_so_far(), |r| r.usage);
        let partial = |status| AgentOutcome {
            status,
            text: String::new(),
            usage,
            cost_usd: state.result.as_ref().map_or(0.0, |r| r.cost_usd),
            turns: state.result.as_ref().map_or(0, |r| r.turns),
            tool_calls: state.tool_calls,
            seconds,
            session_id: state.session_id.clone(),
            detail: None,
        };
        if res.cancelled {
            return Ok(partial(AgentStatus::Cancelled));
        }
        if res.timed_out {
            return Ok(partial(AgentStatus::TimedOut));
        }
        finish(&state, res.exit_code, &res.stderr_tail, seconds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn req() -> AgentRequest {
        AgentRequest {
            cell_id: "c".into(),
            role: "coder".into(),
            round: 1,
            attempt: 1,
            model: "sonnet".into(),
            prompt: "work".into(),
            system_append: Some("rules".into()),
            cwd: PathBuf::from("/tmp"),
            add_dirs: vec![PathBuf::from("/plugin")],
            max_turns: Some(40),
            max_budget_usd: Some(2.5),
            allowed_tools: vec!["Read".into(), "Edit".into()],
            disallowed_tools: vec![],
            permission_mode: "acceptEdits".into(),
            effort: Some("high".into()),
            timeout: Duration::from_secs(60),
            log_path: PathBuf::from("/tmp/x.log"),
            env: BTreeMap::new(),
        }
    }

    fn fixture(name: &str) -> StreamState {
        let text = std::fs::read_to_string(format!("tests/fixtures/claude/{name}.jsonl")).unwrap();
        let mut s = StreamState::default();
        for l in text.lines() {
            s.feed(l);
        }
        s
    }

    #[test]
    fn builds_the_documented_command() {
        let a = build_args(&ClaudeCfg::default(), &req(), Some("/tmp/x.system.md"));
        let joined = a.join(" ");
        assert!(joined.starts_with("-p --output-format stream-json --verbose --model sonnet"));
        for want in [
            "--effort high",
            "--max-turns 40",
            "--max-budget-usd 2.5",
            "--allowedTools Read,Edit",
            "--permission-mode acceptEdits",
            "--append-system-prompt-file /tmp/x.system.md",
            "--add-dir /plugin",
            "--no-session-persistence",
        ] {
            assert!(joined.contains(want), "missing {want} in {joined}");
        }
        assert!(!joined.contains("--bare"));
        assert!(!a.contains(&"work".to_owned()), "the prompt goes on stdin");
    }

    #[test]
    fn bare_and_persistent_sessions_are_options() {
        let cfg = ClaudeCfg {
            bare: true,
            persist_sessions: true,
            ..ClaudeCfg::default()
        };
        let a = build_args(&cfg, &req(), None);
        assert!(a.contains(&"--bare".to_owned()));
        assert!(!a.contains(&"--no-session-persistence".to_owned()));
        assert!(!a.contains(&"--append-system-prompt-file".to_owned()));
    }

    #[test]
    fn config_tools_are_the_default() {
        let mut r = req();
        r.allowed_tools.clear();
        let a = build_args(&ClaudeCfg::default(), &r, None).join(" ");
        assert!(a.contains("--allowedTools Bash,Read,Edit,Write,Glob,Grep"));
    }

    #[test]
    fn parses_a_success() {
        let s = fixture("success");
        let o = finish(&s, Some(0), "", 1.0).unwrap();
        assert_eq!(o.status, AgentStatus::Ok);
        assert_eq!(o.turns, 3);
        assert_eq!(o.tool_calls, 3);
        assert!((o.cost_usd - 0.0842).abs() < 1e-9);
        assert_eq!(o.usage.output, 281);
        assert_eq!(o.usage.cache_read, 12000);
        assert!((o.seconds - 93.5).abs() < 1e-9);
        assert!(o.text.contains("abc1234"));
        assert_eq!(
            o.session_id.as_deref(),
            Some("11111111-2222-3333-4444-555555555555")
        );
        // billable tokens leave cache reads out
        assert_eq!(
            o.usage.tokens(crate::config::TokenBasis::Billable),
            10 + 281 + 12800
        );
    }

    /// A real recording (claude 2.1.326, ts-05, raw method, sonnet), scrubbed of paths.
    #[test]
    fn parses_a_real_recording() {
        let s = fixture("real_ts05");
        let o = finish(&s, Some(0), "", 1.0).unwrap();
        assert_eq!(o.status, AgentStatus::Ok);
        assert_eq!(o.turns, 7);
        assert_eq!(o.tool_calls, 6);
        assert!((o.cost_usd - 0.2017366).abs() < 1e-9);
        assert_eq!(o.usage.output, 1926);
        assert_eq!(o.usage.cache_read, 301_926);
        assert_eq!(o.usage.cache_creation, 38_064);
        assert!(o.text.starts_with("`withoutBase` and `withBase`"));
        assert_eq!(s.model.as_deref(), Some("claude-sonnet-5-5"));
        assert_eq!(
            o.usage.tokens(crate::config::TokenBasis::Billable),
            14 + 1926 + 38_064
        );
    }

    /// In a real stream the per-message `output_tokens` are snapshots taken before the message
    /// ends: the live sum (314) is far below the final count (1926), cache reads match exactly.
    /// The live figure is a lower bound for display; the result message is the figure that counts.
    #[test]
    fn live_usage_of_a_real_stream_is_a_lower_bound() {
        let s = fixture("real_ts05");
        let live = s.usage_so_far();
        assert_eq!(live.output, 314);
        assert_eq!(live.cache_read, 301_926);
        assert!(live.output < 1926);
    }

    #[test]
    fn live_usage_counts_each_message_once() {
        let s = fixture("success");
        // msg_01A repeated twice (last wins), msg_01B once
        assert_eq!(s.usage_so_far().output, 71 + 210);
    }

    #[test]
    fn max_turns_is_a_failed_session_not_an_error() {
        let o = finish(&fixture("error_max_turns"), Some(1), "", 1.0).unwrap();
        assert_eq!(o.status, AgentStatus::Failed);
        assert_eq!(o.detail.as_deref(), Some("error_max_turns"));
        assert!(o.cost_usd > 0.0);
    }

    #[test]
    fn missing_authentication_is_an_infrastructure_error() {
        let e = finish(&fixture("auth_error"), Some(1), "", 1.0).unwrap_err();
        assert!(e.to_string().contains("cannot run"), "{e}");
    }

    #[test]
    fn no_result_event_is_an_infrastructure_error() {
        let s = StreamState::default();
        let e = finish(&s, Some(137), "killed", 1.0)
            .unwrap_err()
            .to_string();
        assert!(e.contains("137") && e.contains("killed"), "{e}");
    }

    #[test]
    fn log_lines_are_short() {
        let mut s = StreamState::default();
        let l = r#"{"type":"assistant","message":{"id":"m","content":[{"type":"tool_use","name":"Bash","input":{"command":"cargo test"}}],"usage":{"input_tokens":1,"output_tokens":2}}}"#;
        assert_eq!(s.feed(l).as_deref(), Some("Bash cargo test"));
        assert_eq!(s.feed("not json"), None);
    }

    #[tokio::test]
    async fn runs_a_fake_claude_end_to_end() {
        // A shell script that behaves like `claude -p`: reads stdin, prints a stream.
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("claude");
        let fixture = std::fs::canonicalize("tests/fixtures/claude/success.jsonl").unwrap();
        std::fs::write(
            &script,
            format!("#!/bin/sh\ncat >/dev/null\ncat {}\n", fixture.display()),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let agent = ClaudeAgent::new(ClaudeCfg {
            binary: script.to_string_lossy().into_owned(),
            ..ClaudeCfg::default()
        });
        let mut r = req();
        r.cwd = dir.path().to_path_buf();
        r.log_path = dir.path().join("logs/coder.jsonl");
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let io = AgentIo {
            cancel: tokio_util::sync::CancellationToken::new(),
            signals: tx,
        };
        let o = agent.run(&r, &io).await.unwrap();
        assert_eq!(o.status, AgentStatus::Ok);
        assert!(dir.path().join("logs/coder.system.md").exists());
        assert!(dir.path().join("logs/coder.jsonl").exists());
        let mut logs = 0;
        while let Ok(s) = rx.try_recv() {
            if matches!(s, super::super::Signal::Log(_)) {
                logs += 1;
            }
        }
        assert!(logs >= 3);
    }
}
