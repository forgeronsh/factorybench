# Contamination

- Hidden tests live only in the private pack and are applied at scoring time, never shown to the agent.
- The workspace is a fresh `git init` of the base commit: no upstream history, so the fix cannot be read from git.
- Prefer fixes merged after the cutoff of the model under test; the merge date is in `source` of each `task.json`.
- Never publish the hidden pack. Rotate tasks and keep a private holdout.
- A very fast, exact patch on an old task is a contamination signal: rerun on a newer task.
