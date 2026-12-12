#!/usr/bin/env sh
# Makes a home for a pilot: one item (a small bug), two agents (a coder and a reviewer, both
# Claude Code headless) and the mock tracker plugin. Nothing else is touched.
# usage: examples/pilot/setup.sh [HOME_DIR]     default /tmp/loopless-pilot
set -eu
for need in git python3 claude; do
  command -v "$need" > /dev/null || { echo "setup: $need is required and not on PATH" >&2; exit 1; }
done
python3 -m pytest --version > /dev/null 2>&1 || { echo "setup: pytest is required: python3 -m pip install pytest" >&2; exit 1; }
here="$(cd "$(dirname "$0")/.." && pwd)"
home="${1:-/tmp/loopless-pilot}"
mkdir -p "$home/items" "$home/plugins/mocktracker"
sh "$here/fixture/setup.sh" "$home/fixture" > /dev/null
cp "$home/fixture/item.json" "$home/items/slug-1.json"
cp "$here/plugins/mocktracker/plugin.toml" "$here/plugins/mocktracker/mocktracker.sh" "$home/plugins/mocktracker/"
cat > "$home/agents.toml" <<A
[agents.coder]
argv = ["sh", "$here/agents/claude.sh"]
usage = "claude-stream-json"
stdin = "none"
check = "python3 -m pytest -q"
overlay = "$home/fixture/hidden"
timeout = 900
budget_usd = 1.0
max_turns = 30

[agents.reviewer]
argv = ["sh", "$here/agents/review.sh"]
usage = "claude-stream-json"
timeout = 600
budget_usd = 1.0
max_turns = 15
A
cat <<M
home ready: $home
  export LOOPLESS_HOME=$home
  loopless start slug-1 --agent coder          # returns at once with a run id
  loopless wait slug-1.coder.1 --timeout 600   # exit 0 when done
  loopless tail slug-1.coder.1
  loopless start slug-1 --agent reviewer --after slug-1.coder.1
  loopless wait slug-1.reviewer.1 --timeout 600
  loopless result slug-1.reviewer.1
  loopless runs
M
