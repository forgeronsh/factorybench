# First real run with `claude -p`

Goal: validate the real adapter with the smallest spend, before any grid.

## Before

1. `claude` on PATH, authenticated (`claude auth login`, or `ANTHROPIC_API_KEY`).
2. Tools the tasks need: git, python3, node and pnpm, Rust (`loopless bench doctor` checks the first ones).
3. The hidden pack in `hidden/` of the checkout (or `FACTORYBENCH_HIDDEN`). `loopless bench` refuses to start
   if the work directory or an added directory overlaps the pack, and denies the agent's
   Read, Grep, Glob and Edit tools on it. A shell is not blocked by a deny rule: use a
   throwaway machine or container.
4. `cargo build --release`, then `loopless bench doctor --probe` (one tiny real request: proves the login) and `loopless bench validate` must show no failure. For the v2 method set `V2_DIR` to `proposals/v2/plugin` of the nanofactory branch of PR 73 (not in nanofactory main), otherwise `loopless bench validate` flags it: use `raw` and `old` only.

## Step 1: one cell (a few dollars at most)

    loopless bench run --name smoke -t ts-01 -m methods/raw.toml -M sonnet -r 1 \
       --budget-usd 5 --ui plain

(`-t` task, `-m` method, `-M` model: `loopless bench run --help`.) Check `runs/smoke/cells/*/` : the
`result.json`, the session log, the tokens and cost against what `claude` reports.

## Step 2: the minimal comparison

    loopless bench run --name first -t 'ts-0*' --max-tasks 2 -m methods/raw.toml -m methods/v2.toml \
       -M sonnet -r 1 --budget-usd 25

2 tasks x 2 methods x 1 run = 4 cells. Interrupt with Ctrl-C, continue with `loopless bench resume runs/first`.

## Step 3: a measured result

`-r 3`, all tasks, `-m methods/old.toml` added; raise `--budget-usd` on purpose.

## What this run validates

The `claude -p` flags and the stream parsing against the real output (the repository fixtures are
written from the documentation), the real harness driven by `loopless bench`, the isolation of the pack.
Replace the fixtures of `tests/fixtures/claude/` with the recorded session logs of step 1.
