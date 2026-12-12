#!/usr/bin/env sh
# Makes a tiny repository with a bug, a ready item for it, and hidden tests kept outside the repo.
# usage: examples/fixture/setup.sh DIR      (prints the commands to run next)
set -eu
dir="${1:?usage: setup.sh DIR}"
mkdir -p "$dir/repo" "$dir/hidden"
cd "$dir/repo"
git init -q -b main
git config user.email fixture@loopless
git config user.name fixture
printf '__pycache__/\n.pytest_cache/\n' > .gitignore
cat > slugify.py <<'P'
def slugify(text):
    return text.lower().replace(" ", "-")
P
cat > test_slugify.py <<'P'
from slugify import slugify


def test_spaces():
    assert slugify("Hello World") == "hello-world"
P
git add .
git commit -qm "base"
base=$(git rev-parse HEAD)
cat > "$dir/hidden/test_hidden.py" <<'P'
import sys
sys.path.insert(0, ".")
from slugify import slugify


def test_punctuation():
    assert slugify("Hello, World!") == "hello-world"


def test_repeated_separators():
    assert slugify("a  --  b") == "a-b"


def test_edges():
    assert slugify("  Trim me  ") == "trim-me"
P
cat > "$dir/item.json" <<J
{
  "schema": "loopless.item/0",
  "id": "slug-1",
  "title": "slugify keeps punctuation and repeated separators",
  "intention": "slugify(\"Hello, World!\") returns \"hello,-world!\" and slugify(\"a  --  b\") keeps the doubled separators. A slug must contain only lowercase letters, digits and single dashes, with no dash at either end.",
  "acceptance": [
    {"text": "punctuation is dropped", "proof": {"command": "python3 -c 'from slugify import slugify; assert slugify(\"Hello, World!\") == \"hello-world\"'"}},
    {"text": "separators collapse and edges are trimmed", "proof": {"command": "python3 -c 'from slugify import slugify; assert slugify(\"  a  --  b \") == \"a-b\"'"}}
  ],
  "repo": {"url": "$dir/repo", "base": "$base"},
  "check": "python3 -m pytest -q test_slugify.py"
}
J
cat <<M
fixture ready in $dir. Next:
  loopless item-check $dir/item.json
  loopless run $dir/item.json --check 'python3 -m pytest -q test_hidden.py' --overlay $dir/hidden \\
    --out $dir/out -- sh -c 'cat > slugify.py <<EOF
import re
def slugify(t):
    return re.sub(r"[^a-z0-9]+", "-", t.lower()).strip("-")
EOF
echo Fixed slugify.'
  loopless run $dir/item.json --check 'python3 -m pytest -q test_hidden.py' --overlay $dir/hidden \\
    --out $dir/out-claude --usage claude-stream-json --budget-usd 1 --timeout 300 -- examples/agents/claude.sh
M
