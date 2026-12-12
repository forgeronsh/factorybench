#!/bin/sh
# A reviewer for `loopless start --after CODER_RUN`: it gets the coder's change applied to a
# fresh checkout, then Claude Code reads the item and the change and gives a verdict.
# Knobs: MODEL (default sonnet), MAX_TURNS (15), BUDGET (1 USD).
set -eu
patch="$LOOPLESS_PREV_DIR/diff.patch"
[ -s "$patch" ] && git apply "$patch" || { echo "Nothing to review: the coder left no change."; exit 0; }
{
  cat "$LOOPLESS_ITEM_MD"
  printf '\n---\nReview the change now applied in the working tree (git diff). Do not edit files.\n'
  printf 'Check it against each acceptance criterion, run the proofs, and look for bugs the tests miss.\n'
  printf 'Finish with at most 3 short lines: approve or block, and the one reason.\n'
} | exec claude -p --output-format stream-json --verbose \
  --model "${MODEL:-sonnet}" --max-turns "${MAX_TURNS:-15}" --max-budget-usd "${BUDGET:-1}" \
  --permission-mode default --allowedTools "Read,Grep,Glob,Bash(git diff:*),Bash(python3:*)" --no-session-persistence
