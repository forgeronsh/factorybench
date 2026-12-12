# Contributing to factorybench

## Setup

Read `AGENTS.md` first: it is written for people as much as for agents. Then install the
two tools, once per machine, and prepare the clone:

```bash
curl -fsSL https://moonrepo.dev/install/proto.sh | bash   # proto: the versions of .prototools
pipx install pre-commit   # or: uv tool install pre-commit, brew install pre-commit
./scripts/setup           # proto install, then pre-commit install
```

proto installs the exact versions pinned in `.prototools`, the same as the CI's.

The hooks check every commit (whitespace, YAML, JSON and TOML, secrets, spelling, Markdown,
workflows, `.editorconfig`), its message (a Conventional Commit), and run `./scripts/check`
before a push. The CI runs the same hooks: skipping them locally only delays the failure.

## Making a change

1. Create a branch from `main` (`feat/<subject>`, `fix/<subject>`).
2. Make the change, with its tests.
3. Run `./scripts/check`: it runs `scripts/lint`, `scripts/test` and `scripts/build`, the
   steps the CI runs in parallel. A pull request into a delivery branch (`delivery/*`) or a
   draft runs only the light tier (hooks, secrets, dependencies, lint and the tests of what
   changed); a pull request into `main` that is not a draft runs everything, CodeQL included.
4. Commit with a Conventional Commit message (`feat(scope): subject`, `fix: subject`).
5. Open a pull request whose title is a Conventional Commit: it is squash-merged, and its
   title becomes the commit on `main`. Pick the template of the change by adding
   `&template=feature.md` (or `fix.md`, `docs.md`, `refactor.md`, `chore.md`) to the URL.

## Releases

A release is made by hand, when there is something to release: the workflow `Release`, from the
Actions tab or `gh workflow run release.yml -f version=1.2.3`. It checks that `ci-ok` is green on
`main` and that the version is above the last one, tags `main` and publishes the GitHub release,
its notes generated from the pull requests merged since. The number follows the commits since the
last release: `feat` bumps the minor version, `fix` the patch, `feat!` or `BREAKING CHANGE` the
major (the minor while the version is below 1.0). The release notes are the changelog.

Pin exact versions and commit the lockfile. No dependency under GPL, AGPL or LGPL. Never
commit a secret: if you did, rotate it first. A vulnerability is reported as `SECURITY.md`
says, never in a public issue.
