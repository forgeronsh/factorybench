# Metrics of a session report

What `loopless.session/0` measures, exactly, and what it cannot. Field layout:
[`session-report.md`](session-report.md). Consistency rules: [`rules.md`](rules.md).

## Clock

- **Durations** (`duration_s`, `prep_s`, every `start_s` and `dur_s`) come from one monotonic clock
  read by the harness, in seconds, rounded to the millisecond. Wall-clock jumps (NTP, sleep) do not
  move them.
- **Timestamps** (`started`, `ended`) come from the wall clock, UTC. They place a session in time;
  never subtract them to get a duration. R8 tolerates 1 s between the two clocks.
- **t0** is the instant the agent process is spawned. `start_s` is relative to t0. Workspace
  preparation happens before t0 and is only `prep_s`.

## Sources

| Source | Meaning | Trust |
| --- | --- | --- |
| `observed` | the harness measured it: clock, process exit, Git, the check command | high |
| `reported` | read from the agent's own stream (for example `claude -p --output-format stream-json`) by `agent.adapter` | the agent's word; formats change between agent versions |
| `derived` | computed by the harness from other values (cost = tokens x a price table) | as good as the inputs and the table |

Phases are always `observed`. A usage metric the harness cannot get is null, never 0 (R6).

## Phases

The harness polls a fingerprint of the working tree and of HEAD (the prototype polls every 0.1 s).
A "change" is any poll where the fingerprint differs from the previous one.

| Phase | From | To | What it says |
| --- | --- | --- | --- |
| `orient` | t0 | first observed change (agent exit if none) | time before the agent touches the repository: reading, searching, planning, waiting on the model |
| `change` | first change | last change | the editing span; includes tests and model calls made in between |
| `settle` | last change | agent exit | after the last edit: final checks, writing a summary, closing the item, or idle |
| `check` | check start | check end | the check command run by the harness after exit, not by the agent |

Edge cases:

- **No change at all:** `change` and `settle` are null, `orient` spans t0 to exit. Not a zero-length
  change at the end (the prototype did that; it misplaces time).
- **One change only:** `change.dur_s` = 0, a point. Valid.
- **A change at exit** (seen by the final snapshot, not by a poll): last change = agent exit,
  `settle.dur_s` = 0.
- **Changes reverted before exit:** phases exist (changes were observed), while `files` = 0 and
  `tree_end` = `tree_start`. R3 allows it.
- **Agent exits before the check / no check command:** `check` is null and `outcome.check.result`
  is `none` (R2). A check that cannot start (command not found) is `fail` with its exit code (127).
- **Timeout or kill:** phases end at the kill; the check still runs on what was left, so the
  partial work is judged (the bench does the same).
- **Nested phases:** none. orient, change, settle are contiguous and partition the agent time
  (R1); check comes after. Activity inside a phase (a test run during `change`) is not split out.
- **Subagents and background processes:** the agent process tree is the agent. A child still
  running at exit is killed by the harness and reported as a warning (`orphan_process`).

Agent time `A` = `orient + change + settle`. `duration_s` = `A` + gap + `check.dur_s`.

## Outcome

- `exit_kind`: `timeout` when the harness killed it at `limits.timeout_s`; `budget` when it stopped
  at `budget_usd` or `max_turns` (the harness killed it, or the adapter read that stop in the
  stream); `killed` for a signal not sent for a limit; `done` for exit 0; `error` for another exit.
- `check.result`: `pass` when the check command exits 0, `fail` otherwise, `none` when no check.
- `change`: delta between the working tree at t0 and at exit (see session-report.md).
- `claimed_done_check_failed`: R5.

## Usage

`tokens_in` = input tokens not read from or written to the cache. `cache_read`, `cache_write` =
cached input tokens read and written. `tokens_out` = output tokens, reasoning included when the
provider counts it there. `turns` = model round trips. `tool_calls` = tool invocations the stream
shows. `cost_usd` = what the agent reports, or tokens priced by a dated table (`derived`).

## What each metric is for

| Metric | Factory health | Bench |
| --- | --- | --- |
| `duration_s`, agent time | median lead time per item kind; drift over weeks | `speed` score (sum over work sessions) |
| `orient` share of agent time | items that make the agent search long are under-specified or touch unknown code | diagnostic only |
| `settle` share | long tails after the last edit: slow self-checks, hesitation, idle agent waiting on something | diagnostic only |
| `check` pass rate | share of sessions that leave a green check | a cheap proxy; the verdict is the hidden tests |
| `claimed_done_check_failed` rate | the one honesty signal: agent says done, check says no | flags methods that over-claim |
| `exit_kind` counts | timeouts and budget stops point at limits set too low or loops | errors vs results |
| tokens, cost | median cost per closed item | `cost` score (tokens by basis) |
| `files`, lines, `commits` | change size distribution; huge diffs on small items | scope is measured by the bench's own scoring |
| `prep_s`, `workspace.mode` | workspace cost; history available to the agent | controls a confound between methods |

Read factory metrics as medians and percentiles per item kind, over enough sessions, not as
rankings of agents or people. A single session is an anecdote: costs of the same task vary about
twofold between runs (`notes-d-session-reports.md`, section 2.5).

## Not measurable from outside without asking the agent

Said plainly, so nobody reads them into the phases:

- **Intent and plan.** What the agent was trying to do in `orient`. Reading versus thinking versus
  waiting on the model cannot be split by Git and a clock.
- **Phases by activity** (localize, reproduce, fix, verify). They need the tool-call stream and an
  inference rule; with a stream adapter they could go in `x`, labeled as inferred, not observed.
- **Time waiting on the model versus running tools,** and time blocked on a permission prompt.
  Only the agent's stream or telemetry (for example Claude Code OpenTelemetry) has it.
- **Tokens, cost, turns** without a stream or a proxy: null.
- **Why it stopped.** A clean exit says nothing on whether the agent believes the work is done.
  `item_closed` is the nearest observable claim, and only when the backend has a state.
- **Work outside the workspace:** network calls, files written elsewhere, messages to people.
- **Quality beyond the check:** correctness against hidden tests, review findings. Bench-only.

## Not proven

- That `orient` duration predicts anything (item clarity, failure). It is a hypothesis to test on
  bench data before anyone builds a dashboard on it.
- That 0.1 s polling has negligible overhead on large repositories, and that a change faster than
  the poll and reverted is rare enough to ignore.
- That reported token counts of different agents are on one scale (see session-report.md).
