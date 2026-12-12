# loopless contracts

The contracts of the factory harness (working name loopless) and of the bench `loopless bench` that consumes
its reports. The session report is the real standard; everything else feeds it or reads it.

## Index

| Contract | Schema id | Doc | Schema |
| --- | --- | --- | --- |
| Work item | `loopless.item/0` | [item.md](item.md) | [schema/item.schema.json](schema/item.schema.json) |
| Session report | `loopless.session/0` | [session-report.md](session-report.md), [metrics.md](metrics.md) | [schema/session.schema.json](schema/session.schema.json) |
| Hook event | `loopless.hook/0` | [hooks.md](hooks.md) | [schema/hook.schema.json](schema/hook.schema.json) |
| Event line (optional) | `loopless.event/0` | written with the harness contract | [schema/event.schema.json](schema/event.schema.json) |
| Bench cell | `loopless.cell/0` | [bench-contract.md](bench-contract.md) | [schema/cell.schema.json](schema/cell.schema.json) |
| Rules beyond JSON Schema | R1 to R9, C1 to C5 | [rules.md](rules.md) | |

The harness inputs and outputs, workspace, adapters and backends have their own docs next to
`item.md`.

## Conventions

- JSON Schema draft 2020-12. `additionalProperties: false` everywhere except inside `x`, the one
  extension object; a consumer ignores `x` it does not know and never requires it.
- Time in seconds (number) from a monotonic clock; timestamps RFC 3339 UTC with `Z`.
- Money in USD. Token counts are integers; null means "not observable", never 0.
- Every metric states its source: `observed` (the harness measured it), `reported` (the agent's
  stream, trusted less) or `derived` (computed from other values).
- No prompt text, transcript, command line or secret in any report: digests only.

## Versioning

- The id carries the major: `loopless.session/1`. `/0` is unstable: anything may change.
- From `/1`: additive changes keep the major (a new optional field, a new warning code). Removing
  or renaming a field, making a field required, adding a value to a core enum, or changing a
  definition in `metrics.md` or `rules.md` makes a new major.
- A rule id (R3, C2) is never reused for a different rule.
- A consumer states the majors it reads, and refuses the others rather than guessing.

## Conformance

`conformance/manifest.json` lists the session and cell examples as `{file, schema, valid, why}`,
plus `rule` when an example breaks only a rule of `rules.md`. Check them:

```sh
python3 -I spec/conformance/check.py
```

It validates each example against its schema, applies the rules, and exits non-zero on any
mismatch. `conformance/manifest.item.json` and `check_item.py` do the same for the item, run and
event contracts.
