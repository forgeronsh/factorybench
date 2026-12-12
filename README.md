<p align="center">
  <img src="assets/banner.svg" alt="loopless" width="100%" />
</p>

<p align="center">
  <strong>A benchmark of agent methods on real TypeScript and Rust tasks.</strong><br />
  <sub>Real tasks, hidden tests, repeated runs, and a 0 to 10 score per objective computed from measurements only.</sub>
</p>

<p align="center">
  <a href="https://github.com/forgeronsh/loopless/actions/workflows/ci.yml"><img src="https://github.com/forgeronsh/loopless/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://github.com/forgeronsh/loopless/releases"><img src="https://img.shields.io/github/v/release/forgeronsh/loopless?style=flat-square&labelColor=0a0a0a&color=2e2e2e&label=version" alt="Version" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/forgeronsh/loopless?style=flat-square&labelColor=0a0a0a&color=2e2e2e" alt="License" /></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/forgeronsh/loopless"><img src="https://img.shields.io/ossf-scorecard/github.com/forgeronsh/loopless?style=flat-square&labelColor=0a0a0a&color=2e2e2e&label=openssf+scorecard" alt="OpenSSF Scorecard" /></a>
</p>

<p align="center">
  <a href="NOTICE.md">Task attributions</a> ·
  <a href="notes/existing-benchmarks.md">Existing benchmarks</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="SECURITY.md">Security</a>
</p>

## One tool: `loopless`

`loopless` runs any agent command on one standard work item, watches from outside (clock,
repository, a closing check) and writes a structured session report. The agent is never asked to
report or to update a tracker: a backend subscribes to events with hooks, and the agent's final
message is posted as the activity. `loopless bench` is the benchmark of this repository, a
consumer of the same reports. Contracts: [`spec/`](spec/README.md). Design, trials and what is not
proven: [`notes/loopless.md`](notes/loopless.md).

```sh
cargo install --path crates/loopless --force   # installs `loopless` (--force replaces an older one, such as the former `factorybench` build)
loopless demo                              # four throwaway agents, no model, no login
loopless run item.json --check 'cargo test' -- <agent command>   # --json for the report
loopless bench run -c evals/smoke.toml     # the benchmark, one cell, a few dollars at most
loopless bench baseline runs/smoke         # calibration constants (medians) of a run
```

To drive it from another agent (or a script) instead of a terminal: `loopless start ITEM --agent
NAME` returns at once, then `wait`, `status`, `tail`, `result`, `stop`, `runs`, with one short
JSON object each. See the [pilot playbook](docs/pilot.md). An outside system (a tracker) joins as a
[plugin](docs/plugins.md) that gives items and receives events, not as code in the core.

## About

`loopless bench` evaluates **agent methods** (the instructions given to an author, a coder, a reviewer), not models. It answers: is method B better than method A, on which objective, on which kind of task, and by how much beyond the noise. It does not rank models by itself, but the same tasks can be run with different models for a model-choice score.

Tasks are real fixes from open source repositories (TypeScript and Rust first, a little Python). The agent only sees a ticket and a fresh repository without upstream history; hidden tests, applied after the run, decide whether it succeeded.

## Hidden tests stay out of the agent's sight

The hidden tests, the reference patches and the frozen review cases are in this repository under `hidden/` (override with `FACTORYBENCH_HIDDEN`):

```text
hidden/
  tasks/<task-id>/gold.patch, test.patch, files/
  reviews/<case>.json, <case>.diff
```

They are public on purpose, so the one rule that matters is that the agent under test never sees them during a run. `bench prepare` builds the workspace from the upstream repository at the base commit plus the ticket, in a directory of your choice outside this repository, and then runs a leak check that fails if any file of `hidden/` (matched by content) is present in that workspace. Run the system under test with that workspace as its only working directory. Hidden tests are applied by `bench score`, after the run, on a copy. See [notes/contamination.md](notes/contamination.md).

## Use

Prerequisites: git, Python 3 (standard library only), and per task: node 22 with npm and pnpm, Rust stable with cargo, Python with pytest and mpmath. A warmed copy of each repository is cached in `~/.cache/factorybench` (`BENCH_CACHE` to change), about 9 GB for the 12 tasks.

```sh
./bench list
./bench validate <task>                 # base must fail the hidden tests, base + gold patch must pass
./bench prepare <task> /tmp/runs/A/<task>/r1   # fresh repo, no upstream history, ticket in tickets/, local origin
# ... the system under test works in /tmp/runs/A/<task>/r1 ...
./bench score <task> /tmp/runs/A/<task>/r1
./report.py record results/mylabel/runs.jsonl <task> <method> 1 /tmp/runs/A/<task>/r1 <tokens> <tool_calls> <seconds> [review_rounds] [review_tokens]
./report.py report results/mylabel/runs.jsonl --md results/mylabel/report.md
./report.py ab results/mylabel/runs.jsonl <methodA> <methodB>
```

Rules of a measured run: score runs one at a time (parallel Rust scoring produced a flaky failure; `bench score` retries a failure once and records it); at least 3 runs per task and method; run the same tasks for every method; never tune a method on the tasks you report, keep some aside as a holdout.

## The bench: `loopless bench`

`loopless bench` is the autonomous form of the bench, a Rust command line tool. It runs the cells (task x method x model x run) in parallel, drives the agents, scores each cell with the harness, writes the same `runs.jsonl` rows as `report.py`, and can be stopped and resumed. The design and what it takes from other runners are in [notes/runner.md](notes/runner.md).

```sh
cargo build --release            # target/release/loopless (Rust 1.93, see rust-toolchain.toml)
loopless bench doctor                        # what a real run needs: claude, login, harness, hidden pack
loopless bench validate                      # the method specs of methods/ and the files they read
loopless bench plan -m raw -m v2 -t 'ts-0*' --runs 3                   # what a run would do, without running
loopless bench run --agent mock -m raw -m old -m v2 -t 'ts-0*' --runs 2   # whole machinery, no model, no cost
loopless bench run -c examples/loopless.toml                       # a real run from a config file
loopless bench resume runs/first-comparison                            # after Ctrl-C, a crash or the budget
loopless bench report runs/first-comparison                            # scores, report.md, report.json
loopless bench report results/first-data/runs.jsonl                    # also reads the rows of report.py
```

Run it for real on a machine you do not mind losing: the agents run commands in the repositories, and the task setups run `npm ci`, cargo builds and the like. You need Claude Code (`claude` on the PATH, logged in with `claude auth login`, or `ANTHROPIC_API_KEY`), the private hidden pack (`--hidden` or `FACTORYBENCH_HIDDEN`), and the toolchains of the tasks you pick (see Use above). `--agent claude` is the default; `--agent mock` needs none of this.

### Config and flags

A config file (see [examples/loopless.toml](examples/loopless.toml), every key commented) and flags describe a run; a flag wins over the file. The main knobs:

| What | Config | Flag |
| --- | --- | --- |
| tasks (globs on ids), languages, tiers | `select.tasks`, `langs`, `tiers` | `-t`, `--lang`, `--tier` |
| methods, models, runs per cell | `select.methods`, `models`, `runs` | `-m`, `-M`, `-r` |
| cells at once | `concurrency.cells` | `-j` |
| distinct tasks at once | `concurrency.tasks` | `--max-tasks` |
| sessions per model | `concurrency.per_model`, `model_default` | `--per-model opus=2` |
| scorings at once (keep 1) | `concurrency.score` | |
| cell timeout, budget, retries | `limits.*` | `--timeout`, `--budget-usd` |
| the agent | `agent` | `--agent claude\|mock\|cloud` |
| output | `out`, `work` | `-o`, `--work` |

Screens: `--ui tui` (default on a terminal), `plain` (log lines for CI, `-v` adds the session lines), `json` (one event per line), `quiet`. Exit code 0 when every cell has a verdict, 1 when some cells ended in an infrastructure error, 130 when cancelled, 3 when the budget stopped it, 2 on a usage error. Ctrl-C (or `q`) stops the sessions and their process groups, keeps every finished result, and prints the `loopless bench resume` command; a second Ctrl-C quits at once.

```text
runs/<name>/run.json            manifest: the config, a digest of each method, the cells
runs/<name>/runs.jsonl          one row per finished cell (the format of report.py)
runs/<name>/cells/<id>/result.json   written last: its presence means the cell is done
runs/<name>/cells/<id>/logs/    raw output of each agent session
runs/<name>/events.jsonl        every event, with a timestamp
runs/<name>/report.md, report.json
```

`loopless bench resume` refuses to continue if a method spec or its instruction files changed since the run began (they would no longer be comparable); `--force` overrides it.

### Methods

A method is a TOML file in [methods/](methods/): the roles (author, coder, reviewer, fixer), their instruction files, a model per role, budgets, tools and the review policy. `loopless bench validate` checks it, `loopless bench prompt <method> <task> <role> --run-dir <dir>` prints what an agent would get, and the skill `fb-method` documents the format. Three specs ship: `raw` (the baseline: the raw ticket), `old` (the current Nanofactory method) and `v2` (the proposal of forgeronsh/nanofactory PR 73; set `V2_DIR` to `proposals/v2/plugin` of that branch, and `NANOFACTORY_DIR` for `old`). The same specs drive the subagent form.

### The screen

The frames below are produced by `loopless bench run --agent mock --ui snapshot` (a mock run: no model, the numbers mean nothing).

```text
┌ loopless  run · mock agent · /tmp/fbs/out RUNNING ───────────────────────────────────────────────────────────────────────────────────┐
│███████████████████████████████████████████████████████████15/30  50%                                                           │
│ ● 5 running  ✓ 11 pass  ✗ 4 fail  ! 0 error  · 10 queued                                                                       │
│ elapsed 4s  ETA 5s  tokens 1.7M  cost $24.99  parallel 4                                                                       │
└────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
┌ cells · filter: all · sort: status · 30 shown ─────────────────────────────────────────────────────────────────────────────────┐
│    task                                                 method   model        run  stage          time    tokens  $       tools│
│▶⠋  ts-03-remeda-lazy-fractional-…                       old      sonnet       r1   reviewer       2s      154k    0.86    9    │
│ ⠋  ts-03-remeda-lazy-fractional-…                       old      opus         r1   reviewer       2s      97k     2.71    9    │
│ ⠋  ts-03-remeda-lazy-fractional-…                       v2       opus         r1   coder          0s      29k     0.82    7    │
│ ⠋  ts-04-vue-sync-watch-order                           old      sonnet       r1   reviewer       0s      88k     0.49    10   │
│ ⠋  ts-04-vue-sync-watch-order                           old      opus         r1   coder          0s      20k     0.56    2    │
│ ✗  ts-01-ts-pattern-unprintable-…                       old      sonnet       r1   done           2s      259k    1.44    12   │
│ ✗  ts-01-ts-pattern-unprintable-…                       raw      opus         r1   done           1s      82k     2.28    7    │
│ ✗  ts-02-pathe-resolve-unc                              old      sonnet       r1   timeout        0s      31k     0.17    6    │
│ ✗  ts-02-pathe-resolve-unc                              old      opus         r1   timeout        0s      31k     0.88    4    │
│ ·  ts-04-vue-sync-watch-order                           raw      sonnet       r1                                               │
│ ·  ts-04-vue-sync-watch-order                           raw      opus         r1                                               │
│ ·  ts-04-vue-sync-watch-order                           v2       sonnet       r1                                               │
│ ·  ts-04-vue-sync-watch-order                           v2       opus         r1                                               │
└────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
┌ ts-03-remeda-lazy-fractional-counts__old__sonnet__r1 · following ──────────────────────────────────────────────────────────────┐
│Read src/lib.rs                                                                                                                 │
│Edit src/lib.rs                                                                                                                 │
│Edit src/lib.rs                                                                                                                 │
│Bash git diff --stat                                                                                                            │
│Bash ./scripts/check                                                                                                            │
│── reviewer (sonnet) ──                                                                                                         │
│mock reviewer on sonnet (seed 11)                                                                                               │
│Edit tests/main.rs                                                                                                              │
│Read src/lib.rs                                                                                                                 │
│Bash ./scripts/check                                                                                                            │
└────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 q  cancel  p  pause  tab  scores  j/k  move  f  filter  s  sort  enter  log  ?  help
```

The second tab shows the live 0 to 10 scores of the cells finished so far:

```text
┌ loopless  run · mock agent · /tmp/fbs/out FINISHED ──────────────────────────────────────────────────────────────────────────────────┐
│██████████████████████████████████████████████████████████30/30  100% ██████████████████████████████████████████████████████████│
│ ● 0 running  ✓ 25 pass  ✗ 5 fail  ! 0 error  · 0 queued                                                                        │
│ elapsed 10s  ETA done  tokens 3.2M  cost $49.55  parallel 4                                                                    │
└────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
┌ live scores (0 to 10, finished cells only) ────────────────────────────────────────────────────────────────────────────────────┐
│                                                                                                                                │
│run: 30 runs, 5 tasks, cost $49.55                                                                                              │
│                                                                                                                                │
│Scores per method (0 to 10)                                                                                                     │
│method  pass  overall  core  success  reliab.  cost  speed  scope  msgs  review  tokens  time  $/run                            │
│────────────────────────────────────────────────────────────────────────────────────────────────────                            │
│old     7/10      5.2   5.1      7.0      6.0   1.0    0.9   10.0   2.1     7.8    160k  685s  $2.28                            │
│raw     9/10      8.2   8.2      9.0      8.0   8.4    4.2   10.0   7.5     n/a     62k  121s  $1.05                            │
│v2      9/10      7.5   7.5      9.0      8.0   5.3    3.7   10.0   6.4     8.6    100k  129s  $1.62                            │
│                                                                                                                                │
│Scores per method and model                                                                                                     │
│method / model  pass  overall  core  success  reliab.  cost  speed  scope  msgs  review  tokens  time  $/run                    │
│────────────────────────────────────────────────────────────────────────────────────────────────────────────                    │
│old / opus       4/5      6.4   6.1      8.0      8.0   2.0    1.6   10.0   4.1    10.0    126k  648s  $3.50                    │
│old / sonnet     3/5      4.3   4.4      6.0      6.0   0.1    0.2   10.0   0.1     5.5    193k  721s  $1.07                    │
│raw / opus       4/5      7.6   7.7      8.0      8.0   7.5    4.3   10.0   6.1     n/a     64k  114s  $1.77                    │
│raw / sonnet     5/5      9.1   9.1     10.0     10.0   9.3    4.1   10.0   9.0     n/a     60k  129s  $0.33                    │
│v2 / opus        4/5      6.9   6.8      8.0      8.0   4.8    2.0   10.0   6.0     8.0     96k  156s  $2.66                    │
│v2 / sonnet      5/5      8.5   8.5     10.0     10.0   5.8    5.4   10.0   6.7     9.2    104k  102s  $0.57                    │
│                                                                                                                                │
│Paired comparisons (95% bootstrap over tasks)                                                                                   │
│  raw vs old: pass +0.20 [+0.00, +0.60] not distinguishable from 0; tokens x0.67 [x0.47, x1.17] not distinguishable from 1 (5 pa│
│  v2 vs old: pass +0.20 [-0.20, +0.70] not distinguishable from 0; tokens x0.67 [x0.44, x1.22] not distinguishable from 1 (5 pai│
│  v2 vs raw: pass +0.00 [-0.30, +0.30] not distinguishable from 0; tokens x1.01 [x0.78, x1.29] not distinguishable from 1 (5 pai│
│                                                                                                                                │
│(press 2 or tab to come back to the cells)                                                                                      │
└────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
 q  quit  tab  scores  j/k  move  f  filter  s  sort  enter  log  ?  help
```

Keys: `j k` move, `f` filter (running, fail+error, done, queued), `s` sort, `tab` scores, `enter` log full screen, `p` pause, `q` cancel, `?` help.

### Subagent form

Without the CLI, Claude can run the bench with subagents (less objective, practical): the skills `fb-subagents` (run) and `fb-method` (write a method) are in `.claude/skills/`. They use the same method specs and `loopless bench prompt`, score with `bench` and `report.py record`, and read the results with `loopless bench report`.

### Cloud sessions and other agents

`agent = "cloud"` runs each session as a Claude Code cloud session: specified and coded from the documentation, **not tested** (see [notes/cloud.md](notes/cloud.md) for what it needs and what is unknown). Another agent (Codex, a script) is one more implementation of the `Agent` trait: see "Adding an agent" in [notes/runner.md](notes/runner.md).

### What is tested, and what is not

Tested in CI: the method specs, the scores against `report.py`, the parsing and command construction of `claude -p` on fixtures, process timeout and group kill, the mock agent, the whole runner end to end on the mock (parallel cells, resume, Ctrl-C then resume without duplicates), the UI on a fake terminal. **Not tested**: the real `claude -p` (the fixtures in `crates/loopless/tests/fixtures/claude/` were written from the documented schema, not recorded, replace them with recordings), the real harness with the hidden pack driven by `loopless bench`, the cloud agent.

With more than one model, `loopless bench report` also prints the model-choice score of `modelscore.py` (per language, over every method; see `docs/model-score.md`). The port is checked against the python tool on `results/model-sample`.

## Objectives and scale

Every run gives raw numbers. Each objective becomes a score from 0 to 10; a task's score is the mean over its runs; a method's score is the mean over tasks.

| Objective | Measure | 10 | 0 | Weight |
| --- | --- | --- | --- | --- |
| success | hidden tests pass | pass | fail | 30 |
| reliability | all runs of a task pass (pass^k, as in tau-bench) | all pass | one fails | 15 |
| cost | tokens of the author plus of the review, log scale | 60k or less | 200k or more | 20 |
| speed | wall time, log scale | 30 s or less | 300 s or more | 10 |
| scope | files changed that the real fix and its tests did not touch, minus 2.5 per file | none | 4 files or more | 10 |
| messages | words of the comments the method writes, log scale (n/a if none) | 60 words or less | 250 or more | 5 |
| review | rounds needed (1 = 10, 2 = 6, 3 or more = 0), n/a without review | 1 round | 3 or more | 10 |

A failed run scores 0 on cost and speed: a cheap failure is not a saving. `overall` renormalises over the objectives a method has; `core` uses only success, reliability, cost, speed and scope, the fair column to compare methods that differ in messages and review. The anchors are in `report.py` (`ANCHORS`, `WEIGHTS`): change them for all methods at once.

Why: success and reliability carry 45 % because a cheap and wrong method is useless, and reliability separates a method that always works from one that works on average; log scales because doubling tokens matters the same at 60k as at 120k; the token floor is about 50k (base context of a subagent), so 60k is the best a method can really do.

## Optimising with it

`report.py report` lists the weakest objectives per method and results per tier and language. `report.py ab A B` compares two variants task by task with a bootstrap interval over tasks, and says "NOT distinguishable" when the interval contains no change. To A/B one instruction: copy the prompt, change one rule, run both variants on the same tasks at least 3 times each, compare.

## Roles and mixes

The same tasks evaluate each role alone (`report.py roles runs.jsonl <dir>`): the coder on its result before review, the reviewer on frozen diffs (`bench case-prepare`, `bench case-validate`; detection 50, no false alarm 30, cost 20), the author on what its ticket lets a fixed coder do (hidden pass 50, coder tokens 30, ticket length 20). A mix is a cell (author, coder, reviewer); main effects come from cells that differ in one role only.

## Choosing a model

`modelscore.py` scores models per task type from measured runs (pass rate with interval, stability, cost per success, Pareto front). See [docs/model-score.md](docs/model-score.md).

## Tasks

| Task | Language | Tier | License |
| --- | --- | --- | --- |
| `py-01-sympy-rational-strings` | python | 1 | BSD-3-Clause |
| `py-02-sympy-dimension-add` | python | 3 | BSD-3-Clause |
| `rs-01-gitignore-bare-negation` | rust | 1 | Unlicense OR MIT |
| `rs-02-smart-case-inline-flags` | rust | 2 | MIT OR Apache-2.0 |
| `rs-03-unrestricted-partial-override` | rust | 3 | MIT OR Apache-2.0 |
| `rs-04-cache-build-progress-stdout` | rust | 3 | MIT OR Apache-2.0 |
| `rs-05-invert-max-count-context` | rust | 4 | Unlicense OR MIT |
| `ts-01-ts-pattern-unprintable-input` | typescript | 1 | MIT |
| `ts-02-pathe-resolve-unc` | typescript | 2 | MIT |
| `ts-03-remeda-lazy-fractional-counts` | typescript | 3 | MIT |
| `ts-04-vue-sync-watch-order` | typescript | 3 | MIT |
| `ts-05-ufo-base-segment-boundary` | typescript | 4 | MIT |

Tiers go from 1 (one-file fix) to 4 (subtle behaviour that a ticket can state and a hasty fix misses). Selection rules: permissive licence, base commit, gold patch and test patch available, hidden command fails at base and passes with the gold patch, ticket understandable without the patch, tests run in under 5 minutes, preference for fixes dated after model cutoffs. Attributions are in [NOTICE.md](NOTICE.md); the study of existing benchmarks is in [notes/existing-benchmarks.md](notes/existing-benchmarks.md).

## Known limits

- No sandbox: a determined agent could read the harness. Check traces if you suspect it.
- Scope detection is a file-level heuristic: a Rust unit test inside the fixed file or a changelog line can look out of scope (`scope_extra` in `task.json`, `CHANGELOG.md` always allowed).
- Tokens are subagent totals (cache included, about 50k of base context per run), not billed tokens.
- The first data saturates: every run passes, so success does not discriminate yet. Harder tasks are the next step.

## Getting started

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
