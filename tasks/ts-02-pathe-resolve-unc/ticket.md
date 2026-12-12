# resolve() drops the prefix of Windows UNC paths

Labels:

## Description

`pathe` aims to behave like `node:path` with forward slashes on every platform. `normalize()` already keeps a Windows UNC prefix (`\\server\share` becomes `//server/share`), but `resolve()` does not:

```ts
import { resolve } from "pathe";

resolve("\\\\unc-server-name\\unc-path");
// actual:   "/unc-server-name/unc-path"   (a POSIX absolute path on the local disk)
// expected: "//unc-server-name/unc-path"  (node's path.win32.resolve keeps the UNC share)
```

Reported by a user who points nuxt/image (IPX) at a network share on Windows: once resolved, the path no longer refers to the share. Relative segments resolved against a UNC base lose the prefix too (`resolve("\\\\server\\share\\file", "..\\path")`).

## Acceptance criteria

- `resolve()` keeps the leading UNC prefix when the base (the last absolute argument) is a UNC path, written with backslashes or with forward slashes (`//server/share/...`), and outputs it as `//server/share/...`.
- Relative segments resolved against a UNC base (`"sub"`, `"..\\path"`, `"../path"`) are joined and normalized under that prefix.
- Paths that are not UNC resolve exactly as before (POSIX roots, drive letters, relative to the cwd).
