# Notice: task sources

Each task points to a public repository at a pinned commit and describes a real fix. The tickets are written for this benchmark; no upstream source code is stored in this repository. The hidden pack under `hidden/` (tests and reference patches, derived from the upstream fixes) keeps the licence of the repository each task comes from.

| Task | Upstream repository | Licence | Base commit | Origin |
| --- | --- | --- | --- | --- |
| `py-01-sympy-rational-strings` | <https://github.com/sympy/sympy.git> | BSD-3-Clause | `b1cb676cf92d` | SWE-bench Verified sympy__sympy-24562 (princeton-nlp/SWE-bench_Verified) |
| `py-02-sympy-dimension-add` | <https://github.com/sympy/sympy.git> | BSD-3-Clause | `e8c22f6eac73` | SWE-bench Verified sympy__sympy-24213 (princeton-nlp/SWE-bench_Verified) |
| `rs-01-gitignore-bare-negation` | <https://github.com/BurntSushi/ripgrep.git> | Unlicense OR MIT | `a3ae2f42a5f6` | github BurntSushi/ripgrep issue/PR #3527, fix commit b466c0b8e53b2f59ca80e611f62f7d5a91a8be5d (2026-11-22): <https://github.com/BurntSushi/ripgrep/issues/3527> ; not in SWE-bench Multilingual / Multi-SWE-bench (post-dates them) |
| `rs-02-smart-case-inline-flags` | <https://github.com/sharkdp/fd.git> | MIT OR Apache-2.0 | `cfed17a2bc4a` | github sharkdp/fd issue #2184, fix commit e422fc3027e36145174c0964cc4b24d0363388e9 (2026-10-21): <https://github.com/sharkdp/fd/issues/2184> ; not in SWE-bench Multilingual / Multi-SWE-bench (post-dates them) |
| `rs-03-unrestricted-partial-override` | <https://github.com/sharkdp/fd.git> | MIT OR Apache-2.0 | `c44735ec0f13` | github sharkdp/fd issue #2192, fix commit 8e7a1ab6b68ca2ab8164bcac73b58970e7ccb708 (2026-10-25): <https://github.com/sharkdp/fd/issues/2192> ; not in SWE-bench Multilingual / Multi-SWE-bench (post-dates them) |
| `rs-04-cache-build-progress-stdout` | <https://github.com/sharkdp/bat.git> | MIT OR Apache-2.0 | `49acf7a766ee` | github sharkdp/bat issue #4129, fix commits 3aa7ebb7ed12c62989887cf77887864267964d50 + 63ed796b (test helper follow-up), 2026-11-15: <https://github.com/sharkdp/bat/issues/4129> ; not in SWE-bench Multilingual / Multi-SWE-bench (post-dates them) |
| `rs-05-invert-max-count-context` | <https://github.com/BurntSushi/ripgrep.git> | Unlicense OR MIT | `16f9b2e64a42` | github BurntSushi/ripgrep issue #3593, fix commit 991405e86e94c2b1e00e98cc6315728694d59eda (2026-11-12): <https://github.com/BurntSushi/ripgrep/issues/3593> ; not in SWE-bench Multilingual / Multi-SWE-bench (post-dates them) |
| `ts-01-ts-pattern-unprintable-input` | <https://github.com/gvergnaud/ts-pattern.git> | MIT | `ff0418df2516` | github gvergnaud/ts-pattern PR #391 (merged 2026-11-21, merge 0165347): <https://github.com/gvergnaud/ts-pattern/pull/391> ; not in SWE-bench-like sets |
| `ts-02-pathe-resolve-unc` | <https://github.com/unjs/pathe.git> | MIT | `55a21be8a14b` | github unjs/pathe issue #245 / PR #246 (merged 2026-07-08, commit b52fcac): <https://github.com/unjs/pathe/issues/245> <https://github.com/unjs/pathe/pull/246> ; not in SWE-bench-like sets |
| `ts-03-remeda-lazy-fractional-counts` | <https://github.com/remeda/remeda.git> | MIT | `f82742ba8ca0` | github remeda/remeda PR #1469 (merged 2026-10-25, commit 486032b): <https://github.com/remeda/remeda/pull/1469> ; not in SWE-bench-like sets |
| `ts-04-vue-sync-watch-order` | <https://github.com/vuejs/core.git> | MIT | `3653bc0f45d6` | SWE-bench/SWE-bench_Multilingual vuejs__core-11589 (https://huggingface.co/datasets/SWE-bench/SWE-bench_Multilingual); PR <https://github.com/vuejs/core/pull/11589> (merged 2024-08), issue <https://github.com/vuejs/core/issues/11577> |
| `ts-05-ufo-base-segment-boundary` | <https://github.com/unjs/ufo.git> | MIT | `5fb179d51384` | github unjs/ufo PR #313 (merged 2026-01-14, commit eb29945), from nuxt/nuxt issue #33924: <https://github.com/unjs/ufo/pull/313> <https://github.com/nuxt/nuxt/issues/33924> ; not in SWE-bench-like sets |

## Code adapted from another repository

The sidebar shell, the themes, the icon sets and the forge animation of the local UI
(`crates/loopless/src/view/{theme,icons,forge,draw}.rs`) are adapted from the `minifactory view` of
<https://github.com/forgeronsh/minifactory> (Apache-2.0, same organisation). Each file says so at the top.
