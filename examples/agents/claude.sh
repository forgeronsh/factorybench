#!/bin/sh
# An agent command for `loopless run`: Claude Code in headless mode, reading the item.
# Pair it with `--usage claude-stream-json` so tokens and cost reach the report.
# The limits of the run (`--max-turns`, `--budget-usd`, agents.toml) win over MAX_TURNS and BUDGET.
# Knobs: MODEL (default sonnet), MAX_TURNS (30), BUDGET (1 USD, a hard stop in claude itself),
# ALLOWED (the commands it may run, default below). It runs with its own minimal setup, not yours
# (see _claude.sh). Add a line to the item's intention for a style ("Finish with at most 3 short lines.").
set -eu
. "$(dirname "$0")/_claude.sh"
isolated_claude "Bash,Read,Edit,Write,Glob,Grep" \
  "${ALLOWED:-Read,Edit,Write,Glob,Grep,Bash(python3:*),Bash(python:*),Bash(pytest:*),Bash(git status:*),Bash(git diff:*),Bash(git add:*),Bash(git commit:*),Bash(ls:*),Bash(cargo:*),Bash(npm:*),Bash(pnpm:*)}" \
  --model "${MODEL:-sonnet}" --max-turns "${LOOPLESS_MAX_TURNS:-${MAX_TURNS:-30}}" --max-budget-usd "${LOOPLESS_BUDGET_USD:-${BUDGET:-1}}" \
  --permission-mode acceptEdits < "$LOOPLESS_ITEM_MD"
