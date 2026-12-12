# Sourced by claude.sh and review.sh: one place for how a run isolates Claude Code from the
# machine it runs on. Without it, the user's own settings leak into every run: their MCP servers,
# plugins, skills and hooks (a hook that rewrites commands makes allowed commands refused).
#
#   --setting-sources project   not the user's settings (hooks, enabled plugins), not local ones
#   --strict-mcp-config         no MCP server (none is given with --mcp-config)
#   --disable-slash-commands    no skills
#   --tools                     only the built-in tools the run needs
#   --no-session-persistence    nothing saved to resume
# Login is kept (OAuth or key): `--bare` would drop it, so it is not used.
# `$1` is the tools, `$2` the allowed tool patterns, the rest are passed to claude.
isolated_claude() {
  tools="$1"; allowed="$2"; shift 2
  # The item's resources (read only, outside the workspace) are the one extra folder it may read.
  if [ -n "${LOOPLESS_RESOURCES:-}" ]; then set -- "$@" --add-dir "$LOOPLESS_RESOURCES"; fi
  exec claude -p --output-format stream-json --verbose \
    --setting-sources project --strict-mcp-config --disable-slash-commands \
    --tools "$tools" --allowedTools "$allowed" \
    --no-session-persistence "$@"
}
