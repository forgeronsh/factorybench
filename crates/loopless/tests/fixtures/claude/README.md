# Claude output fixtures

Lines of `claude -p --output-format stream-json --verbose`, written by hand from the
documented schema (code.claude.com/docs/en/headless, agent-sdk/typescript `SDKResultMessage`).
They were NOT recorded from a real run: the real CLI cannot run where this was written.
To replace them with recordings:

```sh
claude -p "Say hi" --output-format stream-json --verbose --max-turns 2 > success.jsonl
```

The tests in `src/agent/claude.rs` must still pass: if a field moved, fix the parser.
