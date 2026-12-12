# The work item (`loopless.item/0`)

The one thing that enters the harness, and the only thing the agent is told about. A backend
gives it and takes the result back (spec/adapters.md, part B). Schema:
`schema/item.schema.json`. Examples: `examples/valid/item-*.json`, `examples/invalid/item-*.json`.

The boundary is one ticket, from its writing to its closure. A delivery, a project, a batch, CI
and merge are outside: an item can only point at a larger unit through `group`.

## Fields

| Field | Required | Meaning |
| --- | --- | --- |
| `schema` | yes | `loopless.item/0` |
| `id` | yes | Opaque, stable id given by the backend (`T-3`, `FOR-212`, `TASK-7`). |
| `title` | yes | One line, at most 200 characters. |
| `intention` | yes | Free text from the ticket writer: what is wrong or wanted, observed and expected behaviour. |
| `acceptance` | no | List of criteria. Each has `text`, an optional `id`, and an optional `proof`. |
| `acceptance[].proof` | no | Exactly one of `{"command": "..."}` (the harness runs it after the agent; exit 0 means met) or `{"observe": "..."}` (what an observer sees; recorded, never evaluated). |
| `repo` | yes | `url` (git URL or local path) and `base` (full commit id). |
| `check` | no | Visible check command, run from the repository root. The agent may run it. |
| `group` | no | Opaque reference to a delivery, project or batch. |
| `refs` | no | Links only. |
| `resources` | no | Files given to the agent, read only: `name` (a file name), `path` (a local file, relative to the item file's folder), optional `sha256`, optional one-line `note`. See I12. |
| `labels` | no | Free strings. |
| `limits` | no | Suggested `timeout_s`, `budget_usd`, `max_turns`. |
| `x` | no | Extension object for backend-native fields. The only open object. |

A criterion with a proof is the "contract with proof per criterion": each acceptance line says
how it will be shown to hold. A command proof is mechanical; an observe proof is a precise
statement for a human or a later reviewer.

## Rules JSON Schema cannot express

- **I1** `id` is opaque: no consumer parses it. It is unique within its backend and never
  reused for another item.
- **I2** Everything in the item may be shown to the agent. Hidden tests, a gold patch or the
  closing check of a benchmark never go in an item: they go in the run request
  (spec/harness.md, H2).
- **I3** `check` and every `proof.command` are visible to the agent. They are not the closing
  check; the run request's `check` is (H1). Without a run check, the harness uses `item.check`.
- **I4** `repo.base` exists in `repo.url` (or in the run's `repo`). The harness refuses the run
  otherwise (exit 4).
- **I5** The item does not change during a run. The harness keeps the exact bytes it gave the
  agent and records `sha256` of them as `item.digest` in the session report. A changed ticket
  is a new digest.
- **I6** `limits` are suggestions. The run request decides what is enforced.
- **I7** `refs` are never fetched by the harness, and their content is never given to the agent. A document the agent needs goes in `resources`, not in `refs`.
- **I8** Criterion `id`s, when given, are unique within the item.
- **I9** `group` is never resolved by the harness. It is copied, nothing more.
- **I10** Intake gate, below.
- **I11** After the agent exits, and after the change is measured, the harness runs each
  `proof.command` in the workspace, in order, with the closing check's timeout, and writes one
  line per criterion to `proofs.jsonl` in the out directory: `{"index", "id", "exit_code",
  "seconds"}`. Observe proofs get `"exit_code": null`. A proof result is evidence, not a verdict.

- **I12** `resources` are local files, the only way to give the agent a document, a mockup or
  any other file. Before the agent starts the harness copies each one to `<out>/resources/<name>`,
  outside the workspace (so they are never part of the change), read only (file mode 0444: a
  guard against edits by mistake, not a sandbox). The agent is told the folder in
  `LOOPLESS_RESOURCES` and in the Markdown rendering (`## Resources`, with each name, size, kind
  and note). Nothing is fetched from a network: a plugin that resolves a drive or a tracker
  attachment gives paths of files it has already downloaded. If `sha256` is given and differs,
  or a file is missing, is not a regular file, exceeds 10 MiB, or the total exceeds 50 MiB, the
  run is refused (exit 4). The session report lists them in `resources`: `name`, `kind` (`image`
  from the extension, `text` for common text types, else `other`), `bytes`, the `sha256` of the copy, and
  `read`: true if the adapter saw a Read tool call on the file, false if it saw none, null if
  the adapter cannot tell. A shell `cat` is not seen, so `false` means "no Read call", not
  "never opened". An image is read by the agent's own file tool (Claude Code's Read shows images).

## Intake gate (I10)

An item is **ready** when all three hold:

1. `has_acceptance`: at least one criterion.
2. `has_proof`: at least one criterion carries a `proof` (command or observe).
3. `length_ok`: `intention` has 40 to 4000 characters (Unicode code points).

The bounds come from the prototype (`proto/fh.py`, `gate_intake`). The prototype also searched
the text for words such as "returns", "fails" or "should" to detect an observable failure. That
is dropped: it parses natural language, works in one language, and is gamed by writing the word.
The structural replacement is condition 2: a criterion that says how it will be proved.

**The gate flags, it does not block.** `loopless item check` exits 1 on a not-ready item, and the
gate result is recorded with the run, but `loopless run` runs it anyway. A run with
`require_ready: true` (`--require-ready`) refuses instead (exit 3, no session). Reasons: the
evidence that clearer tickets help is real but partial (Ambig-SWE, SWE-bench Verified
annotation, notes-e section 5), the false-refusal rate of such a gate is not measured, and the
benchmark must be able to run bad tickets to measure what they cost.

## Markdown rendering

`agent.stdin: "item-md"` and `LOOPLESS_ITEM_MD` give this fixed rendering, and nothing else:

```text
# {title}

{intention}

## Acceptance criteria

- {text} (proof: `{command}`)
- {text} (observe: {observe})
- {text}

## Check

`{check}`

## References

- {ref}

## Resources (read only)

- `{absolute path of the copy}` ({kind}, {bytes} bytes): {note}
```

One line per criterion, in the form that matches its proof. A section whose field is absent is
left out. `id`, `labels`, `group`, `limits`, `repo` and `x`
are not rendered. The rendering adds headings only: no instruction, no role, no method (H13).

## Mapping from factorybench

`tasks/<id>/task.json` plus `ticket.md` give one item: `id`, the `ticket.md` title,
its Description as `intention`, its Acceptance criteria as `acceptance` (no proofs today),
`repo` and `base_commit` as `repo`, `visible_check` as `check`, `labels`. `hidden_cmd` and the
hidden pack never enter the item (I2): `loopless bench` puts them in the run request.

## Not proven

- That the gate improves outcomes. No run here compared ready and not-ready items.
- That proofs per criterion help the agent or the reviewer. It is the design of the
  prototype and of Backlog.md, not a measured effect.
- The length bounds (40, 4000) are the prototype's choice, not calibrated on real tickets.
- That the item covers the real backends: it was mapped by hand onto the files backend and the
  Odoo simulation only; Linear, GitHub and Jira mappings are on paper (notes-c).
