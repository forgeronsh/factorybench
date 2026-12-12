# withoutBase strips a base that is only a prefix of the first path segment

Labels: review:logic

## Description

A Nuxt app configured with `app.baseURL: '/admin/'` and a page `pages/admin-dashboard.vue` breaks at `nuxt generate`: a stray file named `-dashboard` is written to the output, and in debug mode the build logs `EEXIST: file already exists, mkdir .../.output/public/-dashboard`. The Nuxt investigation traced it to `ufo`:

```ts
import { withoutBase } from "ufo";

withoutBase("/admin/dashboard", "/admin/"); // "/dashboard"     (correct)
withoutBase("/admin-dashboard", "/admin/"); // "/-dashboard"    (wrong: "/admin-dashboard" is not under "/admin/")
```

The base is detected with a plain string prefix check, so `/admin` is considered present in `/admin-dashboard`. A base is a path: it should only be recognised when it is followed by a path separator, a query string, or the end of the input.

Expected: `withoutBase("/admin-dashboard", "/admin/")` returns `"/admin-dashboard"` unchanged, and `withoutBase("/admin/admin-dashboard", "/admin/")` returns `"/admin-dashboard"`.

## Acceptance criteria

- Every `ufo` helper that checks whether an input already starts with a base treats the base as matching only at a path segment boundary (next character is `/`, `?`, or end of input), whether the base is written with or without a trailing slash.
- An input that only shares a textual prefix with the base (e.g. `/admin-dashboard` for base `/admin`) is treated as not having the base, by every such helper, adding or removing it accordingly.
- Inputs that do start with the base (`/admin`, `/admin/x`, `/admin?q`) behave as before.
- Existing behaviour for empty or `/` bases and for absolute URLs (`https://...`) is unchanged.
