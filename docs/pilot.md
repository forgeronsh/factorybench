# Pilot playbook

For an agent (or a person) that drives loopless and has nothing but this CLI. It never runs the
coding agents itself: it starts runs, reads what they say, and decides what comes next.

Every command prints one short JSON object (except `runs`, `tail` and `result`), never more than
a few hundred characters, so following a run costs the pilot's context almost nothing.

## Setup (once)

`$LOOPLESS_HOME` (default `~/.loopless`) holds:

- `items/<id>.json`: items (`spec/item.md`). An id given to `start` is looked up here, or is a path.
- `agents.toml`: named agents, `[agents.NAME]` with `argv` (the command) and optional `usage`,
  `stdin`, `check`, `overlay`, `repo`, `workspace`, `timeout`, `budget_usd`, `max_turns`,
  `blocked_exit`. The options are those of `loopless run`.
- `config.toml` (optional): `source = "NAME"` (default item source, else `file`) and
  `plugins = [...]` (plugins whose hooks get every run's events). See `docs/plugins.md`.
- `runs/<run>/`: one folder per run, written by loopless.

`examples/pilot/setup.sh` makes a ready home with a small bug and a coder and a reviewer.

## The loop

```sh
loopless start ITEM --agent coder            # -> {"run":"slug-1.coder.1","state":"running",...}
loopless wait slug-1.coder.1 --timeout 600   # blocks, then prints the status
loopless status slug-1.coder.1               # the same, without blocking
loopless tail slug-1.coder.1 -n 10           # what the agent is doing, one line each
loopless result slug-1.coder.1               # its final message, verbatim
loopless start ITEM --agent reviewer --after slug-1.coder.1
loopless stop slug-1.coder.1                 # kills the agent; the session is recorded as killed
loopless runs                                # all runs (--json for a machine)
```

`start` returns at once. It exits 0 when the run started, 3 when the item is refused (not valid
or not ready: it needs a real intention, a criterion and a proof), 2 for any other error (unknown
item, agent or plugin), with the reason on stderr.

## Reading a status

```json
{"run":"slug-1.coder.1","item":"slug-1","agent":"coder","after":null,"state":"done",
 "elapsed_s":42.1,"check":"pass","exit_kind":"done","change":{"files":1,"insertions":9,"deletions":2},
 "usage":{"tokens_in":14,"tokens_out":1926,"cost_usd":0.2},"conclusion":"...","report":"<path>"}
```

`state` is one of:

| state | meaning | what to do |
| --- | --- | --- |
| `running` | the agent is working (`elapsed_s` counts) | wait, or tail |
| `done` | exit 0 and the check passed (or there was none) | post `result`, start the reviewer |
| `unproven` | the agent said it was done but the check failed | read `conclusion`, restart or escalate |
| `blocked` | the agent exited with the item's `blocked_exit` code | a person must decide |
| `failed` | error, timeout, budget or killed | read `tail`, then restart once, not in a loop |
| `crashed` | loopless itself died; `detail` has the last error line | report it, do not retry blindly |
| `stopped` | you stopped it before it wrote a report | start again if still wanted |

`wait` exits 0 for `done`, 5 when `--timeout` ended and the run is still running, 1 for any other end.
With plugins configured, `wait` also waits for their hooks and shows `"hooks"` (delivered or failed).

## Chaining a coder then a reviewer

`--after RUN` sets `$LOOPLESS_PREV_DIR` for the new agent: the folder of the earlier run, with
its `diff.patch`, `report.json` and `stdout.raw`. The reviewer's workspace is a fresh checkout
of the item, so a reviewer agent applies the patch first (`examples/agents/review.sh` does).

## Rules for a pilot

- Start, then wait. Do not poll `tail` in a loop: one `wait --timeout` per check-in is enough.
- One restart per failure kind. A second `failed` goes to a person.
- Post `result` as the activity of the item as it is. Do not rewrite it, and do not trust a run
  that says done: `state` and `check` are the evidence, the message is not.
- Budget is per agent (`budget_usd`, `max_turns`, `timeout` in `agents.toml`). Set them: an
  unattended agent on a machine with all access is the main risk. They reach the agent as
  `LOOPLESS_MAX_TURNS`, `LOOPLESS_BUDGET_USD` and `LOOPLESS_TIMEOUT_S`; the harness kills it at the
  timeout, and past `max_turns` when it reads a Claude stream. The budget is the agent's own stop
  (`--max-budget-usd`): the report's `limits.enforced` and the warnings `limit_exceeded` and
  `limit_unverified` tell whether a limit held.
- Nothing here writes to a tracker. A pilot that reports to Linear does it itself from `status`
  and `result`, or a plugin does it from hooks.

## Giving the agent documents

An item can list `resources`: local files (a design document, a decision, a mockup image) with a
`name`, a `path` (relative to the item file's folder, or absolute), an optional `sha256` and a
one-line `note`. Before the agent starts they are copied, read only, to `<run>/resources/`,
outside the workspace so they never count as the change; the agent gets the folder in
`$LOOPLESS_RESOURCES` and the list in its item text. Nothing is fetched from a network, so a run
needs no access to your infrastructure: whoever builds the item (you, a pilot, a plugin) puts
the files on disk first. A missing file, a wrong hash or a file over 10 MiB (50 MiB in all)
refuses the run. Images are read by the agent's file tool. The session report's `resources` says
what was given and whether a Read call on each was seen (`read`: true, false, or null when the
adapter cannot tell; a shell `cat` is not seen). Small documents can also go whole in the
`intention`; resources are for the ones that are long or not text.

## Isolation of the agent

An agent started from your account inherits your account: user settings, MCP servers, plugins,
skills and hooks (in one real run: 374 tools, 44 MCP servers, 300 skills, and a hook that
rewrote commands so the allowed ones were refused). The example agents (`examples/agents/`,
through `_claude.sh`) start Claude Code with `--setting-sources project --strict-mcp-config
--disable-slash-commands --tools ... --allowedTools ...`: its own minimal setup, your login only.
A project's own `.claude/` settings still apply. `--bare` would isolate more but drops the
login, so it is for API-key setups only. Build artifacts (`__pycache__`, `*.pyc`, tool caches)
never count as the agent's change.

Requirements of the example home: `git`, `python3` with `pytest`, and a signed-in `claude`
(`examples/pilot/setup.sh` checks them).

## Where the agent runs

`argv` is any command, so the first agent is local `claude -p` (`examples/agents/claude.sh`),
which works today. Cloud sessions are the next agent, not a change of loopless. What exists:

- Claude Code on the web runs a session in an Anthropic-managed container on a repository. Per
  community guides it is started from the CLI by prefixing a prompt with `&`, or with
  `claude --remote "task"`, and followed with `/tasks`; `claude --teleport ID` brings it back
  (see [habr](https://habr.com/en/articles/986590),
  [claudelog](https://www.claudelog.com/faqs/how-to-use-claude-code-remotely/),
  [hackernoon](https://hackernoon.com/claude-code-launches-teleport-workflow-start-anywhere-continue-everywhere)).
  These are not official docs: check `claude --help` before relying on a flag.
- Their result is a branch (and often a PR), not a stdout stream: the usage and the final message
  would have to come from the web session, so the report would have `null` metrics (never 0).
- Not proven: no cloud session was started through loopless. The honest design is an agent
  command that starts the session, waits for it, prints the final message on stdout and exits
  with its status, so loopless still observes the workspace only if the session pushes to the
  item's repository and the agent fetches it.
