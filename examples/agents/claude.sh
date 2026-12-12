#!/usr/bin/env sh
# An agent command for `loopless run`: Claude Code in headless mode, reading the item.
# Pair it with `--usage claude-stream-json` so tokens and cost reach the report.
# Knobs: MODEL (default sonnet), MAX_TURNS (30), BUDGET (1 USD, a hard stop in claude itself).
# Add a line to the item's intention for a style (for example "Finish with at most 3 short lines.").
set -eu
exec claude -p --output-format stream-json --verbose \
  --model "${MODEL:-sonnet}" --max-turns "${MAX_TURNS:-30}" --max-budget-usd "${BUDGET:-1}" \
  --permission-mode acceptEdits --no-session-persistence < "$LOOPLESS_ITEM_MD"
