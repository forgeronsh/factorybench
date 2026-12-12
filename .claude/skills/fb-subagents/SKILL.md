---
name: fb-subagents
description: Run the factorybench benchmark with Claude subagents (no `loopless bench run`), when asked to measure, compare or A/B agent methods on the bench tasks and report the 0 to 10 scores. Uses the method specs of methods/ so the result matches `loopless bench run`.
---

# Run factorybench with subagents

The practical, less objective form of the bench: you launch one subagent per agent session
yourself, and the harness scores. For an autonomous, parallel, resumable run use the command
line tool instead (`loopless bench run`, see README). Both read the same method specs (`methods/*.toml`)
and write the same `runs.jsonl`, so their numbers can be put in one report.

What makes it less objective: the subagent is a Claude Code subagent, not `claude -p`; tokens
and time are those the Agent tool reports; a coordinator can disturb a run by helping. Say so
in the report.

## Before

1. Read `README.md` (Scoring, Anti-leak) and `methods/<method>.toml` of every method to run. The spec lists the roles, the instruction files, the model and the budgets.
2. `loopless bench validate` must pass (it checks the specs and the files they read). If `loopless bench` is not built: `cargo build --release`, binary `target/release/loopless`.
3. The hidden pack must be reachable (`FACTORYBENCH_HIDDEN`). Check with `./bench validate <task>` on one task. Never read the hidden pack yourself and never let a subagent read it.
4. Choose the cells: tasks, methods, at least 3 runs per cell for a measured result (1 to smoke test), the same tasks for every method. Say how many tokens this costs before starting a big run, and stop if the person set a budget.

## One cell (task, method, run n)

For each cell, in a scratch directory outside the repository, `RUN=/tmp/fb/<method>/<task>/r<n>`:

1. `./bench prepare <task> $RUN` (fresh repository without upstream history, the ticket in `$RUN/tickets/`).
2. For each stage of the method (the spec's `pipeline.stages`, then the review rounds): `loopless bench prompt <method> <task> <role> --run-dir $RUN -n <n> --round <r> -M <model>`. It prints the model, the method instructions and the prompt.
3. Launch ONE subagent with the Agent tool: model as printed, prompt = the instruction text first, then the prompt, unchanged. Add nothing, hint nothing. Only the role's own files are readable. Run independent cells in parallel (several Agent calls in one message), but score serially.
4. From the Agent result note the tokens, tool calls and duration the tool reports.
5. Review loop, if the method has a `[review]` section: after the coder, run the reviewer on a copy of `$RUN` (`cp -a`), read its last lines for `VERDICT: VALID` or `INVALID`. If INVALID and rounds remain, run the fixer on `$RUN` with `--round <r+1>`, then review again. `review_rounds` is the round that said VALID, or max_rounds + 1 if none did.
6. Score and record, serially: `./report.py record runs/<label>/runs.jsonl <task> <method> <n> $RUN <tokens> <tool_calls> <seconds> [<review_rounds> <review_tokens>]` where tokens and seconds are the sum over the non-reviewer sessions and review_tokens the sum over the reviewer sessions.

If a session fails for a reason of the platform (not of the agent: tool error, rate limit), run the cell again and note it. Never rerun a cell because its result is bad.

## After

1. `loopless bench report runs/<label>/runs.jsonl` prints the scores per method. For paired comparisons it prints the bootstrap interval over tasks: with fewer than 5 tasks and 3 runs, say that nothing is distinguishable.
2. Report in the person's language: the table, the weakest objective of each method, which cells failed and why (read the hidden test tail in `runs.jsonl`), what the run cost, and what is not comparable with `loopless bench run` numbers (subagents instead of `claude -p`).
3. Publish the report as a private artifact if the person works that way, with the path of `runs.jsonl`.

## Do not

- Do not change the anchors or weights of the scores: they live in `report.py` and `scoring.rs`.
- Do not tune a method on the tasks you report; keep some tasks aside.
- Do not read `hidden/`, `gold.patch` or `test.patch`.
