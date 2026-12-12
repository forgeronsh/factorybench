#!/bin/bash
# Claude Code cloud sessions: installs proto and pre-commit when missing, then runs
# scripts/setup, so that the hooks and the tools of .prototools are ready from the first turn.
set -euo pipefail

if [ "${CLAUDE_CODE_REMOTE:-}" != "true" ]; then
  exit 0
fi

cd "${CLAUDE_PROJECT_DIR:-.}"

# renovate: datasource=github-releases depName=moonrepo/proto extractVersion=^v(?<version>.+)$
PROTO_VERSION=0.64.2
export PATH="$HOME/.proto/shims:$HOME/.proto/bin:$PATH"

# Global tools, only those missing or at another version.
if ! proto --version 2>/dev/null | grep -qx "proto $PROTO_VERSION"; then
  curl -fsSL https://moonrepo.dev/install/proto.sh | bash -s -- "$PROTO_VERSION" --yes --no-profile
fi
if ! command -v pre-commit >/dev/null 2>&1; then
  # renovate: datasource=pypi depName=pre-commit
  python3 -m pip install --quiet pre-commit==4.7.0
fi

# The tools and the hooks' environments, only when what decides them has changed.
hashes="$HOME/.cache/pre-commit/.session-start.sha256"
mkdir -p "$(dirname "$hashes")"
if ! sha256sum --check --status "$hashes" 2>/dev/null; then
  rm -f "$hashes"
  ./scripts/setup --hooks-env
  sha256sum .claude/hooks/session-start.sh scripts/setup .prototools .pre-commit-config.yaml > "$hashes"
else
  # The git hooks themselves live in .git, which a fresh checkout does not have.
  pre-commit install >/dev/null
fi

echo "export PATH=\"$HOME/.proto/shims:$HOME/.proto/bin:\$PATH\"" >> "${CLAUDE_ENV_FILE:-/dev/null}"
