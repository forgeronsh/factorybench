# loopless: instructions for agents

A harness that runs agents on standard items, and a benchmark of agent methods on real tasks.

Run `./scripts/check` before every commit: the CI runs the same script, and the git hooks
(`pre-commit install`) run it before a push.

- Everything is in English: code, comments, documentation.
- Commit messages and pull request titles are Conventional Commits: they tell what a release holds and which number it takes.
- Never commit a secret. Pin exact versions and commit the lockfile.
- No GPL, AGPL or LGPL dependency: the dependency review of a pull request refuses them.
- `CLAUDE.md` is one line, `@AGENTS.md`: edit this file, not that one.

## Where things are

- `bench` the harness, `report.py` scores and comparisons, `tasks/<id>/` the public part of each task, `notes/` the study and the notes per language; `hidden/` holds the hidden tests and reference patches: keep it out of any agent workspace (`bench prepare` checks).
- `crates/loopless` the runner `loopless bench` (Rust): method specs in `methods/`, config, agents (mock, Claude, cloud), scheduler, terminal UI, reports. The scores are a port of `report.py`: change a score there first, then in `scoring.rs` (`crates/loopless/tests/report_golden.rs` compares them).
- `crates/loopless/src/view` the local UI (`loopless ui`, `docs/ui.md`): read only, no network, writes only `<home>/ui.toml`; `theme.rs`, `icons.rs` and `forge.rs` are adapted from `forgeronsh/minifactory` (noted in each file).
- `.prototools` the pinned versions of the tools (proto); `scripts/setup` installs them and the git hooks.
- `scripts/lint`, `scripts/test`, `scripts/build` the steps of the CI; `scripts/check` runs them all (the heavy tier). The CI runs a light tier on a pull request into a delivery branch (`delivery/*`) or a draft: `CHECK_TIER=light CHECK_BASE=<base branch> ./scripts/lint` and `./scripts/test` check the same locally; `scripts/banner.py` redraws `assets/banner.svg` and `assets/banner.png`.
- `.copier-answers.yml` the answers this repository was made from (`forgeronsh/template`, Copier). `copier update` brings the template's later versions; never edit the file by hand (skill `template`).
