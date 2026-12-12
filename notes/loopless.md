# loopless: the factory harness inside factorybench

factorybench is now two things that share one contract: the **benchmark** (`fb`, the tasks, the
scores) and a **harness** (`loopless`) that runs any agent on one standard work item and writes a
structured session report. `fb` reads the same report. The contracts are in [`spec/`](../spec/README.md).

## Name

`loopless`: the harness stays out of the agent's loop. It adds no prompt, no tool and no call;
it watches the clock, the repository and the exit code from outside. Short, with the `-less`
suffix, and it says the one thing the design insists on. Binary `loopless`, schema ids
`loopless.session/0`, `loopless.item/0`, `loopless.hook/0`. Alternatives if it does not land:
`fabless` (a factory without its own plant: nothing to install in the agent), `promptless`
(accurate but names only one of the things left out), `tailless` (nothing trails the agent).
The repository is not renamed.

## What was built

| Piece | Where | State |
| --- | --- | --- |
| Contracts: report, item, run request, event, hook, cell, 9 + 5 named rules | `spec/` | 59 examples, checked by Python and by Rust |
| `loopless run`, `validate`, `item-check`, `deliver` | `crates/factorybench/src/loopless/`, `src/bin/loopless.rs` | tested on shell agents and on 4 real Sonnet diffs |
| Workspace modes `full`, `shallow`, `worktree` | `harness.rs` | `full` tested; `shallow` and `worktree` compile, not exercised by a test |
| Files backend and hooks (events, idempotence ledger) | `backend.rs`, `hooks.rs` | tested, including repeated delivery |
| `fb` writes a session report per stage, `fb sessions` derives the cell numbers from them | `stage.rs`, `consume.rs`, `engine.rs` | tested on the mock agent: tokens, seconds, tool calls and cost equal the engine's |

## Events and hooks (the agent knows no status)

The agent gets the item and writes one final message. The harness turns what it observed into
events (`work.done`, `work.unproven`, `work.blocked`, `work.failed`, plus session start and end);
a backend subscribes with hooks. The final message is posted verbatim as the activity **and**
stored as `outcome.conclusion` in the report: one text, two uses. A tracker write is idempotent
(deterministic event id as key), so delivering again changes nothing. Details: `spec/hooks.md`.

## Trial: does it cost tokens to make the agent write statuses?

ts-05 (ufo), Sonnet subagents, 2 runs each. A: the prompt carries a tracker protocol
(about 190 tokens of text: when to set active, review, blocked, the comment template) and the agent
runs a `track` command. B: only the item and "finish with a short message". Then the four diffs
were replayed through `loopless run` with the hidden tests as an overlay.

| | tokens | tool uses | hidden test |
| --- | --- | --- | --- |
| A1 / A2 (agent writes status) | 76 318 / 73 801 | 8 / 5 | pass / pass |
| B1 / B2 (harness writes status) | 75 089 / 75 072 | 7 / 5 | pass / pass |

Means: A 75 060, B 75 080. **No token difference is visible** at this size: the protocol is
small next to a 75k session and the noise between two runs is bigger than it. What the design
buys is not tokens here: the tracker is written from evidence (the check), so an agent cannot
claim review while the check fails (`flags.claimed_done_check_failed`), and the method no longer
has to explain statuses. The harness reproduced the states the A agents wrote (`active`, then
`review`) from the same final messages. Data: `/mnt/project-files/loopless/trial/` of the project.

## Not proven

- No real `claude -p` run: the container is not signed in. `claude-stream-json` is written from
  the documented format and the existing fixtures, which are hand-written. First real run:
  `notes/first-real-run.md`, then record a real stream and replay it as a fixture.
- The trial replays diffs: the agents were Sonnet subagents, not processes launched by `loopless`.
  The harness part (phases, change, check, hooks) ran on real diffs; the agent part did not run
  through it. n = 2, one task, no effect size.
- `fb` does not yet launch its agents through `loopless run`: it writes reports from inside the
  engine, with coarse phases (warning `phases_coarse`). Reviewer and fixer on one workspace map
  to several reports, not to one run.
- Phases come from polling `git status` every 100 ms; the cost of that on a huge repository and
  what orient time predicts are not measured. Interrupt handling (exit 5) is not implemented.
  `--request FILE` and the program-style backend protocol are specified, not implemented.
- Leak check detects a copied overlay only for a directory overlay; a `.patch` overlay gives
  `not_run`. Without a sandbox the agent can still look for hidden tests (`spec/harness.md`).
- Whether a real agent's final message makes good activity text without a template is open.
