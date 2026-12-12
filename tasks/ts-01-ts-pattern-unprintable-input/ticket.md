# NonExhaustiveError is lost when the unmatched value cannot be printed

Labels:

## Description

When no pattern matches, `match(value).run()` / `.exhaustive()` throws a `NonExhaustiveError` whose message shows the value and whose `.input` holds it. Callers rely on catching that error type.

For some values, building the message itself throws, so callers get a `TypeError` instead of the `NonExhaustiveError`:

```ts
import { match, NonExhaustiveError } from 'ts-pattern';

const circular = Object.create(null); // no prototype
circular.self = circular;
match(circular).run();
// expected: NonExhaustiveError (with .input === circular)
// actual:   TypeError: Cannot convert object to primitive value
```

The same happens for a value whose `toJSON` and `Symbol.toPrimitive` both throw. The message is first built with `JSON.stringify`; when that fails, the fallback converts the value to a string, and that conversion can throw too.

## Acceptance criteria

- An unmatched value that cannot be JSON-serialized nor converted to a string still produces a `NonExhaustiveError`, with `.input` being the original value.
- In that case the message is `Pattern matching error: no pattern matches value <unserializable>`.
- Values that can't be JSON-serialized but can be converted to a string keep their string form in the message (a plain circular object gives `[object Object]`, `1n` gives `1`).
- Messages for JSON-serializable values are unchanged.
