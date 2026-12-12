# `-v -m N -A k` prints the rest of the input as matches

Labels: review:logic

## Description

With `--invert-match`, `--max-count N` and `--after-context k`, ripgrep should print the first N non-matching lines, then k lines of after-context, then stop. In some cases it instead prints every remaining line of the input, each one as a match, including lines that do match the pattern.

Reproduction:

```
$ printf 'a\nb\nfoo\nc\nfoo\nd\n' > h.log
$ rg -n -v -m 2 -A 1 '\Afoo' h.log
1:a
2:b
3:foo
4:c
5:foo
6:d
```

Lines 3 and 5 match `\Afoo` but are printed as matches, and the search runs on past the after-context to the end of the file. The expected output is what the same command gives with the pattern `foo`:

```
1:a
2:b
3-foo
```

The problem was found through `grep-searcher` used as a library (a tool searching decompressed streams), where it printed whole log files for `-v -m 1 -A 1`; the reporter saw it depend on the pattern and on how the input reached the searcher.

## Acceptance criteria

- With invert-match, a match limit and after-context, the searcher reports exactly N matching (non-matching-the-pattern) lines, then at most k context lines, then stops; lines after the context are never reported.
- A line that matches the pattern is never reported as a match under invert-match, including after the limit is reached.
- This holds for every pattern and every search strategy of `grep-searcher`, and whatever the way the input is delivered (slice, file, or a reader that returns the data in several chunks, with the limit falling at a chunk boundary).
- A sink that asks to stop is not called again for the same search.
- Searches without invert-match, or without a limit, behave as before.
