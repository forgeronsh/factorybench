#!/bin/sh
# A reviewer for `loopless start --after CODER_RUN`: it gets the coder's change applied to a
# fresh checkout, then Claude Code reads the item and the change and gives a verdict.
# The limits of the run (`--max-turns`, `--budget-usd`, agents.toml) win over MAX_TURNS and BUDGET.
# Knobs: MODEL (default sonnet), MAX_TURNS (15), BUDGET (1 USD). Read-only: it may run tests,
# not edit. Same isolation as claude.sh (see _claude.sh).
set -eu
. "$(dirname "$0")/_claude.sh"
patch="$LOOPLESS_PREV_DIR/diff.patch"
if [ ! -s "$patch" ]; then
  echo "Nothing to review: the coder left no change."
  exit 0
fi
git apply "$patch"
{
  cat "$LOOPLESS_ITEM_MD"
  printf '\n---\nReview the change now applied in the working tree (git diff). Do not edit files.\n'
  printf 'Check it against each acceptance criterion, run the proofs, and look for bugs the tests miss.\n'
  printf 'Finish with at most 3 short lines: approve or block, and the one reason.\n'
} | isolated_claude "Bash,Read,Glob,Grep" \
  "Read,Glob,Grep,Bash(git diff:*),Bash(git status:*),Bash(python3:*),Bash(python:*),Bash(pytest:*),Bash(cargo:*),Bash(npm:*),Bash(pnpm:*)" \
  --model "${MODEL:-sonnet}" --max-turns "${LOOPLESS_MAX_TURNS:-${MAX_TURNS:-15}}" --max-budget-usd "${LOOPLESS_BUDGET_USD:-${BUDGET:-1}}" \
  --permission-mode default
