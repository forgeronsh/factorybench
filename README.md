<p align="center">
  <img src="assets/banner.svg" alt="factorybench" width="100%" />
</p>

<p align="center">
  <strong>A benchmark of agent methods on real TypeScript and Rust tasks.</strong><br />
  <sub>Real tasks, hidden tests, repeated runs, and a 0 to 10 score per objective computed from measurements only.</sub>
</p>

<p align="center">
  <a href="https://github.com/forgeronsh/factorybench/actions/workflows/ci.yml"><img src="https://github.com/forgeronsh/factorybench/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://github.com/forgeronsh/factorybench/releases"><img src="https://img.shields.io/github/v/release/forgeronsh/factorybench?style=flat-square&labelColor=0a0a0a&color=2e2e2e&label=version" alt="Version" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/forgeronsh/factorybench?style=flat-square&labelColor=0a0a0a&color=2e2e2e" alt="License" /></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/forgeronsh/factorybench"><img src="https://img.shields.io/ossf-scorecard/github.com/forgeronsh/factorybench?style=flat-square&labelColor=0a0a0a&color=2e2e2e&label=openssf+scorecard" alt="OpenSSF Scorecard" /></a>
</p>

<p align="center">
  <a href="NOTICE.md">Task attributions</a> ·
  <a href="notes/existing-benchmarks.md">Existing benchmarks</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="SECURITY.md">Security</a>
</p>

## About

factorybench evaluates **agent methods** (the instructions given to an author, a coder, a reviewer), not models. It answers: is method B better than method A, on which objective, on which kind of task, and by how much beyond the noise. It does not rank models by itself, but the same tasks can be run with different models for a model-choice score.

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
