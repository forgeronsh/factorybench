# Widening factorybench: making it discriminate

Context: 12 tasks, every method passes, so the benchmark is saturated. Below: what discriminating benchmarks do, a recipe for harder tasks, review oracles, statistics, and cost-aware scoring.

## 1. Design choices that make a benchmark discriminate

| Benchmark | Lever | Numbers | Source |
|---|---|---|---|
| SWE-bench Pro | Drop trivial 1-10 line edits, keep multi-file; GPL and private repos against contamination | Gold patch avg 107.4 lines over 4.1 files; launch top scores about 23% (GPT-5 23.3%, Opus 4.1 23.1%) vs 70%+ on Verified; paper's latest version: below 45% | https://arxiv.org/html/2509.16941v2 , https://labs.scale.com/leaderboard/swe_bench_pro_public |
| SWE-bench Verified (counter-example) | No size filter | 161 of 500 tasks need only 1-2 changed lines | https://arxiv.org/html/2509.16941v2 |
| SWE-bench-Live | Only issues created after a date, monthly refresh | Best agent 19.25% Live vs 43.20% Verified for the same setup; 1,565 tasks / 164 repos (June 2025) | https://arxiv.org/html/2505.23419v2 , https://swe-bench-live.github.io |
| Multi-SWE-bench | Human difficulty tiers; cross-file issues | TS/JS patches usually under 3 hunks and under 2 files; Rust/C++ some over 200 lines and 7 files; resolve rate falls with difficulty and on cross-file issues; 1,632 kept of 2,456 candidates by 68 annotators | https://arxiv.org/html/2504.02605v1 |
| SWE-Lancer | End-to-end tests triple-verified by engineers; payout only if all tests pass; dollar-weighted score | 1,400+ tasks, $50 to $32,000 each, $1M total; private holdout | https://arxiv.org/abs/2502.12115 |
| Terminal-Bench 2.0 | Curated hard set; dropped easier and unreproducible tasks; tests check final container state | 89 tasks; 95% CI shown; leaderboard median 44%; top 10 CIs overlap heavily | https://arxiv.org/html/2601.11868v1 , https://www.snorkel.ai/blog/terminal-bench-2-0/ |
| DeepSWE (2026) | Tasks written from scratch, never merged upstream (no leak); hand-written verifiers accepting any valid implementation | 113 tasks, 91 repos, 5 languages; solutions touch about 5.5x more code than SWE-bench Pro; verifier vs LLM judge disagreement 1.4% vs 32.4% for Pro's inherited tests; CI = pass@1 +/- 1.96 SE across repeated runs | https://arxiv.org/abs/2607.07946 |
| LiveCodeBench | Tag every problem with release date, score only post-cutoff problems | DeepSeek drops on LeetCode problems after Aug/Sep 2023; GPT-4o drops after Nov 2023 | https://arxiv.org/html/2403.07974v2 |
| Aider polyglot | Keep only the hardest items | 225 hardest of 697 Exercism exercises after old set passed 80% | https://aider.chat/2024/12/21/polyglot.html |
| Commit0 | Whole-library generation, graded by unit-test pass rate (partial credit) | 6% of unit tests on all libraries, 17% (26% with feedback) on easier ones | https://arxiv.org/html/2412.01769v1 |
| tau-bench | Repeated trials, pass^k | gpt-4o under 50% pass^1, under 25% pass^8 (retail) | https://arxiv.org/pdf/2406.12045 |

Takeaways: (a) filter out small edits (min about 10 lines, multi-file); (b) hidden behavioural tests, but audit them (inherited tests reject valid solutions about 1/3 of the time per DeepSWE); (c) post-cutoff or never-published tasks; (d) keep tasks only if strong models fail some of the time; (e) partial credit (unit-test fraction, 0-10) and repeated trials add resolution; (f) report CIs, because top entries usually overlap.

## 2. Recipe for tier-5 tasks from real post-2026-06 TS and Rust fixes

Model cutoff here is June 2026, so mine PRs merged after 2026-06-30 (LiveCodeBench / SWE-bench-Live logic, sources above).

1. Candidate mining: merged PRs in active TS and Rust repos, linked to an issue, that add or modify tests (SWE-bench-Live style: https://arxiv.org/html/2505.23419v2).
2. Static filters: non-test diff >= 30 lines and >= 3 files (SWE-bench Pro floor is 10 lines, avg 107 / 4.1 files); >= 3 fail-to-pass tests plus the existing pass-to-pass suite; no pure docs, deps or formatting PRs. For TS prefer cross-module changes since TS patches skew small (Multi-SWE-bench, https://arxiv.org/html/2504.02605v1).
3. Validity: tests fail before, pass after, three times each (flakiness check); write the issue text yourself so it does not reveal the patch.
4. Test audit: run 2 alternative correct solutions (or an LLM judge) against the hidden tests; drop tasks whose tests reject valid alternatives (DeepSWE 32.4% finding, https://arxiv.org/abs/2607.07946).
5. Cheap saturation screen (cascade): run the cheapest model (Haiku) once; if it passes, drop. Then run the strongest default method 2-3 times; keep tasks with success in roughly 10% to 80% (Aider style "hardest but solvable", https://aider.chat/2024/12/21/polyglot.html). Tasks at 0% for everyone also do not discriminate, keep a few as a ceiling.
6. Contamination probe: give the model only the issue title and repo and ask for the patch; drop tasks where it reproduces the gold diff (LiveCodeBench rationale).
7. Keep the hidden pack private and refresh a share each quarter (SWE-Lancer / SWE-bench Pro holdouts).

## 3. Subtle-defect review cases with an oracle

Oracle sources:
- Injected issues on real merged PRs: Qodo benchmark, 100 PRs, 580 human-validated injected issues, 8 repos, 7 languages; a hit needs a correct description plus file and line (https://qodo.ai/ai-code-review-benchmark/ , https://gitlab.com/gitlab-org/gitlab/-/issues/590266).
- Known bug-introducing commits: Greptile-style 50 bug-fix PRs traced back to the PR that introduced the bug, one target bug each; Augment added golden comments to the same 50 (https://www.augmentcode.com/guides/ai-code-review-accuracy). Finding the introducing commit with SZZ is noisy (recall 0.552 on Linux; 37.9% of introducing commits not in file history), so verify by hand (https://arxiv.org/html/2604.02665v1 , https://arxiv.org/pdf/2308.05060).
- Seeded known error pattern on hard PRs: CodeRabbit internal set of 25 (via the Augment guide above).
- Practical oracle for factorybench: take a recent fix PR, revert only the guard (bounds check, null check, `await`, `?` error propagation, lock, off-by-one), confirm a hidden test then fails (mutation with a test-backed oracle), mix with clean control PRs to measure false positives.

Metrics: precision = matched findings / all findings; recall = matched golden issues / all golden issues; F1. A match requires right location (file+line window) and right description, judged by LLM or rubric (Qodo). Tools cluster at high precision, low recall (Qodo claim, vendor source). Example third-party numbers: 79% precision / 52% recall vs 71% / 60% (https://dev.to/nnennandukwe/we-benchmarked-claudes-code-review-tool-heres-what-the-data-shows-35b9). Include clean PRs so "no issue" is a scorable answer.

## 4. Statistics

- Per-task SE, clustered SE when tasks share a repo (can be over 3x the naive SE), paired differences per task between methods, K resamples per task to cut within-task variance (Var = sigma^2/K) (Miller, https://arxiv.org/html/2411.00640v1).
- Paired SE: SE_{A-B} = sqrt(SE_A^2 + SE_B^2 - 2 SE_A SE_B Corr(A,B)). Minimum detectable effect: delta = (z_{a/2} + z_b) sqrt((omega^2 + sigma_A^2/K_A + sigma_B^2/K_B)/n); n = (z_{a/2}+z_b)^2 (omega^2 + ...)/delta^2 (same source). Paired bootstrap over tasks is the nonparametric equivalent.
- pass^k unbiased estimator: mean over tasks of C(c,k)/C(n,k), c successes in n trials (https://arxiv.org/pdf/2406.12045). Report pass^1 and pass^3.
- Single-proportion intervals: Wilson (or Clopper-Pearson for exact, conservative) instead of p +/- 1.96 SE when n is small or p near 0 or 1.

MDE at alpha=0.05, power 0.8 (z sum 2.80), binary pass rate near 50%, computed from Miller Eq. 10. "Unpaired" uses variance 0.5 (2 p(1-p)); "paired, K=3" assumes variance 0.2 (correlated methods plus 3 runs). Wilson half-width is for one method at p=0.5.

| n tasks | Wilson 95% half-width | MDE unpaired, K=1 | MDE paired, K=3 |
|---|---|---|---|
| 12 | +/-25 pts | 57 pts | 36 pts |
| 30 | +/-17 pts | 36 pts | 23 pts |
| 50 | +/-13 pts | 28 pts | 18 pts |
| 100 | +/-10 pts | 20 pts | 13 pts |
| 200 | +/-7 pts | 14 pts | 9 pts |

With 12 tasks only gaps above about 35 points are detectable. Continuous 0-10 scores and tasks near 50% success shrink variance; saturated tasks contribute zero information.

## 5. Model-choice scoring

- Pareto front on (mean cost, accuracy): an agent is on the front if no other agent is at least as cheap and at least as accurate; costs and accuracy averaged over 5 runs; simple baselines (retry, escalate model on failure) beat complex agents at up to 50x lower cost; evaluation must be cost-controlled (https://arxiv.org/pdf/2407.01502).
- HAL: standardized harness, cost-controlled, cost-accuracy Pareto fronts on the leaderboard (https://arxiv.org/abs/2510.11977 , https://hal.cs.princeton.edu/). Caution: 27 of 35 front steps statistically unresolved; reported costs off by up to 11.7x vs token-based estimates (https://arxiv.org/pdf/2611.21515). Compute cost from tokens x list price.
- Cost per resolved task = total cost / number resolved (follows from the Pareto framing; SWE-Lancer's dollar-weighted resolve rate = sum payout of passed / sum all payouts, https://arxiv.org/abs/2502.12115).
- RouteLLM / cascades: PGR = (score(router) - score(weak)) / (score(strong) - score(weak)); APGR = area under the PGR vs %-calls-to-strong curve; CPT(x%) = minimum share of calls to the strong model to reach x% PGR (https://arxiv.org/html/2406.18665v4). Biased when the strong/weak gap is small (https://arxiv.org/pdf/2502.11021).

## Recommendations (ranked by value / cost)

1. Screen cheaply, then drop saturated tasks: run Haiku once and the default method 2-3 times per candidate; keep tasks in the 10-80% band. Cheapest step with the most effect, since today's 12 tasks give zero signal.
2. Add 30-50 tier-5 tasks from post-2026-06 TS and Rust PRs with >= 30 non-test lines, >= 3 files, >= 3 fail-to-pass tests, hidden tests audited against alternative solutions. Takes MDE from about 57 to about 20 points.
3. Run K=3 per cell, report pass^1 with Wilson CI, pass^3, and paired per-task differences with bootstrap CI; refuse to rank methods whose paired CI crosses 0.
4. Build 20-40 review cases by reverting a guard in a real fix (test-backed oracle) plus 10-20 clean PRs; score precision, recall, F1 with file+line matching.
5. Report cost per resolved task and the cost-accuracy Pareto front from token counts, plus a Haiku-then-Opus cascade baseline, before adding complex method variants.
