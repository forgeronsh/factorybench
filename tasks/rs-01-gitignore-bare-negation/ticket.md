# A bare "!" line in a .gitignore re-includes the whole subtree

Labels:

## Description

A `.gitignore` line that consists only of `!` is accepted by ripgrep and turned into a whitelist rule that matches every path. Everything below the directory holding that `.gitignore` is then re-included, including paths excluded by an ancestor `.gitignore` and, with `--hidden`, the `.git/` directory itself.

git treats the same line as a no-op: once the `!` is removed there is no pattern left, so nothing is negated and the parent rules keep applying.

Reproduction:

```bash
d=$(mktemp -d); cd "$d"
git init -q
mkdir a
printf '.venv\n' > .gitignore    # root .gitignore excludes .venv
printf '!\n'     > a/.gitignore  # bare "!"
touch a/.venv

git check-ignore -v a/.venv      # .gitignore:1:.venv  a/.venv
rg --files --hidden | grep -v '^\.git/'
```

Actual output lists `a/.venv` (and without the `grep -v`, every file under `.git/`). `rg --debug` shows the line compiled as `original: "!"`, `actual: "**/"`, `is_whitelist: true`.

Observed with git as the reference:

| `a/.gitignore` | `a/.venv` git / rg | `a/x.tmp` git / rg |
|---|---|---|
| `!` | ignored / not | not / not |
| `!` then `*.tmp` | ignored / not | ignored / ignored |
| `*.tmp` then `!` | ignored / not | ignored / not |

## Acceptance criteria

- A `.gitignore` line that is only `!` neither ignores nor re-includes anything; rules from parent ignore files still apply below it.
- With the reproduction above, `rg --files --hidden` lists `a/.gitignore` but not `a/.venv`, and does not descend into `.git/`.
- `*.tmp` followed by `!` still ignores `a/x.tmp`; `!` followed by `*.tmp` also ignores it.
- Other gitignore patterns, including real negations such as `!foo`, behave as before.
