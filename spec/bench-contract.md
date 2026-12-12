# Bench contract: `loopless.cell/0`

What the bench `loopless bench` consumes. A cell (task x method x model x run) is a list of session reports,
one per role session (author, coder, reviewer, fixer), plus what only the bench knows: the
hidden-test verdict, its scope metrics, the reviewer verdicts. Schema:
[`schema/cell.schema.json`](schema/cell.schema.json) (it embeds `loopless.session/0` by
reference). Rules C1 to C5: [`rules.md`](rules.md).

The point: every number the bench scores on that a factory also has (time, tokens, cost, tool
calls, exits) is read from session reports, so a factory and the bench measure the same way.
The bench adds only judgments a factory cannot make: hidden tests, gold, review.

## Structure

| Field | Content | Origin |
| --- | --- | --- |
| `schema`, `id`, `cell` | `loopless.cell/0`; stable id `task__method__model__rN`; `{task, method, model, run}` | bench |
| `task` | `{tier, lang}` from `tasks/<id>/task.json` | bench |
| `token_basis` | `billable` (default), `all`, `output`: how tokens are summed (`notes/runner.md`) | bench config |
| `reviewer_role` | the method's review role (`review.reviewer`), null when the method has no review | method spec |
| `sessions[]` | `{role, round, review_verdict, report}` in start order; `review_verdict` `valid`, `invalid`, `none` (no VERDICT line) on reviewer sessions, null elsewhere | report: harness; verdict: bench parses the reviewer's final text, which reports do not carry |
| `verdict` | `pass`, `fail`, `error` | hidden tests |
| `hidden` | `{pass, tail, files_changed, lines, tests_touched, out_of_scope_files}` from `bench score` against the task's base; `out_of_scope_files` after `ALLOW` and `scope_extra` | hidden tests, bench-only |
| `comment_words` | words of `tickets/<task>.comments.md` | bench-only |
| `attempts`, `error`, `started`, `wall_s` | infrastructure retries, error text, cell start (UTC), cell wall time scoring included | bench runner |
| `scores` | optional cache of the per-run scores, must match the derivation (C5) | derived |
| `x` | extension | any |

## Derivation of the run row, field by field

Let `W` = sessions whose `role` is not `reviewer_role` (work), `R` = reviewer sessions.
`tok(s)` by basis: billable = `tokens_in + tokens_out + cache_write`; all = billable + `cache_read`;
output = `tokens_out`; null if any term is null. `A(s)` = agent time of report `s` (rules.md).

| Row field | Derivation |
| --- | --- |
| `pass` | `hidden.pass` |
| `tokens` | sum of `tok(s)` over `W`; null if any is null |
| `review_tokens` | sum of `tok(s)` over `R`; null if any is null |
| `tool_calls` | sum of `usage.tool_calls.value` over `W`; null if any is null |
| `seconds` | sum of `A(s)` over `W` (check and prep excluded, as today the check is the bench's) |
| `cost_usd` | sum of `usage.cost_usd.value` over all sessions; null if any is null |
| `review_rounds` | null if `R` is empty. `len(R)` if the last reviewer session is `valid`. Null if any session timed out (`exit_kind: timeout`), as the engine leaves it unset. Otherwise `len(R) + 1` (max rounds reached without a valid verdict) |
| `timed_out` (cell) | any session with `exit_kind: timeout` |
| `files_changed`, `lines`, `tests_touched`, `out_of_scope_files`, `hidden_tail` | `hidden.*`: bench-only |
| `comment_words` | `comment_words`: bench-only |
| `task`, `tier`, `lang`, `method`, `run`, `model` | `cell`, `task` |

## Scores from the derived row

Unchanged from `report.py` / `scoring.rs` (anchors and weights stay there):

- **success** = 10 if `pass` else 0.
- **cost** = `logscore(tokens + review_tokens, "tokens")` if `pass`, else 0. New: null when a
  passing cell has unknown tokens. Aggregates take the mean over cells with a value and report how
  many were left out. Today unknown usage is 0, which scores a perfect 10.
- **speed** = `logscore(seconds, "seconds")` if `pass`, else 0.
- **scope** = `max(0, 10 - 2.5 x len(out_of_scope_files))`.
- **messages** = `logscore(comment_words, "words")` when `comment_words` > 0.
- **review** = 10, 6, 0 for 1, 2, more rounds when `pass` and `review_rounds` is not null, else 0.
- **pass rate, reliability (pass^k), stability, cost and seconds per success** (`modelscore.py`):
  aggregates over cells of the derived rows; `error` cells are left out, as today.

`C5` checks a stored `scores` object against this derivation.

## Mapping of `store.rs` and `scoring.rs` fields

| Old field | New place | Status |
| --- | --- | --- |
| `CellResult.id`, `cell` | `id`, `cell` | same |
| `CellResult.verdict` | `verdict` | same, bench-only |
| `CellResult.timed_out` | any `exit_kind: timeout` | derived |
| `CellResult.row` | rebuilt from the cell (table above) | derived, except bench-only fields |
| `CellResult.error`, `attempts`, `wall_seconds` | `error`, `attempts`, `wall_s` | bench-only |
| `CellResult.stages` | `sessions` | replaced |
| `CellResult.cost_usd` | sum of session costs | derived (null if unknown) |
| `CellResult.started_ms` | `started` (RFC 3339) | bench; see flag 1 |
| `StageRecord.role`, `round` | `sessions[].role`, `round` | same |
| `StageRecord.model` | `report.agent.model` | moved |
| `StageRecord.status` | `report.outcome.exit_kind`: `Ok` to `done`, `Failed` to `error` or `budget`, `TimedOut` to `timeout`, `Cancelled` to `killed` (no cell is written for it today) | moved, finer |
| `StageRecord.usage` (input, output, cache_creation, cache_read) | `usage.tokens_in`, `tokens_out`, `cache_write`, `cache_read` | moved, nullable |
| `StageRecord.cost_usd`, `turns`, `tool_calls` | `usage.cost_usd`, `turns`, `tool_calls` | moved, nullable, with source |
| `StageRecord.seconds` | `A(report)` | changed meaning, see flag 2 |
| `StageRecord.session_id` | `report.x.claude.session_id` | moved to extension (agent-specific) |
| `StageRecord.detail` | `report.flags.warnings` | moved |
| `RunRow.review_rounds` | derived from `review_verdict` | derived from a bench-only input |
| `RunRow.*` hidden metrics, `comment_words`, `hidden_tail` | `hidden`, `comment_words` | bench-only |

## Flags: what cannot be derived, or changes value

1. **`started_ms` is the end of the cell.** `engine.rs` sets `started_ms: now_ms()` when it builds
   the result, after scoring. The new `started` must be taken before the first session.
2. **`seconds` changes meaning.** Today `claude.rs` takes `duration_ms` from the agent's result event
   (reported) when it is positive, else the elapsed time. The report uses observed agent time (spawn
   to exit), which includes process start-up. Old and new `seconds` are not comparable; do not mix
   runs from before and after in one `speed` comparison.
3. **Zero for unknown.** On a timeout without a result event, `claude.rs` writes `cost_usd: 0.0` and
   `turns: 0`; a mock or a script agent gives zero usage. The new contract writes null, so the cost
   score of such a cell becomes null instead of 10 or a false value.
4. **`review_rounds` is not derivable from reports alone:** the verdict is in the reviewer's final
   text, which the report deliberately omits. The bench keeps it as `review_verdict`.
5. **`files_changed`, `lines`, `tests_touched`, scope** are measured by `bench score` against the
   task base over the whole cell. Summing per-session change summaries does not give them (a later
   session can undo an earlier one), so they stay bench-only. The last session's `tree_end` against
   the first's `tree_start` gives the same diff as a cross-check.
6. **`comment_words`** reads a file the method writes outside the repository: bench-only.

## Not proven

- That `A(s)` and the old reported `duration_ms` differ only by a constant start-up cost; no run has
  measured both.
- That every agent adapter can tell `budget` from `error` (see session-report.md).
- That C2 (no edit between sessions) holds in the current engine: the author's ticket is copied
  outside `repo/`, so it should, but no run has checked it.
