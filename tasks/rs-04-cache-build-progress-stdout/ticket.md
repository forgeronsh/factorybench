# First-run cache build prints its progress to stdout

Labels:

## Description

When custom themes or syntaxes are present and no cache exists yet, bat builds the cache automatically on the first run, with a short notice on stderr. The build's own progress messages, however, go to stdout, so redirected or piped output starts with the build log instead of the file content.

Reproduction:

1. Put any `.tmTheme` in `"$(bat --config-dir)/themes"` and make sure there is no cache yet (`bat cache --clear`, or set `BAT_CACHE_PATH` to an empty directory).
2. `echo hello > hello.txt`
3. `bat hello.txt > out.txt`, then `cat out.txt`

`out.txt` contains:

```
No syntaxes were found in '/root/.config/bat/syntaxes', using the default set.
Writing theme set to /root/.cache/bat/themes.bin ... okay
Writing syntax set to /root/.cache/bat/syntaxes.bin ... okay
Writing metadata to folder /root/.cache/bat ... okay
hello
```

Same through a pipe. Only the first run is affected: once the cache exists the output is just `hello`.

These messages come from the same code as `bat cache --build`, whose output must not change.

## Acceptance criteria

- On the run that builds the cache automatically, stdout holds only the file content (`hello` in the reproduction).
- The automatic build's progress messages (`No themes ...`, `No syntaxes ...`, `Writing ...`) still appear, on stderr, next to the existing "building cache" notice.
- `bat cache --build` keeps printing its progress to stdout, as before.
- The library and its tests still build (`cargo test --lib`).
