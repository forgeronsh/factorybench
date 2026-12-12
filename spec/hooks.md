# Events and hooks (`loopless.hook/0`)

The agent knows no status, no activity, no tracker. It receives the item and writes one final
message. The harness observes, decides which events happened, and a backend subscribes to them.
This replaces "the agent changes statuses and writes messages", which costs instruction tokens
(when may I change a status, in what format) and produces claims (`proto/report-files-liar.json`).

## What the agent gives, and nothing more

1. Its **final message**. It is the conclusion: the harness copies it verbatim to the session
   report (`outcome.conclusion`) and to the tracker activity (the `comment` hook). One text, two
   uses, and the agent does not know what an activity is.
2. Its **exit code** and what it did to the repository (observed, not asked).
3. Optional, opt-in per run (`signals.blocked_exit`, an integer such as 75): an exit code that
   means "I cannot go on". It costs one sentence in the method (about 15 tokens), only for
   methods that want a distinct blocked state. Without it a blocked agent looks like `done` with
   an unproven or empty change (event `work.unproven`).

The harness never parses the message (A-rule: no natural language). A message that says "I am
stuck" does nothing.

## The final message: no template, one line of method

A template for the message was considered (V2 had one per event). It is not imposed: the
harness posts what the agent wrote, and the only recommended method text is one sentence that
bounds its length, because agents talk too much (measured in `notes/loopless.md`):

> Finish with at most 3 short lines: what you changed, how you checked it.

A template would cost instruction tokens on every run and cut the flexibility of a blocked or
unproven message, for a gain the trial did not show. A tracker that needs more structure can
add it with an `exec:` hook.

## Events

| kind | emitted when | attention |
| --- | --- | --- |
| `session.started` | the agent process is spawned | none |
| `agent.exited` | the process ended; payload has `exit_kind` | none |
| `check.finished` | the closing check ran (or `none`) | none |
| `work.done` | exit_kind `done` and check `pass` or `none` | `review` |
| `work.unproven` | exit_kind `done` and check `fail` (claimed done, not proven) | `unproven` |
| `work.blocked` | exit code equals `signals.blocked_exit` | `blocked` |
| `work.failed` | exit_kind `error`, `timeout`, `killed` or `budget` | `failed` |
| `session.finished` | the report is written (always last) | none |

Exactly one of `work.done`, `work.unproven`, `work.blocked`, `work.failed` per session (rule E1).
Order is fixed: `session.started`, `agent.exited`, `check.finished`, one work event,
`session.finished` (E2). Each event is a `loopless.hook/0` object, appended to `events.jsonl` in the
out dir before any subscriber runs.

## Subscription (backend side)

A backend config lists hooks, `on` an event kind, an `action`:

```toml
[[hook]]
on = "work.done"
do = ["comment", "transition:active:review"]   # builtin actions of the backend verbs
[[hook]]
on = "work.failed"
do = ["comment", "transition:active:failed"]
[[hook]]
on = "session.finished"
do = ["exec:./notify.sh"]                        # JSON event on stdin
```

Builtin actions are the backend verbs: `comment` (post `payload.message` as activity, with the
event id as key), `transition:<category>[:<attention>]`, `link` (the report). `exec:` runs a
command with the event JSON on stdin; stdout is ignored. Defaults when the backend has no
`[[hook]]`: `work.done` comments and goes to `active:review` (or `done` when the item has
`close = on-pass` and the check passed), the other work events comment and set their
attention. The harness, never the agent, calls the hooks.

## Idempotence and failure (rules)

- **E3** `event_id = sha256(run + ":" + kind)[..16]`. A hook receives it as its idempotence key;
  `comment` and `transition` backends must not duplicate for a key already seen (A9, A10).
- **E4** The harness keeps `hooks.jsonl` in the out dir, one line per (event, hook) with
  `ok`, `error`. Rerunning delivery (`loopless deliver OUT`) skips lines already `ok`:
  at-least-once delivery, effectively-once effects.
- **E5** A hook failure is written to `hooks.jsonl` (`ok: false`, the error) and never changes the
  outcome (A12). It is not in the report, which is already written (E6).
- **E6** Hooks run after the report is written; they cannot alter it.
- **E7** `comment` posts exactly `payload.message` (no rewriting, no summary). When it is null
  the harness posts a one-line fixed text from the report (kind, check, duration): no model call.

## Evaluation (honest)

Measured: see `notes/loopless.md` (4 Sonnet runs on ts-05, tracker states from the harness match the ones agents wrote, instruction cost ~190 tokens of text, total tokens equal within noise). What is not proven: that real agents' final messages
make good activity text without a template (V2 had one template per event; this contract drops
them and relies on the method asking for a good last message), and whether a `blocked_exit`
signal is followed by real agents.

`session.started` is delivered before the agent runs (the item goes `active` while work happens); the other events after the report is written.
