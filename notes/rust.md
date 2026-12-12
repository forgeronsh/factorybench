# Rust tasks: notes

## Dialect and tooling
- Toolchain: stable 1.97.0, no older one needed; every command uses `--locked`.
- ripgrep (rs-01, rs-05): Cargo workspace, edition 2024, MSRV 1.96. The `rg` binary's integration tests are one target, `--test integration` (tests/tests.rs, with `regression::rNNNN` cases); library crates (`ignore`, `grep-searcher`, ...) keep unit tests inline in `mod tests`. Single test: `cargo test --test integration -- regression::r3527 --exact`, `cargo test -p grep-searcher --lib -- regression_3593`.
- fd (rs-02, rs-03): one crate, edition 2024, MSRV 1.90, about 90 crates in the lockfile. Integration tests are `--test tests` (tests/tests.rs, `test_case` macro); unit tests via `--bin fd`.
- bat (rs-04): edition 2021, MSRV 1.88, about 300 crates, default features `application,git`. Integration tests are `--test integration_tests`; lib tests via `--lib`. The target dir is 1.9 GB.
- Lint and format in all three: `cargo fmt --check`, `cargo clippy --all-targets`.
- Cold setup (registry cached, empty target): rs-01 22 s, rs-02 56 s, rs-03 58 s, rs-04 55 s, rs-05 22 s. The hidden tests run in 1 to 9 s.
- Harness constraint: `hidden_run` resets every file of test.patch to `main`, so an inline test in the fixed file would wipe the agent's fix. Test patches touch only test files, or source files gold does not touch (rs-05: `glue.rs` tests, the fix is in `core.rs`). The PRs' inline unit tests in fixed files were dropped (rs-01, rs-02).

## Tasks kept
| id | tier | source | fix date | license |
|---|---|---|---|---|
| rs-01-gitignore-bare-negation | 1 | https://github.com/BurntSushi/ripgrep/issues/3527 (b466c0b) | 2026-11-22 | Unlicense OR MIT |
| rs-02-smart-case-inline-flags | 2 | https://github.com/sharkdp/fd/issues/2184 (e422fc3) | 2026-10-21 | MIT OR Apache-2.0 |
| rs-03-unrestricted-partial-override | 3 | https://github.com/sharkdp/fd/issues/2192 (8e7a1ab) | 2026-10-25 | MIT OR Apache-2.0 |
| rs-04-cache-build-progress-stdout | 3 | https://github.com/sharkdp/bat/issues/4129 (3aa7ebb7 + 63ed796b) | 2026-11-15 | MIT OR Apache-2.0 |
| rs-05-invert-max-count-context | 4 | https://github.com/BurntSushi/ripgrep/issues/3593 (991405e) | 2026-11-12 | Unlicense OR MIT |

- rs-04: 4 files and a public signature (`bat::assets::build`); `bat cache --build` must keep printing to stdout.
- rs-05 (tier 4): the ticket shows only the slow-path (`\A`) repro; criteria state the general rule. The PR's tests all hit the slow path (even the chunked one), so a slow-path-only fix passed them (checked). We added one case, not upstream: the chunk test with a line terminator on the matcher (fast path). Slow-path-only fails it, gold passes.
- rs-03: the third case ("u last") already passes at base; the other two fail.

## Researched and dropped
- SWE-bench Multilingual (HF `SWE-bench/SWE-bench_Multilingual`, 43 Rust instances: tokio, bat, ruff, axum, nushell, uutils, ripgrep), created 2019-05 to 2025-02 and public: likely contaminated, none kept. Multi-SWE-bench and SWE-bench-Live: not inspected one by one, same reason.
- ripgrep e8b49b6 (`-g !DIR/`): 2021 issue, precise tests inline in fixed files. 1090d50, a95835b, fdf7d95: good tier 1-2 spares (a third ripgrep task). 61f43ca: too large.
- fd 2c9a0c9: half its test is skipped as root (this container). 44f7e22: e2e test came in a later PR.
- bat e18ca266: tier-2 spare, issue gives the fix away.

## Contamination and caveats
- Every kept fix is from Oct to Nov 2026, after the model cutoff (June 2026), and none appears in a public benchmark we know of. The base repositories as a whole, older versions included, are in training data.
- The GitHub REST API was refused here (only search worked): issues were read through search, commits from clones, and PR reviews were not read.
- Base commits are the first parent of the fix commit on the default branch; the issue for rs-04 names the same base (49acf7a).
- Run only as root on Linux, not on macOS or Windows.
