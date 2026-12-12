# An inline `(?i)` flag makes the other `--and` patterns case-sensitive

Labels:

## Description

fd uses smart case by default: a pattern is matched case-insensitively unless it contains an uppercase character. When one of the patterns given with `--and` carries an inline case-insensitive flag such as `(?i)`, the other patterns suddenly become case-sensitive, although none of them contains an uppercase character.

Reproduction, with the files `foo-bar`, `foo-BAR` and `FOO-BAR` in the current directory:

```
fd 'foo' --and 'bar'       # finds all three
fd '(?i)foo' --and 'bar'   # finds only foo-bar
```

The reporter traced it to smart case inspecting the expanded form of the regex, where case folding introduces uppercase alternatives that were never written in the pattern.

## Acceptance criteria

- Smart case decides from the characters written in the pattern: `(?i)foo`, `(?i:foo)`, `(?i)[a-z]` and `(?i)é` count as having no uppercase character.
- Uppercase written in the pattern still counts, also inside an inline flag group, a class or an escape: `(?i)Foo`, `(?i)[A-Z]`, `(?i)É` and `(?i)\x46oo` count as having an uppercase character.
- In the reproduction, `fd '(?i)foo' --and 'bar'`, `fd 'foo' --and '(?i)bar'` and `fd '(?i:foo)' --and 'bar'` all find the three files, and `fd '(?i)Foo' --and 'bar'` finds only `foo-bar`.
- `--ignore-case` and `--case-sensitive` keep overriding smart case (`fd --case-sensitive '(?i)foo' --and bar` finds only `foo-bar`).
