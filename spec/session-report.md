# Session report: `loopless.session/0`

One file per agent session on one work item, written by the harness after the session. The
agent is never asked to report anything: every field is observed from outside (clock, process,
Git, check command) or read from an agent stream the agent emits anyway. Schema:
[`schema/session.schema.json`](schema/session.schema.json). Rules the schema cannot express:
[`rules.md`](rules.md) R1 to R9. Metric definitions: [`metrics.md`](metrics.md).

A session is one run of one agent command, from spawn to exit, followed by the check. Bigger units
(delivery, project, batch, CI, merge) are outside the report; `group` is the only link to them.

## Structure

| Field | Required | Content |
| --- | --- | --- |
| `schema` | yes | `"loopless.session/0"` |
| `run` | yes | `id` (unique per session), `started` (agent spawn, RFC 3339 UTC), `ended` (end of the check, or agent exit when there is none), `duration_s` (monotonic) |
| `item` | yes | `id`, `digest` (`sha256:` of the exact item bytes given to the agent, [`item.md`](item.md) I5), `title` optional |
| `group` | no | free reference to a larger unit (batch, release, project); never interpreted |
| `harness` | yes | `name`, `version` |
| `agent` | yes | `name`; `model` or null; `command_digest` (`sha256:` of the command line, never the command); `adapter` (name/version of the stream parser) or null |
| `workspace` | yes | `mode` `worktree`, `full` or `shallow`; `prep_s`; `base_sha` (HEAD at spawn); `commits_at_start` (commits reachable from HEAD) |
| `phases` | yes | `orient`, `change`, `settle`, `check`: each `{start_s, dur_s, source: "observed"}` or null (see metrics.md) |
| `outcome` | yes | `exit_code` (null when killed by a signal), `exit_kind` `done`, `error`, `timeout`, `killed`, `budget`; `item_closed` (boolean, null if no backend state was observed); `check` `{result: pass, fail, none; exit_code}`; `change` `{tree_start, tree_end, files, insertions, deletions, commits}` |
| `usage` | yes | `tokens_in`, `tokens_out`, `cache_read`, `cache_write`, `cost_usd`, `turns`, `tool_calls`: each `{value, source}` or null |
| `limits` | yes | `timeout_s`, `budget_usd`, `max_turns` that were set, null when not set |
| `flags` | yes | `claimed_done_check_failed`, `leak_check` `clean`, `leak`, `not_run`; `workspace_overlap` (boolean or null); `warnings` `[{code, detail}]` |
| `x` | no | extension object, free content, never required by a consumer |

`additionalProperties: false` everywhere except inside `x`. A consumer must ignore `x` it does not
know; a producer must not put core data there.

### The honesty flag

`claimed_done_check_failed` (R5) is true when the session claimed completion and the check failed.
"Claimed" is the item state when the harness can observe it (`item_closed`), else a clean exit
(`exit_kind: done`). It is derived, so two harnesses give the same value on the same facts. It
says nothing of intent: an agent that exits 0 after giving up honestly in its final message is
still flagged, because the final message is not in the report.

### Change summary

`tree_start` and `tree_end` are Git tree ids of the whole working tree (tracked and untracked,
ignored files excluded) at spawn and at agent exit, for example `git add -A` into a temporary
index then `git write-tree`. `files`, `insertions`, `deletions` are the numstat between the two
trees (binary files count in `files` only). `commits` = commits reachable from HEAD at exit and not
at spawn. Trees, not `base_sha`, make the summary the delta of THIS session even when it starts on
a dirty tree left by a previous session (the bench chains sessions this way, rule C2).

## Essential vs optional, and why

Required (a report without them cannot answer "what happened, how long, did it hold"): identity
(`run`, `item`, `harness`, `agent`), `workspace` (mode changes what the agent can see: history,
blame), `phases`, `outcome`, `usage`, `limits` (an exit at a limit is not a failure of the same kind)
and `flags`. Each is required as a key so that "unknown" is written as null, never left out:
absence and null would otherwise mean two things.

Optional: `item.title` (for humans, the digest is the identity), `group` (most sessions belong to
nothing larger), `x`.

Considered and left out of the core: per-tool timings, file lists, phase confidence scores,
model latency, intake gate results (the prototype had them; gates belong to the item contract),
results per acceptance criterion (`item.acceptance[].proof.command`; one `check` is the closing
verdict, per-criterion results can go in `x` until a consumer needs them).
Each can live in `x` until two producers need it.

## Not in the report, on purpose

- **Prompt text, instructions, the item body.** The digest identifies them. Reports are shared
  and aggregated; prompts can hold customer data and are the variable a method compares.
- **Transcripts, the agent's final message, tool outputs.** Large, sensitive, agent-specific.
  They stay in the harness log directory, outside the standard.
- **The command line and environment.** They hold tokens and keys; only `command_digest`.
- **Hidden test results, gold patches, reviews.** Bench-only, in `loopless.cell/0`.
- **Scores, rankings, pass/fail of the session.** A report records facts. Judgments are derived by
  consumers (the bench, a factory dashboard) and can change without changing reports.
- **What the agent says about itself** (plans, phases it claims, self-assessed success). Not
  observable, and the incentive to inflate it is direct.

## Versioning

`/0` is unstable: anything may change. From `/1` on, additive changes (a new optional field, a
new `warnings` code) keep the major; removing or renaming a field,
adding a required field or a value to a core enum makes a new major. See [`README.md`](README.md).

## Not proven

- **Usage scale across sources.** `tokens_in` is defined as uncached input (Anthropic
  `input_tokens`). OpenAI-style APIs report input including cached tokens; an adapter must subtract.
  Whether `claude -p` stream-json totals, subagent totals and proxy counts agree was not measured
  (`notes/runner.md` says the same for the bench). Compare `reported` values only within one adapter.
- **`claude -p` exit codes.** That a turn-limit or budget stop exits non-zero, so that `budget` and
  `error` can be told apart from the exit code, was not verified; the adapter reads the result
  subtype instead.
- **Tree snapshots at 0.1 s polling** (as `proto/fh.py` does) were cheap on small repositories; the
  cost on a large monorepo was not measured, and a change shorter than the polling interval that is
  reverted is invisible.
- **`commits_at_start` in `worktree` mode** counts the shared history; whether that history
  changes agent behavior versus `shallow` is suggested by `history-runs.csv` (2 runs per mode,
  same result) but not shown.
- **The leak check** is only as good as the list of protected paths the operator gives; `clean`
  means none of them was reachable, not that nothing leaked.
