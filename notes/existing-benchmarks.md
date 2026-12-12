# Existing benchmarks: what they do, what factorybench borrows

Read 2026-12-11; claims only from linked pages.

| Benchmark | Measures | How tasks are chosen | Hidden tests | Noise handling | Link |
|---|---|---|---|---|---|
| SWE-bench | Patch fixes a real GitHub issue (Python, 12 repos, 2,294 tasks) | About 90k PRs, then attribute filter (merged, resolves an issue, touches tests), then execution filter (at least one FAIL_TO_PASS test, no install or runtime error) | Yes. Resolved means the patch applies and all tests pass | None: % resolved, single run | https://arxiv.org/html/2310.06770 |
| SWE-bench Verified | Same, on 500 tasks | 3 annotators per sample (93 devs, 1,699 samples), scoring underspecification and tests that reject valid fixes from 0 to 3. Severe labels removed: 68.3% filtered out. Docker harness | FAIL_TO_PASS (issue fixed) plus PASS_TO_PASS (nothing broken) | Difficulty buckets | https://openai.com/index/introducing-swe-bench-verified/ |
| SWE-bench Multilingual | 300 tasks, 42 repos, 9 languages including TS and Rust | Top-starred repos with buildable, fast tests (about 30% of repos dropped). PR must add a test, issue must be specific enough, every task checked by hand with the gold patch | F2P and P2P | none stated | https://www.swebench.com/multilingual.html |
| Multi-SWE-bench | 1,632 tasks in Java, TS, JS, Go, Rust, C, C++ | 2,456 candidates, kept after review by 68 expert annotators | yes | none stated | https://arxiv.org/abs/2504.02605 |
| SWE-bench-Live | 1,319 tasks from issues since 2024, 93 repos | Automated pipeline with regular (stated as monthly) refresh. Lite and Verified frozen, new issues go to test | yes | Contamination: fresh issues. Trajectories required since Aug 2026 to prove no ground-truth access | https://arxiv.org/abs/2505.23419, https://swe-bench-live.github.io/ |
| Aider polyglot | 225 Exercism exercises in 6 languages (incl. Rust, Python) | Out of 697, kept those solved by 3 or fewer of 7 models | Test source never shown, only the failure output (first 50 lines, timing stripped) on try 2 | Reports pass rate 1 and 2, cost, well-formed edit % | https://aider.chat/2024/12/21/polyglot.html, https://aider.chat/docs/benchmarks.html, https://aider.chat/docs/leaderboards/ |
| Terminal-Bench | End-to-end terminal tasks, about 100 (beta) | Each task: English instruction, test script, oracle solution | Test script | Oracle proves each task is solvable | https://github.com/laude-institute/terminal-bench |
| tau-bench | Agent with tools and policy, simulated user | Annotated goal DB state | State check | pass^k = E[C(c,k)/C(n,k)], meaning all k trials succeed. At least 3 trials per task. gpt-4o pass^8 below 25% (retail) | https://arxiv.org/html/2406.12045 |
| METR time horizon | Task length (in human time) that AI completes at 50% | Experts timed on RE-Bench, HCAST and 66 short tasks | n/a | Horizon doubles about every 7 months | https://arxiv.org/abs/2503.14499 |
| SWE-Lancer | 1,400+ Upwork tasks worth $1M | Real payouts from $50 to $32k | E2E tests triple-verified by engineers | Scored in dollars earned | https://arxiv.org/abs/2502.12115 |

## Findings on noise, cost and gaming

- On SWE-bench Verified, 10 runs of 6 configurations: single-run pass@1 varies by 2.2 to 6.0 pts with SD above 1.5 pts even at temperature 0, so gains of 2 to 3 pts can be noise. Recommends several runs, power analysis, and reporting pass@k and pass^k. https://arxiv.org/abs/2602.07150
- Report SEM with every score, cluster SEs by group, resample per question, compare paired per question, and size the eval with power analysis. https://www.anthropic.com/research/statistical-approach-to-model-evals
- Accuracy-only evals produce needlessly costly agents, so optimize cost and accuracy together and keep holdout sets against overfitting. https://arxiv.org/abs/2407.01502. HAL plots the cost vs accuracy Pareto frontier ("100x more expensive while only being 1% better"). https://hal.cs.princeton.edu/
- SWE-Bench+: 32.67% of successful patches had the solution leaked in the issue or comments, and 31.08% passed only because tests were weak. Filtering both cut the rate from 12.47% to 3.97%. https://arxiv.org/abs/2410.06992
- Git-history leak: in an old checkout, agents ran `git log --all` or `git show` to read the gold fix. Mitigations were scrubbing history after the base commit, banning those commands, and auditing traces for issue IDs. (search snippets, not verified in full text): https://arxiv.org/pdf/2610.24206, https://arxiv.org/pdf/2606.17454

## What factorybench borrows

1. **Hidden F2P plus P2P tests.** Resolved means all F2P and P2P tests pass. Tests stay outside the agent workspace and are copied in only after the run (SWE-bench, Aider).
2. **Every task is validated.** It ships an oracle solution. Without the gold patch the F2P tests must fail and P2P must pass. With it, everything must pass on 3 consecutive runs (Terminal-Bench, SWE-bench execution filter). Flaky tasks are dropped.
3. **Spec quality filter.** The statement must be solvable without the gold diff, must not spell out the fix (SWE-Bench+ leakage), and its tests must accept any valid fix (Verified criteria). Tag each task with a human-time bucket.
4. **Reruns.** k=3 runs per task and method (the minimum in tau-bench), raised to 5 when two methods differ by less than the CI. Report pass@1 as the mean, plus pass^3 (all 3 succeed) as the stability objective.
5. **Intervals.** Score ± 1.96·SEM clustered by task. When comparing methods, use the paired difference per task (Anthropic). Never declare a winner on a single run (2602.07150).
6. **Cost.** Report tokens and $ per run, cost per resolved task, wall time and tool calls. Plot each method on a cost vs pass@1 Pareto chart (HAL, AI Agents That Matter). The 0 to 10 cost and speed scores are relative to the median of the reference method.
7. **Anti-contamination.** The workspace is a fresh `git init` at the base state with no upstream history and no tests dir. Trajectories are kept and grepped for reads of hidden paths or the oracle, and any hit fails the run. Prefer tasks written for us or upstream commits after the model cutoff (SWE-bench-Live). Keep a holdout split that is never used to tune methods.
8. **Difficulty selection.** Drop tasks every method solves 3/3 (Aider polyglot kept only tasks that 3 or fewer of 7 models solved), so the set keeps separating methods.

## What we cannot replicate here and why

- **Scale.** Hundreds to thousands of tasks (SWE-bench, Multi-SWE-bench) need large compute and annotator budgets. With about 10 to 30 tasks the CIs will be wide, so only large effects can be detected.
- **Human annotation.** Verified used 3 annotators per sample and Multi-SWE-bench used 68 experts. We have one reviewer plus an agent check, so the spec-quality labels are less robust.
- **Human time baselines (METR).** Not timed, so buckets are estimates.
- **Monthly fresh-issue pipeline (Live).** No automated repo-to-Docker pipeline. Contamination control relies on hand-written or post-cutoff tasks.
- **pass^8 and 40-trial estimates (tau-bench).** Too expensive per method, so we cap at k=3 to 5.
