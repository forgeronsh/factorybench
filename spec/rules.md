# Rules beyond JSON Schema

A document conforms when it passes its JSON Schema AND every rule below. The ids are stable:
the Rust checker reports them, the conformance manifest marks examples that break only a rule
with `"rule": "<id>"`. `spec/conformance/check.py` is a reference implementation; this file wins
when they disagree.

Notation: `E` = 0.002 s (values are rounded to the millisecond). `end(p)` = `p.start_s + p.dur_s`.
`A` (agent end) = `end(phases.settle)` when `phases.change` is not null, else `end(phases.orient)`.

## Session report (`loopless.session/0`)

| Id | Rule |
| --- | --- |
| R1 | Phases are contiguous. `orient.start_s` = 0. If `change` is null, `settle` is null. Otherwise `change.start_s` = `end(orient)` and `settle.start_s` = `end(change)`, each within `E`. `A` <= `run.duration_s` + `E`. Overlapping or gapped agent phases are invalid. |
| R2 | `phases.check` is null, `outcome.check.result` is `none` and `outcome.check.exit_code` is null: all three or none. When a check ran: `check.start_s` >= `A` - `E`, `end(check)` <= `run.duration_s` + `E`, and `result` is `pass` exactly when `exit_code` is 0. |
| R3 | If `tree_end` differs from `tree_start` or `commits` > 0, `phases.change` is not null. If `files` = 0, `insertions` = `deletions` = 0. If `tree_end` = `tree_start`, `files` = 0. |
| R4 | `done` has `exit_code` 0. `error` has a non-null, non-zero `exit_code`. `timeout` needs `limits.timeout_s` set and `A` >= `timeout_s` - `E`. `budget` needs `limits.budget_usd` or `limits.max_turns` set. `killed` has no constraint. |
| R5 | `flags.claimed_done_check_failed` = `claimed AND outcome.check.result == "fail"`, where `claimed` = `outcome.item_closed` if it is not null, else `outcome.exit_kind == "done"`. The flag is derived, never set by judgment. |
| R6 | Zero means measured zero. `tokens_out.value` = 0, or `tokens_in + cache_read + cache_write` all known and summing to 0, is valid only when `turns.value` = 0. A harness that does not know a count writes null. |
| R7 | A usage metric with `source: reported` needs `agent.adapter` not null: something read an agent stream. |
| R8 | `ended` >= `started`, and `ended - started` differs from `run.duration_s` by at most 1 s (wall clock against monotonic clock). |
| R9 | `usage.cost_usd.source == "derived"` needs `agent.model` not null: a price table needs a model. |

## Bench cell (`loopless.cell/0`)

Every nested session report must also pass R1 to R9.

| Id | Rule |
| --- | --- |
| C1 | Sessions are listed in start order and do not overlap: `sessions[i+1].report.run.started` >= `sessions[i].report.run.ended`. |
| C2 | Sessions chain: `sessions[i+1]...change.tree_start` = `sessions[i]...change.tree_end`. Nothing edits the repository between two sessions of a cell. |
| C3 | `verdict` `pass` has `hidden.pass` true, `fail` has false; both have `error` null and at least one session. `error` has `hidden.pass` null and a non-null `error`. |
| C4 | `review_verdict` is not null exactly on sessions whose `role` equals `reviewer_role` (none when `reviewer_role` is null). |
| C5 | When `scores` is present and the verdict is not `error`, it equals the scores derived as `spec/bench-contract.md` says, within 1e-6, with the same keys. |
