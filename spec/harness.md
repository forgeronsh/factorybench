# The harness (`loopless`) and the run request (`loopless.run/0`)

`loopless` takes one item (spec/item.md), runs any agent command on it in a prepared git
workspace, observes from outside (clock, repository, check command, optional agent stream), and
writes one session report (`loopless.session/0`, spec/session-report.md). The agent is never
asked to report or to call anything. Schema of the request: `schema/run.schema.json`. Examples:
`examples/valid/run-*.json`, `examples/invalid/run-*.json`. `loopless bench` builds one run request per
cell and reads the report back.

## Commands

```text
loopless run ITEM --agent CMD [--repo PATH|URL] [--check CMD] [--overlay PATH]
             [--workspace worktree|full|shallow] [--dir DIR] [--out DIR] [--timeout S]
             [--usage NAME] [--stdin none|item-json|item-md] [--require-ready] [--keep]
loopless run --request RUN.json
loopless prepare ITEM [--repo PATH|URL] --workspace MODE --dir DIR
loopless validate FILE
loopless item new --id ID --title T --intention TEXT --repo URL --base SHA
             [--criterion TEXT [--proof-command CMD | --proof-observe TEXT]]...
             [--check CMD] [--group REF] [--out FILE]
loopless item check FILE
```

- `run` with flags builds the same `loopless.run/0` object as `--request`, with
  `agent.command = ["sh", "-c", CMD]`, and writes it as `run.json` (H3). Default `--out`:
  `./loopless-out/<item id>-<UTC time>`.
- `prepare` makes the workspace only and prints one JSON line: `mode`, `dir`, `base_sha`,
  `head_sha`, `prep_s`, `git_mb`, `commits_at_start`.
- `validate` picks the schema from the file's `schema` field (item, run, event, session); a
  `.jsonl` file is checked line by line.
- `item new` writes an item and prints its gate (I10); it writes a not-ready item too.
- `item check` validates the item and prints its gate.

## A run, in order

1. Read and validate the request and the item (exit 2). Evaluate the gate; refuse with exit 3 if
   `require_ready` and not ready.
2. With `from`: backend `transition ID active` (spec/adapters.md, A13).
3. Prepare the workspace (exit 4 on failure); record `prep_s`.
4. Write `item.json` and `item.md` to the out directory. Start `agent.command` with the
   workspace as working directory, in its own process group, with the environment of H10 and the
   stdin chosen. The clock starts.
5. Observe the working tree from outside while the agent runs (snapshots, as `proto/fh.py`
   does). Phases are derived as spec/session-report.md defines them.
6. On exit, timeout or interrupt, stop the group (H6).
7. Measure the change (H7); write `diff.patch`.
8. Run the proofs (I11), then the closing check (H1, H2), then the leak check (H14).
9. Run the usage extractor on the raw stdout (spec/adapters.md, A3).
10. With `from`: backend `link`, then `transition` as `from.close` says.
11. Write `run.json`, then `report.json` last (H9).

## Environment given to the agent (H10)

| Name | Value |
| --- | --- |
| `LOOPLESS_ITEM` | Path of `item.json`, the exact bytes of the item. |
| `LOOPLESS_ITEM_MD` | Path of `item.md`, the fixed rendering (spec/item.md). |
| `LOOPLESS_WORKDIR` | The workspace root, also the working directory. |
| `LOOPLESS_BASE` | The commit id `HEAD` points at when the agent starts. |
| `LOOPLESS_MAX_TURNS`, `LOOPLESS_BUDGET_USD`, `LOOPLESS_TIMEOUT_S` | The limits of the run request, when set. The agent applies them itself (a script passes them to its own flags). The harness enforces the timeout, and with a Claude stream also kills the agent past `max_turns`; it cannot enforce the budget. `limits.enforced` in the report says which. A limit exceeded is flagged (`limit_exceeded`, `turn_limit_killed`), and with no usage adapter `limit_unverified`. |

With `agent.env: "inherit"` the rest is the harness's environment, minus any other `LOOPLESS_`
name. With `"clean"` it is `PATH`, `HOME`, `LANG`, `TERM`, `TMPDIR`, plus `agent.pass`. The agent
is never given the run request, the closing check, the overlay path, the out directory's later
files, or backend credentials.

## Out directory

| File | When | Content |
| --- | --- | --- |
| `report.json` | always, last | `loopless.session/0`. Its absence means the run did not finish. |
| `run.json` | after the agent exits | The effective run request, defaults filled in. |
| `item.json`, `item.md` | at start | What the agent was given. |
| `stdout.raw` | if `keep_raw` (default) | The agent's stdout, byte for byte. |
| `stderr.log` | always | The last 64 KiB of the agent's stderr. |
| `events.jsonl` | if any event | `loopless.event/0` lines. |
| `diff.patch` | if the tree changed | Base to final tree, untracked files included. |
| `proofs.jsonl` | if any proof | One line per criterion (I11). |
| `check.log` | if a check ran | The last 64 KiB of its output. |
| `harness.log` | always | The harness's own log. |

## Exit codes (H8)

| Code | Meaning |
| --- | --- |
| 0 | A session ran and `report.json` is written. Whatever the agent did: a failed agent, a timeout or a failed check is a result inside the report, not a harness error. |
| 1 | `validate` or `item check`: not valid, or not ready. |
| 2 | Usage error: bad flags, invalid request or item, unknown schema version (H11). No session. |
| 3 | `require_ready` and the item is not ready. No session, no report. |
| 4 | Infrastructure: the workspace could not be made, the agent could not start, the base is missing, or the extractor's claim is `infra` (A7). A report is written when the out directory allows it. A caller may retry (`loopless bench` does). |
| 5 | Interrupted (SIGINT or SIGTERM to the harness). The agent is stopped; a report is written. |

The agent's exit code is never the harness's exit code: it is `outcome.exit_code` in the report.

## What the harness never does

- Prompt the agent: it adds no text, role or instruction. The item and its fixed rendering are
  all it gives (H13).
- Parse natural language: not the agent's answer, not the ticket. The gate is structural (I10).
- Treat what the agent says as success. Success evidence is the check, the proofs and the
  repository (A7).
- Merge, push, open a pull request, or talk to CI.
- Retry the agent. A caller decides.
- Write to the tracker except through the backend verbs at start and end (A13).
- Fetch `refs`, resolve `group`, or put hidden content in the workspace during the session.

## Rules JSON Schema cannot express

- **H1** The closing check runs after the agent's whole process group has exited or been
  killed, never while it runs.
- **H2** The overlay (hidden tests) is outside the workspace and outside every directory the
  agent is given, and is named in nothing the agent receives. It is applied after the change is
  measured, to a copy of the final workspace, or in place when the workspace is not reused.
  `run.check.overlay` inside `workspace.dir` (or the reverse) is refused.
- **H3** The run request is never shown to the agent. `run.json` is written after the agent
  exits. `out` is not inside the workspace.
- **H4** Workspace modes, below: what history each one exposes.
- **H5** Default mode: `worktree` when the repository is a local clone that contains the base,
  `full` otherwise. A benchmark sets the mode explicitly.
- **H6** Stop: SIGTERM to the process group, `grace_s` (default 5), then SIGKILL to what is left
  (as `crates/loopless/src/agent/proc.rs`). What the agent left before a timeout is measured
  and checked: a timeout is a result.
- **H7** The change is measured without touching the agent's index, refs or files (for example
  with a temporary index file): tree at start, tree at end, commits since base.
- **H8** Exit codes, above.
- **H9** `report.json` is written last, by rename, so it is complete or absent.
- **H10** Environment, above.
- **H11** A consumer refuses a document whose `schema` has an unknown name or major version.
  Version `0` may change without notice; it is pinned in every report.
- **H12** `isolation` is recorded, never verified. `external` is the caller's statement that the
  agent ran where it cannot read the overlay (container, other user, mount namespace).
- **H13** The harness adds nothing to `agent.command`, and nothing to stdin beyond the chosen
  item form.
- **H14** After the check, the harness compares the workspace with the overlay files by content
  (as `bench leak-check` does) and records `clean`, `leak` or `not_run` in the report's
  `flags.leak_check`.

## Keeping the check's tests from the agent: what holds without a sandbox

With `isolation: none` the agent runs as the same user, on the same filesystem, as the harness.
It can read any file that user can read, including the overlay and the harness's own command
line (`/proc/<pid>/cmdline`). So H2 and H3 guarantee that the hidden tests are **not given and
not present**: absent from the workspace during the session, named in nothing the agent
receives, applied only after the agent is gone. They do not guarantee that the agent **cannot**
find them. What the harness adds is detection after the fact (H14), and a record of the claim
(H12). Prevention needs a boundary the agent cannot cross: a container without the overlay
mounted, a separate OS user without read access, or a namespace. `loopless bench` runs benchmarks with
`isolation: none` today and keeps the hidden pack outside the run directory (`bench prepare`
refuses a run directory inside the repository); the same limit applies to it.

## Workspace modes (H4)

| Mode | How | History the agent sees | Agent commits land in |
| --- | --- | --- | --- |
| `worktree` | `git worktree add --detach DIR BASE` from a local clone | Everything in that clone: ancestors, descendants of base, other branches | The source clone's object store and refs |
| `full` | `git init`, then `git fetch URL BASE` without depth, checkout | Ancestors of base only | The workspace |
| `shallow` | `git init`, then `git fetch --depth 1 URL BASE`; or a history-free re-init of the base tree | The base tree only | The workspace |

The mode is recorded as `workspace.mode` in the report. Consequences:

- `worktree` exposes the future when the clone holds it: never use it for a benchmark whose fix
  is a later commit of the same repository. It is the factory mode, where the base is the tip.
- `full` must not be a plain `git clone`: that brings every branch, and a later fix with it.
  Fetching the base commit by id brings its ancestors only (the server must allow fetching by
  id; a local path and GitHub do; others are not checked).
- The re-init form of `shallow` is what `bench prepare` does (copy the tree, new repository, one
  commit, anti-leak). Its `HEAD` is not `repo.base`: the report keeps `repo.base` as
  `workspace.base_sha` and adds a warning `base_rewritten` with the new id.

Evidence (`workspace-clone-bench.csv`, one machine, one run per cell, cold clone over the
network):

| Repository (commits) | full | depth 1 | worktree | git dir full / depth 1 |
| --- | --- | --- | --- | --- |
| ufo (371) | 0.93 s | 0.51 s | 0.014 s | 2 / 1 MB |
| fd (2056) | 0.72 s | 0.45 s | 0.016 s | 4 / 1 MB |
| vue (6199) | 5.05 s | 0.91 s | 0.065 s | 55 / 2 MB |

Limits: one sample each; the worktree time excludes the first clone it reuses; the
ancestors-only `full` above was not measured (the bench timed a plain clone); dependency setup
(`npm ci` and the like, up to 600 s in `tasks/*/task.json`) was not measured and likely
dominates all of these.

`history-runs.csv` asked whether history helps the agent: task H needs it (restore the display
from before a refactor commit), task A does not. Full history: 3/3 runs passed the hidden tests;
depth 1: 3/3 passed. On task H, depth 1 used 4 tool calls instead of 3 and 70.8k to 71.2k tokens
instead of 70.6k. Limits: a synthetic 26-commit repository, one or two runs per cell, one model
setting. No effect on success was seen; none can be excluded. Hence history is a recorded
choice, not a fixed rule.

## Mapping from factorybench

Per cell, `loopless bench` writes the item (spec/item.md, Mapping), renders its method prompt to a file in
the cell directory, and writes a run request: `run_id` = cell id, `workspace.mode: "shallow"`
(the re-init of `bench prepare`), `agent.command` = the `claude -p` line of `agent/claude.rs`
reading that prompt file, `agent.usage: "claude-stream-json"`, `check.command` = `hidden_cmd`,
`check.overlay` = the task's hidden test patch or files, `limits` from the role. The method
(roles, review rounds) stays in `loopless bench`: a cell with a reviewer is several runs on one workspace,
which this version does not describe (Not proven).

## Not proven

- No `loopless` binary exists. `proto/fh.py` implements `run`, `prepare` and an intake gate on
  the files backend and an Odoo simulation; everything else here is specified, not run.
- The ancestors-only `full` fetch and its cost were not measured.
- Phase precision depends on the snapshot interval; not measured (spec/metrics.md).
- Multi-stage methods (author, coder, reviewer on one workspace) do not map onto one run yet.
- Proof commands run in the workspace before the check and may leave build files in it; whether
  that disturbs checks was not tested.
- Nothing here stops a determined agent from reading the overlay without a sandbox (see above).
