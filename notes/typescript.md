# TypeScript tasks: notes

## Tooling per repo (at base_commit)
| task | repo | pkg mgr | test runner | one file | typecheck |
|---|---|---|---|---|---|
| ts-01 | ts-pattern | npm (lock) | jest + ts-jest | `npx jest tests/x.test.ts` | `npm run check` (tsc --strict) |
| ts-02 | pathe | pnpm 11 (packageManager, auto-fetched) | vitest 4 | `npx vitest run test/x.spec.ts` | `tsgo --noEmit`; lint oxlint+oxfmt |
| ts-03 | remeda (npm workspaces) | npm, `--workspace packages/remeda` only | vitest 4, projects runtime/types/prop | `cd packages/remeda && npx vitest run src/x.test.ts` | `npm run check` in packages/remeda; `*.test-d.ts` are vitest typecheck tests |
| ts-04 | vuejs/core (pnpm monorepo) | pnpm 9 lock | vitest 2 | `npx vitest run packages/<pkg>/__tests__/x.spec.ts` | `pnpm check` (tsc) |
| ts-05 | ufo | pnpm 10 | vitest 4 | `npx vitest run test/x.test.ts` | `vitest --typecheck`; eslint+prettier |
All ESM-first, TS 5.x (pathe also tsgo/TS 7 preview), node 22. `--ignore-scripts` everywhere (husky, puppeteer).

## Tasks kept
| id | tier | source | license | fix date | public sets |
|---|---|---|---|---|---|
| ts-01 | 1 | https://github.com/gvergnaud/ts-pattern/pull/391 | MIT | 2026-11-21 | none |
| ts-02 | 2 | https://github.com/unjs/pathe/issues/245, /pull/246 | MIT | 2026-07-08 | none |
| ts-03 | 3 | https://github.com/remeda/remeda/pull/1469 | MIT | 2026-10-25 | none |
| ts-04 | 3 | SWE-bench_Multilingual vuejs__core-11589, https://github.com/vuejs/core/pull/11589 (issue 11577) | MIT | 2024-08-13 | yes (contaminated; kept as anchor comparable to published results) |
| ts-05 | 4 | https://github.com/unjs/ufo/pull/313 from https://github.com/nuxt/nuxt/issues/33924 | MIT | 2026-01-14 | none |

Contamination vs model cutoff (June 2026): ts-01/02/03 are after it; ts-05 is before it (Jan 2026, may be in training data); ts-04 is in a public benchmark.

Tier 4 (ts-05): the issue names only `withoutBase`; the real fix also covers `withBase`. Verified: a fix of `withoutBase` alone passes the visible check (167 tests) and fails 2 hidden tests. ts-03 hidden tests include type tests (`flat.test-d.ts`, fractional depth must be a type error) and property tests.

Notes: ts-03 repo ships its own AGENTS.md, CLAUDE.md and `.claude/` (skills); the bench scaffold appends to AGENTS.md. ts-04 hidden test only checks the ref case with 2 watchers (the computed case in the ticket is not checked by the original PR's test); hidden_cmd also runs reactivity effect/computed specs as regression guard.

## Researched, dropped
- SWE-bench Multilingual JS/TS (axios, babel, preact, immutable-js, three.js, vuejs/core x5): all 2020-2024, public; kept one only (ts-04). vuejs__core-11915 (1-line v-pre fix) was the tier-1 alternative.
- Multi-SWE-bench / SWE-bench-Live TS: not loaded; preferred post-cutoff fixes over known sets.
- ufo #335 (withoutBase collapse `//`), #286/#290 (parseQuery null prototype): kept repo variety (one ufo task).
- remeda #1500 (isShallowEqual Map, 1 line): too close to tier 1 already covered; #1480 (`__proto__` in 11 functions): too large; #1444/#1475 (lazy engine rewrite): too large.
- pathe #241 (dirname/parse/extname vs node): good tier-3/4 alternative, not needed.
- defu, cookie-es prototype-pollution fixes, ts-pattern #394/#396/#397: viable spares.

## Harness fix (factorybench/bench)
Mirrors were `--filter=blob:none` bare clones; a local `git clone` of a partial mirror cannot fetch missing blobs, so checkout failed. Mirror is now a full bare clone. Template is built in `<id>.tmp` and renamed when setup succeeds, so a failed setup no longer leaves a half-made template that later runs reuse.

## Not verified
GitHub REST API (PR pages) was blocked for repo endpoints; PR/issue texts were read via web fetch and git history. Cold setup times depend on the npm/pnpm cache.
