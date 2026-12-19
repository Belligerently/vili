# Compatibility of Vili 0.1.0-alpha.2

This document reports what was measured on the 0.1.0-alpha.1 release candidate, and re-checked for 0.1.0-alpha.2 where noted, against one pinned reference: official Odin `dev-2026-12` (commit `709b1cf`), on arm64 macOS. It is a record of results on named code, not a promise about other code. What is missing is listed in [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md).

**How to read it:**
- **Same** means the same output (stdout, stderr and exit status), or for test packages the same numbers of passing and failing tests and the same exit status.
- **Unsupported** means Vili stopped with an `[unsupported]` diagnostic naming a feature it does not implement. That is a refusal, not wrong code.
- **Wrong rejection** means Vili rejected valid code with an ordinary error. It is a bug in Vili.

The evidence lives in the repository: the M5.5 report `m5.5/report/M5.5-report.md`, raw results under `m5.5/results/`, and the scripts that produced them under `m5.5/scripts/`.

## Summary

| Evaluation | Result |
|---|---|
| Vili test corpus (`tests/odin`): official vs every Vili backend vs the OIR interpreter | 405 of 405 agree |
| Parser over every `.odin` file of the pinned upstream tree | 3,343 of 3,347 files parse; the other 4 are invalid fixtures that the official compiler also rejects |
| Whole-package check of every `core` directory (272) | 74 check completely; 176 stop at a named unsupported feature; 22 are rejected by the official compiler too; **0 wrong rejections, 0 internal errors** |
| Upstream `tests/core` (63 test packages, `vili test` vs `odin test`) | 6 same; 56 stop at a named unsupported feature; 1 is Windows-only; **0 differ** |
| Upstream `tests/issues` (258 targets from upstream's `run.sh`) | see below: 0 wrong outputs, 0 crashes, 0 missing diagnostics; 5 wrong rejections remain |
| Real projects: ols, karl2d, odin-http, markdown-preview (50 targets) | none builds completely; each stops at a named unsupported feature (see below) |

Apart from one miscompilation found and fixed during M5.5 (`@(disabled)` procedures still ran), no evaluation found a program that Vili built and that then behaved differently from the official build.

## Language features

| Feature | State |
|---|---|
| Scalars: integers up to 128 bits, floats, booleans, runes, endian-specific integers | supported. `f16` arithmetic in some intrinsics, some 128-bit conversions and 128-bit endian shifts are unsupported. |
| Strings, `cstring`, `string16` | supported |
| Arrays, slices, dynamic arrays, maps, enumerated arrays | supported. `[dynamic; N]T`, map keys of struct, array or `cstring` type, and element-wise array arithmetic are unsupported. |
| Structs (`#packed`, `#raw_union`, `#align` up to 16, `using` fields, `#subtype`), unions (`#no_nil`, `#shared_nil`), enums, bit_sets | supported. `#align` above 16, enums and bit_sets with endian-specific bases, bit_sets wider than 64 bits (beyond copies) and `#min_field_align` are unsupported. |
| `bit_field`, `#soa`, matrices, complex and quaternion arithmetic, `#simd` arithmetic | unsupported |
| Procedures: Odin and C calling conventions, multiple results, named results, default values, variadics, `#c_vararg`, procedure groups, procedure values, nested procedures (Odin has no closures) | supported. Some calling conventions and `#must_tail` are unsupported. |
| Parametric polymorphism: `$T`, `$N`, polymorphic records, `where` clauses, specialisation | supported. Procedures as constant polymorphic parameters, `#simd [$N]$E` patterns and polymorphic `deferred_*` are unsupported. |
| Control flow: `if`, `for` (including ranges, strings, maps, enumerated arrays), `switch` (including type switches), `defer`, labels, `fallthrough`, `or_return`, `or_else`, `or_break`, `or_continue` | supported. `for x in Enum_Type` is unsupported. |
| `when`, `#config`, `-define`, `#defined`, `#assert`, `#panic`, build tags and file suffixes | supported |
| Type information, `any`, `typeid`, reflection through `core:reflect` | supported |
| `@(init)`, `@(fini)`, `@(disabled)`, `@(private)`, `@(export)`, `@(link_name)`, `@(require_results)`, `@(thread_local)` | supported |
| `#load`, `#load_directory`, `#exists`, `#location` | unsupported |
| Atomics, SIMD intrinsics, Objective-C, inline `asm`, `alloca`, `c_va_list` | unsupported |
| `foreign import` of system libraries, frameworks, `.a`, `.o` and `.dylib` files | supported. Foreign variables are unsupported. |

## Standard library

A program builds when the declarations it actually reaches are supported. A package-wide check is stricter, because it also checks procedures the program never calls.

| Package | Whole-package check | What programs can use |
|---|---|---|
| `fmt`, `strings`, `bytes`, `slice`, `unicode`, `unicode/utf8`, `math/bits` | complete | everything checked |
| `math`, `strconv`, `os`, `time`, `mem` | stops at an unsupported feature (`f16` intrinsics, complex formatting, foreign variables, the cycle counter, `bit_field`) | the common procedures. Release test `runtime/115` calls `math.sin`, `math.sqrt`, `math.floor`, `strconv.parse_int`, `strconv.write_float`, `os.args`, `time.Duration` formatting and `mem.align_forward_int`, with output identical to the official build. |
| `testing` | stops at the cycle counter | `vili test` runs `@(test)` procedures on the unmodified `core:testing` |
| `sync`, `thread`, `crypto`, `mem/virtual`, `nbio`, `net` | stop at atomics or `[dynamic; N]T` | not usable yet |

Per-package results: `m5.5/results/stdlib/survey-step6.tsv`; analysis: `m5.5/report/STDLIB-SURVEY.md`.

## Upstream tests and real projects

Run 6 of `m5.5/scripts/realworld.sh`, on the release candidate after the final hardening pass. Projects are pinned and unmodified: ols `d2d09b5`, karl2d `0f9f6a3`, odin-http `5e301be`, markdown-preview `8d17653`. Full results: `m5.5/results/realworld/realworld-run6-final.tsv`; analysis: `m5.5/report/REALWORLD.md`. Against run 4, the previous release candidate: 14 targets changed, all for the better (7 more upstream tests pass, 2 wrong rejections became explicit `[unsupported]` diagnostics, 5 missing diagnostics fixed); none got worse.

**Re-run for 0.1.0-alpha.2** (M6.5 final verification, 2026-12-19): the same 375 targets give byte-identical results (`m6.5/results/verification/realworld.tsv`); no target changed category or diagnostic.

| Project | Targets | same | compiles | checks | tests-same | vili-rejects | vili-accepts | vili-unsupported | vili-option | n/a |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| karl2d | 32 | 0 | 0 | 0 | 0 | 0 | 0 | 31 | 0 | 1 |
| odin-http | 7 | 0 | 0 | 0 | 0 | 0 | 0 | 5 | 0 | 2 |
| ols | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 0 |
| markdown-preview | 9 | 0 | 0 | 2 | 0 | 0 | 0 | 5 | 0 | 2 |
| Odin examples | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 2 |
| Odin tests/core | 63 | 0 | 0 | 0 | 6 | 0 | 0 | 56 | 0 | 1 |
| Odin tests/internal | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 |
| Odin tests/issues | 258 | 2 | 11 | 12 | 42 | 5 | 0 | 56 | 24 | 106 |
| **total** | **375** | **2** | **11** | **14** | **48** | **5** | **0** | **157** | **24** | **114** |

Categories: agreement is `same`, `compiles` (both build; interactive programs are not run), `checks` and `tests-same`. `vili-rejects` is a wrong rejection and `vili-accepts` a missing diagnostic. `vili-unsupported` and `vili-option` name a feature or option Vili does not implement. `n/a` means the official compiler rejects the target too.

**What stops the real projects:**
- **ols:** compound literals of dynamic arrays and maps (`#+feature dynamic-literals`).
- **karl2d:** `[dynamic; N]T` (30 examples), `#exists` (2) and `#load` (1).
- **odin-http:** `[dynamic; N]T` in `core:nbio`.
- **markdown-preview:** `#load`, `#soa` and array arithmetic. 2 of its packages check completely.
- **External dependencies:** markdown-preview also needs prebuilt C libraries (md4c, a formula renderer) and a compiled Metal shader. karl2d and odin-http programs are interactive (windows, servers), so they are only built, not run.

## Command line

| Option | State |
|---|---|
| `build`, `run`, `check`, `test`, `version`, `-out:`, `-file`, `-collection:`, `-define:`, `-disable-assert`, `-no-entry-point`, `-extra-linker-flags:`, `-no-bounds-check` (since alpha.2) | supported |
| `-o:*`, `-debug`, `-vet*`, `-strict-style`, `-microarch:`, `-thread-count:`, `-use-separate-modules`, `-ignore-unused-defineables` | accepted with no effect (some warn) |
| `-target:` other than `darwin_arm64`, `-build-mode:` other than `exe` | refused |
| `-all-packages`, `-workspace`, `-overlay`, `-path-prefix-map:`, `-integer-division-by-zero:`, `-lifetime-markers`, `-ignore-warnings` and other options | refused as unknown |
