# Running the agents in Claude Code cloud sessions

Status: written from the documentation, **not run**. The cloud sessions cannot be started from the
environment this was written in. What is tested: the command construction, the output parsing, the
branch names. What is not: everything that talks to the service.

Sources: [Claude Code on the web](https://code.claude.com/docs/en/claude-code-on-the-web) and the
[headless page](https://code.claude.com/docs/en/headless) (December 2026).

## What the documentation says

- `claude --cloud "task"` creates a cloud session on claude.ai for the current repository: the VM
  clones the GitHub remote at the current branch (push first). It works with one repository.
- Each `--cloud` command is an independent session, so cells can run in parallel.
- The CLI does not wait for the session. With a session id, `claude -p "message" --cloud <id>`
  queues a follow-up and exits.
- Results come back as a branch the session pushes, or a pull request made from claude.ai/code;
  `claude --teleport` pulls a session into a terminal.
- It needs an Anthropic account login (`claude auth login`), not Bedrock, Vertex or Foundry, and the
  organisation's `allow_remote_sessions` policy. It counts against the plan's usage limits.
- An environment sets network access, variables and a setup script; the environment chosen is
  the account's default one.

## What `agent = "cloud"` does

For each session (`agent/cloud.rs`):

1. pushes the cell's repository to `cloud.repo` (a scratch GitHub repository you own) on the branch
   `fb/<cell>-<role>-<round>-start`;
2. clones that branch and runs `claude --cloud "<prompt + where to push>" --model <model>` in the
   clone; reads `Session ID` and the link from its output;
3. polls `git ls-remote` every `poll_secs` for the branch `fb/<cell>-<role>-<round>-done`, which the
   prompt tells the session to push;
4. fetches it into the cell's repository, checks it out, and the harness scores as usual.

Config:

```toml
agent = "cloud"
[cloud]
repo = "you/factorybench-scratch"   # private, empty, you can push to it
timeout_secs = 3600
poll_secs = 30
```

## What you must provide

- `claude auth login` done as the account that has cloud sessions, and git able to push to `cloud.repo`
  (a credential helper or `gh auth setup-git`).
- A scratch GitHub repository, private, with the Claude GitHub App installed on it (otherwise the
  session may not clone it).
- A cloud environment whose setup script installs what the tasks need. The VM clones only the
  repository; the dependencies that `bench prepare` installs on your machine (`npm ci`, cargo
  caches) are not in the pushed branch. A task whose tests need them fails in the cloud unless the
  environment installs them or can reach the registries. This is the main unknown of the whole flow.

## What is unknown or missing

- The exact output of `claude --cloud` on creation (the documentation shows the output of the
  follow-up form only). The parser looks for `session_…` or `cse_…` and a `claude.ai/code` link;
  if the session id is not found the run still goes on, polling the result branch.
- Whether `--model` is honoured with `--cloud`, and which remote the CLI picks when there are
  several (the clone has only one).
- Tokens and cost: a cloud session reports neither to the CLI. The cost, tokens and speed scores of a
  cloud run are not comparable with a local run (the outcome carries zero tokens), so do not put
  both in one table.
- Review rounds multiply the sessions (reviewer, fixer): each is a new cloud session with its own
  push and clone.
- Cancel: `loopless bench` stops waiting; it cannot stop the remote session (there is no documented CLI
  call for it). Archive it from claude.ai/code.
- A self-hosted environment (`docs: self-hosted-environments`) would avoid the VM limits; not
  explored.
