# Adapters: agents and backends (`loopless.event/0`)

Two plug-in points, both outside the agent's loop. An agent adapter says how a command is run
and, optionally, how its stdout is read. A backend says where items come from and where results
go. Neither may ask the agent to do anything: the loop stays raw. Schema of the optional event
line: `schema/event.schema.json` (`$defs/extract` is the extractor's output). Examples:
`examples/valid/event-*.json`, `examples/invalid/event-*.json`.

## A. Agent adapter

An agent adapter is two things:

1. **A command** (`agent.command`, an argv). The harness runs it as is (A1). Model, turns,
   budget, tools, permissions and instruction files are flags inside it: the harness does not
   know them.
2. **An optional usage extractor** (`agent.usage`): a pure function from the raw stdout bytes to
   usage, a claim, and events.

### Mapping from the `Agent` trait (`crates/factorybench/src/agent/mod.rs`)

| `loopless bench` | loopless |
| --- | --- |
| `AgentRequest.prompt`, `system_append`, `model`, `max_turns`, `max_budget_usd`, tools, `permission_mode`, `effort`, `add_dirs` | Inside `agent.command` (for `claude`, the arguments `build_args` makes). The prompt is a file the command reads; the harness does not render it. |
| `cwd` | The workspace, `LOOPLESS_WORKDIR`. |
| `timeout` | `limits.timeout_s`; stop as `proc.rs` (H6). |
| `log_path` | `stdout.raw` in the out directory. |
| `env` | `agent.env`, `agent.pass`. |
| `io.cancel` | SIGINT or SIGTERM to the harness (exit 5). |
| `io.progress`, `Signal::Log` | No equivalent in the contract. A harness may run the extractor on the stdout so far for display (A3 makes that safe); nothing depends on it. |
| `AgentOutcome.usage`, `cost_usd`, `turns`, `tool_calls` | `extract.usage`, copied to the report's `usage`. |
| `AgentOutcome.status`, `detail` | `extract.claim`: recorded as what the agent said, never as success (A7). |
| `AgentOutcome.text` | Not read. It stays in `stdout.raw`. |
| `Err` (infrastructure) vs `Ok(Failed)` | Exit 4 vs exit 0 (H8). `claude.rs` `is_auth_failure` becomes claim `infra`. |

### Usage extractor contract

Input: the agent's stdout, as bytes, possibly not UTF-8, possibly cut in the middle of a line (a
timeout or a kill). Output: one `extract` object (`event.schema.json#/$defs/extract`):

- `usage` (required): the `usage` object of `loopless.session/0`, one definition for both. Each
  metric is `null` or `{"value", "source"}`; a value read in the stream is `reported`, a value
  computed from other values (sums, a price table) is `derived`.
- `claim` (optional): `status` `ok`, `failed` or `infra`, and a short `detail` (for `claude`, the
  `result` subtype such as `error_max_turns`).
- `events` (optional): `loopless.event/0` objects, each with the `line` it came from.

An extractor is a built-in name or an argv. An external extractor reads the bytes on stdin and
writes the JSON object on stdout.

Built-ins:

- **`none`**: every metric `null`, no claim, no events. The default. The agent is still fully
  observed from outside (clock, repository, check).
- **`claude-stream-json`** (`claude -p --output-format stream-json --verbose`), the logic of
  `agent/claude.rs`, source `claude-stream-json/1`:
  - From the last `type: result` line: `usage.input_tokens` to `tokens_in`, `output_tokens` to
    `tokens_out`, `cache_creation_input_tokens` to `cache_write`, `cache_read_input_tokens` to
    `cache_read`, `total_cost_usd` to `cost_usd`, `num_turns` to `turns`, all `reported`.
  - `tool_calls`: the count of `tool_use` blocks in `assistant` lines, `derived`.
  - No `result` line: tokens summed over `assistant` lines, one usage per message id (a message
    repeats its usage over several lines), `derived`; `cost_usd` and `turns` `null`.
  - Claim: `ok` when `subtype` is `success` and `is_error` is false; `infra` on an
    authentication or credit failure with zero cost (as `is_auth_failure`); `failed` otherwise,
    with the subtype as detail; no claim without a `result` line.
  - Events: `system/init` gives `start`, each `tool_use` gives `tool` with its name, `result`
    gives `usage` then `end`. Other lines give nothing.

### Rules (agent)

- **A1** The harness runs `agent.command` exactly, adding no argument.
- **A2** Unknown is `null`, never `0`. An extractor that cannot read a value leaves it `null`.
- **A3** An extractor is pure and total: same bytes, same output; no network, no file, no clock;
  it accepts a truncated last line; it never fails. If an external extractor exits non-zero or
  prints something invalid, the harness uses `none` and adds a warning `extractor_failed`.
- **A4** An extractor is named `name/version`; the version changes when its output for the
  same bytes changes. It is tested on recorded streams, as `crates/factorybench/tests/fixtures/
  claude/` does (those fixtures are written from the documentation, not recorded).
- **A5** Events keep stdout order; `line` is the 0-based index of the line read.
- **A6** `t` is set by the harness from the arrival time of line `line`, in seconds since the
  agent started; it never decreases along the file.
- **A7** A claim is never success. Only the closing check, the proofs and the repository are
  evidence. The single effect of a claim on the harness is `infra`, which gives exit 4 so that a
  caller can retry a session that never ran.

## B. Backend

A backend is where items live: a folder of files, or a tracker. The harness talks to it; the
agent never does.

### Verbs

| Verb | Input | Output | Semantics |
| --- | --- | --- | --- |
| `get` | id | one `loopless.item/0` | The item as the tracker holds it now. Exit 1 if the id is unknown. |
| `ready` | none | JSON array of ids | Items whose category is `ready`. |
| `transition` | id, category, optional attention text | none | Set the category, append an event. Idempotent. |
| `link` | id, URL or path, short text | none | Attach the result (the report, a branch) and append an event. Idempotent. |

Categories: `triage`, `ready`, `active`, `done`, `dropped`, plus an `attention` text (waiting
for a human, blocked) in `active`, as `proto/ff.py` and notes-c section 5.

A backend is built in (`files`) or a program: `PROGRAM get ID`, `PROGRAM ready`,
`PROGRAM transition ID CATEGORY [--attention TEXT]`, `PROGRAM link ID REF --text TEXT`; JSON on
stdout; exit 0 done, 1 not found, 2 usage error, other failure.

### The `files` backend

A folder `root`: `<id>.json` holds the item, `<id>.log` its events, one JSON line each:
`{"at", "actor", "kind", "text"}`, append only. The category is the last `transition` line's,
`triage` if none. `loopless item new --out root/<id>.json` creates an item; it is `ready` when it
passes the gate.

### Rules (backend)

- **A8** `get` returns a valid `loopless.item/0` whose `id` is the id asked for. Fields the
  item has no place for go under `x`.
- **A9** `transition` is idempotent: the same category twice is one change. The backend
  declares its table from categories to native states (an Odoo stage, a Linear status type); a
  native state without a category is refused, not guessed.
- **A10** `link` is idempotent and appends: the same reference twice is one link; nothing is
  rewritten.
- **A11** A backend never writes to the workspace, never requires a call from the agent, never
  puts in the item what the agent must not see (I2), and never changes the item during a run
  (I5).
- **A12** A backend failure never changes the session's outcome: it is a warning
  (`backend_failed`) in the report, and the run goes on.
- **A13** The harness calls the backend only at start (`get`, `transition active`) and at end
  (`link`, then `transition`: `done` when `from.close` is `on-pass` and the closing check passed;
  otherwise `active` with attention `review`). The report's `outcome.item_closed` says which.

### Why the harness, not the agent, writes to the tracker

In the prototype the agent called `ff` itself. `portability-runs.csv`: raw, `ff` on files and
`ff` on the Odoo simulation all passed 7/7 hidden tests in 2 runs each, at 70.0k, 70.1k to 70.2k
and 70.1k tokens: the calls are cheap but bring nothing to the work. And an agent's tracker
writes are claims: `proto/report-files-liar.json` shows a scripted agent that moved its item to
`done` with a failing check. So the tracker is written from outside, from evidence.

### Real backends

Only `files` (`proto/ff.py` `Files`) and a simulation of Odoo (`OdooSim`, sqlite with Odoo-like
task, stage and chatter tables) exist and ran. Linear, GitHub, Jira and Odoo itself are mapped on
paper only (notes-c sections 6 and 7): the four verbs fit their APIs as read, with known losses
(Odoo has no state categories, GitHub has open and closed only, Linear's agent sessions are not
used).

## Not proven

- No extractor besides the prototype's `parse_stream` has run against a real stream here;
  `claude-stream-json` is specified from `agent/claude.rs`, whose fixtures are written from the
  documentation, not recorded.
- Codex, Gemini CLI, Cursor and OpenCode extractors: not written; their stream formats come from
  their documentation or third parties (notes-e section 4) and change often.
- The backend program protocol was not implemented; only the two prototype backends ran, in
  process.
- That four verbs suffice for a real tracker (permissions, rate limits, webhooks) is not tested.
- Whether writing the tracker from outside changes anything for the people who read it is not
  measured.
