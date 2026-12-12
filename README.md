<p align="center">
  <img src="assets/banner.svg" alt="loopless" width="100%" />
</p>

<p align="center">
  <strong>Run any agent on one work item. Observe it from outside. Get a report you can trust.</strong><br />
  <sub>A harness for coding agents and the benchmark that measures agent methods with it.</sub>
</p>

<p align="center">
  <a href="https://github.com/forgeronsh/loopless/actions/workflows/ci.yml"><img src="https://github.com/forgeronsh/loopless/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://github.com/forgeronsh/loopless/releases"><img src="https://img.shields.io/github/v/release/forgeronsh/loopless?style=flat-square&labelColor=0a0a0a&color=2e2e2e&label=version" alt="Version" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/forgeronsh/loopless?style=flat-square&labelColor=0a0a0a&color=2e2e2e" alt="License" /></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/forgeronsh/loopless"><img src="https://img.shields.io/ossf-scorecard/github.com/forgeronsh/loopless?style=flat-square&labelColor=0a0a0a&color=2e2e2e&label=openssf+scorecard" alt="OpenSSF Scorecard" /></a>
</p>

<p align="center">
  <a href="NOTICE.md">Task attributions</a> ·
  <a href="docs/pilot.md">Pilot playbook</a> ·
  <a href="docs/plugins.md">Plugins</a> ·
  <a href="docs/ui.md">Local UI</a> ·
  <a href="spec/README.md">Specs</a> ·
  <a href="docs/bench.md">Bench</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="SECURITY.md">Security</a>
</p>

## What it is

`loopless` runs any agent command (Claude Code, a script, another vendor's CLI) on **one work
item** in a git workspace and watches it from outside: the clock, the repository, the exit code,
a closing check. It writes a structured **session report** and emits **events** that a tracker can
subscribe to. The agent is never asked to report, to set a status or to write an activity: its
final message is the conclusion, and the evidence is what the harness saw.

`loopless bench` is the other half: it runs agent methods on real tasks with hidden tests and
scores them from the same reports ([docs/bench.md](docs/bench.md)).

What it is not: no scheduler of tickets, no PR, merge or CI, no tracker integration in the core
(a tracker is a [plugin](docs/plugins.md)), no sandbox.

## Install

Rust 1.93 (see `rust-toolchain.toml`), git, and for the examples `python3` with `pytest` and a
signed-in `claude`.

```sh
cargo install --path crates/loopless --force   # --force replaces an older build named loopless
loopless demo                                   # four throwaway agents, no model, no login
```

## Run an agent on an item

An item is a JSON file ([spec/item.md](spec/item.md)): an intention, acceptance criteria with a
proof each, and the repository at a base commit.

```sh
loopless item-check item.json                   # is it ready: a real intention, a criterion, a proof
loopless run item.json --check 'cargo test' --usage claude-stream-json -- examples/agents/claude.sh
loopless run item.json --json -- <any command>  # the full report instead of three lines
```

The summary says done, unproven (the agent said done but the check failed), blocked, or failed.
The report (`loopless.session/0`) has phases (orient, change, settle, check), what changed,
tokens and cost when the agent reports them (never a 0 for unknown), and the final message.

Documents and images for the agent go in the item's `resources`: local files, copied read only
outside the workspace, checked by hash and size, listed in the report with whether a Read call
was seen ([spec/item.md](spec/item.md), I12). Nothing is fetched from a network.

## Drive it from another agent

For a pilot (an agent or a script that only has the CLI), runs go to the background and every
command prints one short JSON object ([docs/pilot.md](docs/pilot.md)):

```sh
export LOOPLESS_HOME=~/.loopless                # items/, agents.toml, config.toml, runs/
loopless start ITEM --agent coder               # returns at once with a run id
loopless wait RUN --timeout 600                 # exit 0 done, 1 any other end, 5 still running
loopless status RUN                             # state, check, change, usage, conclusion
loopless tail RUN                               # what the agent is doing, one line each
loopless result RUN                             # its final message, verbatim
loopless start ITEM --agent reviewer --after RUN   # a reviewer on the coder's change
loopless stop RUN                               # kill the agent, recorded as killed
loopless runs                                   # all runs
```

`sh examples/pilot/setup.sh` makes a ready home with a small bug, a coder and a reviewer.

## Watch it

`loopless ui` opens a read-only view of the runs, items and a few indicators of this machine in
the terminal ([docs/ui.md](docs/ui.md)). `sh examples/ui/sample.sh` makes a home of made-up runs to
look at first.

## Events, hooks and plugins

Each session emits `work.done`, `work.unproven`, `work.blocked` or `work.failed` between
`session.started` and `session.finished`, with a stable id, so a delivery is idempotent
([spec/hooks.md](spec/hooks.md)). `loopless deliver RUN_DIR --backend DIR` replays them to a files
backend. An outside system joins as a [plugin](docs/plugins.md): a folder with a manifest and any
executable that gives items (`--source NAME`), receives events (hooks) and may add commands.
`examples/plugins/mocktracker` is a tracker made of files.

## The bench

```sh
loopless bench run -c evals/smoke.toml        # one real cell, a few dollars at most
loopless bench report runs/smoke              # scores 0 to 10 per objective
loopless bench sessions runs/smoke            # check the engine's numbers against the session reports
loopless bench baseline runs/smoke            # calibration constants (medians) of a run
```

The scores come from measurements only, over hidden tests the agent never sees. See
[docs/bench.md](docs/bench.md) for the tasks, the scale, the methods and the known limits.

## Safety

Agents run commands in a workspace on your machine. There is **no sandbox**: set `budget_usd`,
`max_turns` and `timeout` in `agents.toml`, run unattended agents only on items with proofs, and on
a machine you can afford to lose. The example Claude agents start with their own minimal setup, not
your settings, MCP servers, plugins or hooks, and a short list of allowed commands
([docs/pilot.md](docs/pilot.md)). Resources are read only as a guard, not a lock. The hidden tests of
the bench are public in `hidden/` and `loopless bench` refuses to run an agent that could see them.

## Honest state

Proven: the contracts (specs with 59 examples, conformance in Python and Rust); the harness on
scripted agents and on a real `claude` stream (parsing matches to the unit); a scripted pilot
running a coder then a reviewer; a real pilot run on one item (done, check pass, about $0.26 for the
coder); the plugin interface on a file tracker.

Not proven: any effect of a method on quality in real conditions (the first bench data is at the
ceiling); cloud sessions (specified, never run); a plugin for a real tracker (none exists);
interruption with exit code 5, `--request FILE` and program backends (specified, not built);
that the bench engine launches its agents through `loopless run` (it does not yet, so its phases are
coarse). Design notes, trials and negative results: [notes/loopless.md](notes/loopless.md).

## Getting started on the code

```bash
./scripts/setup   # the tools of .prototools (proto) and the git hooks (pre-commit)
./scripts/check   # what the CI checks
```

## Contributing

Contributions go through pull requests to `main`. Read the [contributing guide](CONTRIBUTING.md) and the [code of conduct](CODE_OF_CONDUCT.md) first.

## Security

Found a vulnerability? Do not open a public issue: report it privately as the [security policy](SECURITY.md) explains.

## License

Apache-2.0. See [LICENSE](LICENSE). Tasks keep the licences of their source repositories, see [NOTICE.md](NOTICE.md).
