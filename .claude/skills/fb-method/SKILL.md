---
name: fb-method
description: Write, change or check a factorybench method spec (methods/*.toml) so the bench can run a method (author, coder, reviewer, instruction files, model, budgets, review policy). Use when adding a method variant to compare, or when `loopless bench validate` fails.
---

# Describe a method for factorybench

A method is one TOML file in `methods/`. `loopless bench validate` checks it; `loopless bench plan -m <name>` shows what a run would do; `loopless bench prompt <name> <task> <role> --run-dir <dir>` prints exactly what an agent would get.

```toml
name = "mine"                      # one word, also the name in reports
description = "what it changes"

[vars]                             # extra {placeholders}; ${VAR} and ${VAR:-default} expand
plugin = "${MY_METHOD_DIR:-../../my-method}"

[pipeline]
stages = ["author", "coder"]       # roles run before the review; author is optional

[review]                           # absent: no review
reviewer = "reviewer"
fixer = "fixer"                    # absent: "fixer" if it exists, else the coder
max_rounds = 2

[roles.coder]
model = "opus"                     # optional: pins the role; else the model of the cell
instructions = ["{plugin}/coder.md"]  # appended to the system prompt, in order
add_dirs = ["{plugin}"]            # readable besides the repository
max_turns = 100
max_budget_usd = 6.0
timeout_secs = 2400
allowed_tools = ["Bash", "Read", "Edit"]
permission_mode = "acceptEdits"
prompt = """
Work {ticket} in {repo} ...
"""
```

Placeholders: `{task} {run} {repo} {tickets} {ticket} {n} {round} {branch} {instructions} {model} {review} {comments} {report} {ticket_out}` and your `[vars]`. An unknown `{word}` is an error; write `{{` for a literal brace.

Rules for a fair comparison:

- The reviewer prompt must end with the verdict contract: a last line `VERDICT: VALID` or `VERDICT: INVALID`, then `BLOCKING: <n>`. The runner reads it.
- The author writes `{ticket_out}`; the runner then replaces the ticket with it. An author that writes nothing fails the cell.
- Give every method the same simulation rules (no Linear, no GitHub, only read the run directory), as `methods/old.toml` does.
- A variant of an existing method: copy its file, change one thing, give it a new `name`.
- Keep the tools, the turn limit and the budget equal across methods unless the budget is what you test.

Then: `loopless bench validate <name>`, `loopless bench plan -m raw -m <name> -t 'ts-01*' --runs 3`, a mock run (`loopless bench run --agent mock ...`) to see the table, and only then a real one.
