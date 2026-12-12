# Isolation and contamination

- The hidden pack (`hidden/`) is public. The guarantee is isolation during a run, not secrecy: the workspace is created outside this repository from the upstream base commit with `git init` (no upstream history, so no fix to read from git), and contains only the ticket, the scaffolding and the local origin.
- `bench prepare` ends with a leak check: any workspace file whose content equals a file of the hidden pack aborts the preparation. `scripts/test` runs the same check on a planted leak.
- Hidden tests are applied by `bench score` on a copy of the run, after the agent has finished.
- The system under test must run with the workspace as its working directory. There is no sandbox: do not give it access to a checkout of this repository.
- Public tasks can end up in future training data. Prefer fixes merged after the cutoff of the model under test (the merge date is in `source` of each `task.json`), and watch for a very fast, exact patch on an old task as a contamination signal: rerun on a newer task.
