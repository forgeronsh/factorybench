# loopless: the factory harness and its bench

loopless is two things that share one contract: the **benchmark** (`loopless bench`, the tasks, the
scores) and a **harness** (`loopless`) that runs any agent on one standard work item and writes a
structured session report. `loopless bench` reads the same report. The contracts are in [`spec/`](../spec/README.md).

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
| `loopless run`, `validate`, `item-check`, `deliver` | `crates/loopless/src/loopless/`, `src/bin/loopless.rs` | tested on shell agents and on 4 real Sonnet diffs |
| Workspace modes `full`, `shallow`, `worktree` | `harness.rs` | `full` tested; `shallow` and `worktree` compile, not exercised by a test |
| Files backend and hooks (events, idempotence ledger) | `backend.rs`, `hooks.rs` | tested, including repeated delivery |
| `loopless bench` writes a session report per stage, `loopless bench sessions` derives the cell numbers from them | `stage.rs`, `consume.rs`, `engine.rs` | tested on the mock agent: tokens, seconds, tool calls and cost equal the engine's |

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

## Trial: concise final message, caveman style

The skill is [caveman](https://github.com/JuliusBrussee/caveman) by Julius Brussee: the model talks
in terse fragments. Its README claims about 65 percent fewer output tokens (range 22 to 87),
self-reported, on output only (not input, context or thinking); community reproductions land
around 30 to 50 percent, and a critique found a one-line "be brief" captured most of the gain
([summary](https://dev.to/andrew-ooo/caveman-review-the-claude-code-skill-that-cuts-65-of-tokens-2boe),
[analysis](https://pantheon-org.github.io/agentic-context/analysis/juliusbrussee-caveman/)).
We did not install it: a short style instruction in its spirit was used.

Same task (ts-05), Sonnet subagents, 2 runs each, no length limit in the plain condition:

| Condition | total tokens (2 runs) | final message, words (about) |
| --- | --- | --- |
| plain | 76 034 / 76 828 | 175 / 165 |
| "be brief, at most 3 short lines" | 74 731 / 75 392 | 52 / 32 |
| caveman style everywhere, at most 3 lines | 76 399 / 78 111 | 36 / 52 |

The one-line brevity instruction cuts the final message by about 70 percent and total tokens by
about 2 percent (inside the noise). Caveman style adds nothing over it on the message, and total
tokens did not fall: they are dominated by file reads and tool output, which a talking style does
not touch. The visible check passed in all six runs; the hidden tests were not run on them. So:
no template, the one-line instruction in `spec/hooks.md`, and no caveman. Not measured: the
effect on reasoning quality of a hard terse style on harder tasks, and a real caveman install.

## First real stream

Ely's first real run (claude 2.1.326, sonnet, ts-05, method raw, 21 s, $0.20) is recorded as
`crates/loopless/tests/fixtures/claude/real_ts05.jsonl`, scrubbed of paths. Both parsers (the bench
adapter in `agent/claude.rs`, the harness extractor in `loopless/extract.rs`) read it with no
change, and the totals match the result message and the session report to the unit. What it
showed against the hand-written assumptions:

- Output is noisier than documented: 4 `hook_started` and 4 `hook_response`, `ui_*`, `thinking_tokens`,
  `rate_limit_event` lines around 10 assistant and 6 user lines. Unknown types are ignored, which
  is right. The init line carries the user's plugin paths and MCP list: scrub before sharing.
- One API message is split over several `assistant` lines with the same `message.id`, one per
  content block (thinking, text, tool_use). Counting tool_use blocks (6) matches `usage`'s
  count of tool calls, and `num_turns` is 7.
- Per-message `output_tokens` are snapshots taken before the message ends: the live sum is 314,
  the result says 1926. Cache reads are exact. The live figure is a lower bound, only for display;
  the result message is what counts.
- Most of the context is cache: 301,926 read against 14 input and 38,064 written. The tokens
  column of the bench (40,004) is input plus output plus cache written, without cache reads.
  This is a choice (`TokenBasis::Billable`), not a measure of the context size.
- The result carries `total_cost_usd` (0.2017366), `modelUsage` per model with `costBasis`
  ("list"), `terminal_reason`, `permission_denials`, `ttft_ms`. None is used yet; `modelUsage`
  would give a cost split per model if a method mixes models.
- The agent committed twice (a failing test, then a fix) on a branch `nf-1` it named itself: the
  bench counts `commits: 2`, which the change summary shows correctly.

## Not proven

- Only one real `claude -p` stream was checked (see "First real stream"); the error fixtures
  (`error_max_turns`, `auth_error`) are still hand-written.
- The trial replays diffs: the agents were Sonnet subagents, not processes launched by `loopless`.
  The harness part (phases, change, check, hooks) ran on real diffs; the agent part did not run
  through it. n = 2, one task, no effect size.
- `loopless bench` does not yet launch its agents through `loopless run`: it writes reports from inside the
  engine, with coarse phases (warning `phases_coarse`). Reviewer and fixer on one workspace map
  to several reports, not to one run.
- Phases come from polling `git status` every 100 ms; the cost of that on a huge repository and
  what orient time predicts are not measured. Interrupt handling (exit 5) is not implemented.
  `--request FILE` and the program-style backend protocol are specified, not implemented.
- Leak check detects a copied overlay only for a directory overlay; a `.patch` overlay gives
  `not_run`. Without a sandbox the agent can still look for hidden tests (`spec/harness.md`).
- Whether a real agent's final message makes good activity text without a template is open.
