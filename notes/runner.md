# The bench runner (`loopless bench`): design and what it takes from other runners

`loopless bench` is the autonomous form of the bench: it runs task x method x model x run cells in
parallel, scores them with the harness, and writes the numbers `report.py` writes. The
subagent form (`.claude/skills/fb-subagents`) reads the same method specs.

## What other runners do, and what we kept

Read in December 2026 from the documentation of each tool, not from running them.

| Runner | What it does | What we kept |
| --- | --- | --- |
| [Terminal-Bench](https://github.com/laude-institute/terminal-bench) | `tb run` with `--n-concurrent`; tasks in Docker with a test script and an oracle solution; a dashboard to browse runs | concurrency as one number plus per-model limits; a task validated by a reference solution (our `bench validate`) |
| [Inspect AI](https://inspect.aisi.org.uk/eval-logs.html) | one log per task; `max_samples` follows the model connection limit; `eval-retry` reuses the finished samples when ids are stable; `inspect view` follows a running eval | stable cell ids so a resume reuses finished cells; per-model concurrency; a viewer that updates while the run goes (the TUI and `loopless bench report` on a running directory) |
| [SWE-bench harness](https://www.swebench.com/SWE-bench/guides/evaluation/) | `--max_workers`, `run_id`; one directory per instance with `report.json`; an instance with no report is an error; a run id caches the first result | one directory per cell with `result.json` written last (no file, not done); errors listed apart from fails |
| [mini-swe-agent](https://mini-swe-agent.com/latest/usage/swebench/) | thread pool; `preds.json` plus one trajectory per instance; finished instances skipped unless `--redo-existing`; Ctrl-C cancels pending jobs | skip finished cells by default; a cell that was running when it stopped leaves no result, so it runs again |
| [Aider benchmark](https://github.com/Aider-AI/aider/blob/main/benchmark/README.md) | `--threads`, `--num-tests`, `--keywords`; runs inside Docker because it executes unreviewed LLM code; a stats script that works on a run in progress | selection by keyword (our task globs); a smoke run on few tests; reports computable on a run in progress; the warning about running unreviewed code |
| OpenHands benchmarks | not read: its evaluation code was not consulted for this design | nothing |

Terminal-Bench's run directory layout and resume command were not confirmed from its README, so
nothing here depends on them.

## Decisions

- **Rust, tokio.** One process, one scheduler, process groups for the agents. The agent is an
  external program; Rust only schedules, parses and scores.
- **The scores are `report.py`'s.** `scoring.rs` is a port, checked against numbers `report.py`
  printed (`tests/report_golden.rs`). The model-choice score the bench thread is building plugs
  into `Report::extra` when it lands.
- **Cells, not sessions, are the unit of resume.** A cell has up to a dozen sessions (author,
  coder, reviewer, fixer). A session is not resumable (`claude -p --resume` could, but a
  half-finished session changes what is measured), so an interrupted cell runs again from a
  fresh repository.
- **Four limits.** Cells at once; distinct tasks at once (tasks share a clone cache and some
  build directories); sessions per model (rate limits are per model); scorings at once, 1 by
  default because the harness found parallel Rust scoring flaky.
- **Infrastructure errors are not results.** A session that cannot start, an output that makes no
  sense, a missing login: retried, then recorded as `error`, left out of the scores and listed in
  the report. A session the agent failed (error, turn limit, budget) is a result.
- **A timeout is a result too.** What the agent did before the time ran out is scored.
- **Tokens.** `billable` = input + output + cache writes. Cache reads repeat the context on each
  turn and would put every real run off the anchors of the cost scale (60k to 200k). `token_basis`
  changes it; the anchors are the bench's and are not touched here. Whether subagent token
  totals and `claude -p` usage are on the same scale is not known: compare runs of one form with
  each other.

## Adding an agent (Codex, a script, anything)

Implement `agent::Agent` (`crates/factorybench/src/agent/mod.rs`):

```rust
#[async_trait]
pub trait Agent: Send + Sync {
    fn name(&self) -> &str;
    async fn run(&self, req: &AgentRequest, io: &AgentIo) -> Result<AgentOutcome>;
}
```

`AgentRequest` has the rendered prompt, the text to append to the system prompt, the working
directory, the model, the limits (turns, budget, timeout), the tools and the log path. Return an
`AgentOutcome` with the status, the final text, the usage and cost if the tool reports them,
the turns and tool calls. Report progress and log lines through `io` so the UI shows them, and
stop (kill the process group, `agent/proc.rs` does it) when `io.cancel` fires. `Err` means the
infrastructure failed and the cell may be retried; a session that the agent failed is
`Ok` with `AgentStatus::Failed`. Then add a variant to `AgentKind` and a line in
`runner::agent_for`. `agent/claude.rs` is the model to follow: a pure function builds the
arguments, a pure function parses the output, both tested on fixtures.

For OpenAI's Codex CLI, the likely shape is `codex exec` with its JSON event output, read the same
way. It was not checked here.

## Workspace

`Workspace` is the other seam: `BenchWorkspace` drives `bench prepare` and `bench score` (clone at
the base commit without upstream history, hidden tests in a private pack), `MockWorkspace` scores
what the mock agent leaves. A containerised workspace (run the agent in Docker, as Terminal-Bench
and the SWE-bench harness do) would be a third implementation; it is not written. Until then, an
agent with `acceptEdits` and the allowed tools of the method can still run any command in the
repository, and a task's setup runs `npm ci` and the like: run real benchmarks in a throwaway
machine or container you do not mind losing.
