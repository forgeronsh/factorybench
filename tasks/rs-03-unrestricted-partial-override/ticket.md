# `-u` is not equivalent to `-H -I` when combined with `--ignore` or `--no-hidden`

Labels:

## Description

The documentation says `-u`/`--unrestricted` is an alias for `--no-ignore --hidden`. So `fd -u --ignore` should behave like `fd -H -I --ignore` (`--ignore` turns "no-ignore" back off, hidden files stay visible), and `fd -u --no-hidden` should behave like `fd -H -I --no-hidden`, that is `fd -I`.

Instead, a later `--ignore` or `--no-hidden` cancels both halves of `-u`:

```sh
touch a.txt .hidden.txt ignored.txt
echo ignored.txt > .ignore
fd -u --ignore
fd -u --no-hidden
```

Both commands print only `a.txt`.

Expected:

```
$ fd -u --ignore        # same as fd -H
.hidden.txt
.ignore
a.txt

$ fd -u --no-hidden     # same as fd -I
a.txt
ignored.txt
```

## Acceptance criteria

- `fd -u --ignore` gives the same results as `fd --hidden`.
- `fd -u --no-hidden` gives the same results as `fd --no-ignore`.
- The last flag on the command line wins per half: `fd --ignore --no-hidden -u` gives the same results as `fd -u`.
- `-u` alone, and `-u` combined with other flags, behave as before (including `-uu`).
