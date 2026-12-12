# Claude output fixtures

Lines of `claude -p --output-format stream-json --verbose`.

- `real_ts05.jsonl` is a real recording (claude 2.1.326, sonnet, task ts-05, method raw), scrubbed:
  personal paths replaced, the UI and plugin fields of the init message dropped, the credential
  expiry removed. What it showed that the hand-written files did not is in `notes/loopless.md`.
- `success.jsonl`, `error_max_turns.jsonl`, `auth_error.jsonl` are written by hand from the
  documented schema (code.claude.com/docs/en/headless). They were not recorded. Replace them
  when you can provoke the same outcome:

```sh
claude -p "Say hi" --output-format stream-json --verbose --max-turns 1 > max_turns.jsonl
```

The tests in `src/agent/claude.rs` must still pass: if a field moved, fix the parser.
