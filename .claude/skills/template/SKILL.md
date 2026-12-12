---
name: template
description: Bring this repository up to date with forgeronsh/template, or change one of the answers it was made from (preset, method, licence, dependency updates, releases). Use when the owner asks to update from the template, to switch Renovate and Dependabot, to turn releases on or off, or when `.copier-answers.yml` is mentioned.
---

# Update from the template

This repository was made by Copier from `forgeronsh/template`; `.copier-answers.yml` holds the answers and the template's version (`_commit`). Copier merges the template's changes into the files, keeping local edits.

1. The working tree must be clean (`git status`). Work on a branch, never on `main`.
2. Copier: `uvx copier@9.19.1` (or an installed `copier`, at least 9.19.1).
3. Bring the latest version: `uvx copier@9.19.1 update --trust --defaults`. To a given version: `--vcs-ref v1.2.0`.
4. Change an answer at the same time: add `--data key=value`, e.g. `--data updates=dependabot`, `--data release=false`, `--data method=none`. The questions and their choices are in the template's `copier.yml`. Changing `preset` rewrites the project's skeleton: ask the owner first.
5. Conflicts: Copier leaves `.rej` files or inline conflict markers. Resolve each one, keeping the project's own code, then delete the `.rej` files.
6. `./scripts/setup`, then `./scripts/check` must pass. Commit with `chore: update from forgeronsh/template <version>` and open a pull request that lists what changed and every conflict you resolved.

Never edit `.copier-answers.yml` by hand: an update is how it changes.
