# Compatibility of Vili 0.1.0-alpha.3

This document reports what was measured against one pinned reference: official Odin `dev-2026-12` (commit `709b1cf`), on arm64 macOS. It is a record of results on named code, not a promise about other code. What is missing is listed in [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md).

**Which version this describes.** `v0.1.0-alpha.3`, which contains milestones M7 and M7.5. Measurements are from the M7.5 release candidate (2026-12-20). The section on the parser was measured for alpha.1 and alpha.2 and not repeated.

**How to read it:**
- **Same** means the same output (stdout, stderr and exit status). For test packages it means the same numbers of passing and failing tests, the same failing tests, and the same exit status.
- **Unsupported** means Vili stopped with an `[unsupported]` diagnostic naming a feature it does not implement. That is a refusal, not wrong code.
- **Wrong rejection** means Vili rejected valid code with an ordinary error. It is a bug in Vili.

Agreement on these programs does not prove that Vili is correct on other programs. The evidence lives under `m7.5/` in the repository:
- the report, `m7.5/report/M7.5-report.md`;
- the work log, `m7.5/report/WORKLOG.md`;
- the final audit, `m7.5/report/M7.5-AUDIT.md`;
- the raw results, under `m7.5/results/`.

Earlier milestones' evidence is under `m5.5/`, `m6.5/` and `m7/`.

## Summary

| Evaluation | Result |
|---|---|
| Real projects, unmodified | 2 of 4 build and pass functional checks: ols, and four of odin-http's examples. markdown-preview passes all 6 of its test packages, but its app is not built. karl2d does not build. See below. |
| Whole-package check of every `core` directory (272) | **235** check with both compilers (202 at M7, 74 at alpha.2). 22 stop at a named unsupported feature, 14 fail with both compilers, and 1 stops at an unsupported feature where official fails too. **0 wrong rejections, 0 internal errors, 0 hangs.** |
| Upstream examples, `tests/core`, `tests/internal`, `tests/issues` and the projects: 375 targets | **156 agree** with official (123 at M7, 75 at alpha.2): 110 test packages with the same results, and 46 targets that build or check alike. **0 wrong rejections, 0 internal errors, 0 test-count differences** (M7: 15, 3 and 5). 2 missing diagnostics, from analyses Vili does not have. 81 stop at an unsupported feature and 27 at an unsupported option. The official compiler rejects the other 109 too. |
| Vili's test corpus (`tests/odin`): official against every Vili backend and the OIR interpreter | **743 of 743** (651 at M7, 458 at alpha.2). The corpus also passes with home sharing forced, with every branch in the far layout, and with the OIR verifier run on optimized code. |
| Structure-aware fuzzer (`difftest m7fuzz`), official as the oracle | 400 of 400 valid and 400 of 400 invalid generated programs agree. These cover only the generator's space. |
| Parser over every `.odin` file of the pinned upstream tree (alpha.2) | 3,343 of 3,347 files parse; the other 4 are invalid fixtures that the official compiler also rejects |

M7 and M7.5 found and fixed 15 silent miscompilations, where Vili built a program that behaved differently from official's build. Ten of them are in code older than M7. Each has a test; the CHANGELOG lists them. The final M7.5 audit found one of them (float `simd_reduce_min`/`max` with NaN lanes). Neither the audit nor the test suites can establish that no other miscompilation exists.

## Real projects

All four projects are pinned and used unmodified, against the pinned upstream `core:`: ols `d2d09b5`, odin-http `5e301be`, markdown-preview `8d17653`, karl2d `0f9f6a3`. Details: `m7.5/results/projects/`.

| Project | Parses | Checks | Compiles | Links | Executes | Tests / functional check |
|---|---|---|---|---|---|---|
| ols | yes | yes | yes | yes | yes | 1081/1081 tests under `vili test`, with leak and bad-free checking enforced (official: 1081/1081). Scripted LSP sessions gave responses identical to official's build in 3 of 3 runs. |
| odin-http (`examples/minimal`, `complete`, `readme`, `routing`) | yes | yes | yes | yes | yes | HTTP responses identical to official's builds. `minimal`: GETs, a POST, keep-alive and concurrent requests. The other three: 24 request groups. The `date` header and cookie expiry are masked, and headers are sorted. |
| odin-http (`client`, `tcp_echo`) | — | no, with either compiler | — | — | — | Both fail with official too: a type error, and an import path that does not exist at the pinned revision. |
| markdown-preview | yes | test packages only | test packages | test packages | test packages | 6 of 6 test packages (281 tests) pass with both compilers. The app needs Objective-C. |
| karl2d | yes | no: `matrix[4, 4]f32`, then Objective-C on macOS | — | — | — | Its `opentype`, `font_cache` and `log` packages check with both compilers |

Caveats:
- `vili test` runs one test at a time, each in its own process, with no timeouts (KNOWN-LIMITATIONS). ols's equal pass count rests on the same per-test checks as official's, including the tracking allocator.
- odin-http's `routing` example has its own defect: one handler responds twice. Both builds then stop at the same assertion.
- Not checked: HTTPS, the odin-http `client` package, ols's `odinfmt`, performance under load, long-running sessions.

## Language features

| Feature | State |
|---|---|
| Scalars: integers up to 128 bits, floats, booleans, runes, endian-specific integers and floats | Supported. Unsupported: `f16` in some intrinsics, some 128-bit conversions, some operations on 128-bit endian-specific integers, and unary `-`/`+` on endian-specific values. |
| Complex and quaternion values | Arithmetic, `complex()`/`quaternion()`, `conj` and `abs` are supported. Unsupported: imaginary literals (`2i`, `3k`), `conj` of untyped constants, and element-wise `conj` on arrays. |
| Strings, `cstring`, `string16` | Supported. |
| Arrays, slices, dynamic arrays, maps, enumerated arrays | Supported, including `[dynamic; N]T`, dynamic array and map literals, and map keys of comparable struct, union and array types. Map keys of some other types (for example `cstring`) are unsupported. |
| Array programming | `+ - * / % %% & \| ~ &~`, unary `- + ~` and compound assignment on fixed arrays, enumerated arrays and `#simd` vectors. Unsupported: some element types, and expressions of more than 4096 scalar operations. |
| Structs (`#packed`, `#raw_union`, `#align` up to 4096, `#min_field_align`, `#max_field_align`, `using` fields, `#subtype`), unions (`#no_nil`, `#shared_nil`), enums | Supported. Names promoted twice by `using` fields are rejected as upstream (M7.5). |
| bit_sets | Supported, including bit_sets wider than 64 bits with an array underlying type such as `[4]u64` (M7.5). Unsupported: `switch` on a bit_set value, `#reverse for` over a bit_set, and big-endian backings wider than 64 bits. |
| `bit_field` | Supported, including `using` bit_fields and the `type_field_bit_*` intrinsics. Big-endian fields or backings are unsupported. |
| `#soa` | `#soa[N]T`, `#soa[]T`, `#soa[dynamic]T` and `#soa[dynamic; N]T` (M7.5), with upstream's layout. Indexing, fields, `len`/`cap`, `for` by value and by reference (M7.5), slicing, `#soa` pointers (M7.5), the `*_soa` procedures, `soa_zip`/`soa_unzip`, and `#soa` array literals. Unsupported: `#soa_split`, literals of `#soa` slices and dynamic arrays, and a field of a constant `#soa` array used as a constant. |
| SIMD | All 71 `simd_*` intrinsics (M7.5), `#simd` operators, shuffles, casts and swizzles. NEON instructions are used for 16-byte vectors where one fits. `#simd` parameters and results of `"c"` procedures are supported (M7.5), as are `fused_mul_add` and `sqrt` on vectors. The AArch64 intrinsics `core:simd/arm`, `core:hash` and `core:crypto` use are supported. Unsupported: arithmetic on `f16` lanes and other `llvm.*` intrinsics. [docs/SIMD.md](../SIMD.md) has the matrix. |
| Matrices | Unsupported. |
| Procedures: Odin and C calling conventions, multiple results, named results, default values, variadics, `#c_vararg`, procedure groups, procedure values, nested procedures (Odin has no closures), `x->f(..)` selector calls | Supported. Unsupported: some calling conventions, `#must_tail`, and bodies of procedures with `#c_vararg` parameters. |
| Parametric polymorphism: `$T`, `$N`, polymorphic records, `where` clauses, specialisation, `#simd[$N]$E` patterns, procedure-type specializations, constant aggregate arguments (M7.5) | Supported. Unsupported: procedures as constant polymorphic parameters, and polymorphic `deferred_*`. |
| Control flow: `if`, `for` (ranges, strings, maps, enumerated arrays, enum types, `#unroll(N)`), `switch` (including type switches and enum ranges), `defer`, labels, `fallthrough`, `or_return`, `or_else`, `or_break`, `or_continue` | Supported. Assignments evaluate targets' addresses before values, as upstream (fixed in M7.5). |
| Declarations | Order-independent constants and types in blocks, foreign variables, and constants of union types (M7.5). Unsupported: the `using` statement, and thread-local foreign variables. |
| `when`, `#config`, `-define`, `#defined`, `#assert`, `#panic`, build tags and file suffixes | Supported. |
| Type information, `any`, `typeid`, reflection through `core:reflect` | Supported. |
| `@(init)`, `@(fini)`, `@(disabled)`, `@(private)` and `#+private` (enforced across packages since M7.5), `@(export)`, `@(link_name)`, `@(require_results)`, `@(thread_local)` | Supported. |
| `#load`, `#load_directory`, `#exists`, `#load_hash`, `#hash`, `#location` | Supported, with upstream's path rules. Refused: `-sandbox-root`, the `system:` collection, non-regular files and files over 256 MiB. |
| Atomics | Loads, stores, exchange, compare-exchange, and arithmetic and bitwise read-modify-write, on 1- to 8-byte types, with all six orderings. Fences and `cpu_relax`. 16-byte atomics are unsupported. |
| Other intrinsics | `alloca`, the cycle counter, `simd_shuffle`, `swizzle`, `prefetch_*`, `likely`/`unlikely`, the `type_*` intrinsics, including `type_enum_is_contiguous`, `type_core_type` and `type_elem_type` (M7.5), 128-bit `overflow_*` (M7.5), `expand_values`, and `c_va_list` with scalar `c_va_arg`. |
| Objective-C, inline `asm`, `syscall` | Unsupported. |
| `foreign import` of system libraries, frameworks, `.a`, `.o` and `.dylib` files | Supported. |

## Standard library

A program builds when the declarations it actually reaches are supported. The survey below is stricter. `vili check DIR --runtime` checks every declaration of the package, against `odin check DIR -no-entry-point`. The exit status decides, and crashes and time-outs have their own categories.
- Script: `m7/scripts/stdlib_survey.sh`, unchanged since M7.
- Results: `m7.5/results/stdlib/survey-final.tsv`; M7's are in `m7/results/stdlib/`.

| Category | alpha.2 | M7 | M7.5 (alpha.3) |
|---|---:|---:|---:|
| ok with both compilers | 74 | 202 | **235** |
| unsupported in Vili, ok in official | 183 | 55 | 22 |
| fail with both (deprecated packages, tool `main` redeclarations, Linux-only `uring`) | 13 | 14 | 14 |
| unsupported in Vili, failing in official too | 2 | 1 | 1 |
| Vili error where official is ok (wrong rejection) | 0 | 0 | 0 |

The alpha.2 column is M7's script run at the start of M7.

**Passing whole-package checks** include:
- `fmt`, `strings`, `bytes`, `strconv`, `os`, `mem`, `mem/virtual`, `log`, `flags`, `reflect`;
- `sync`, `sync/chan`, `thread`, `time`, `net`, `nbio`;
- `encoding/json`, `encoding/cbor`, `encoding/xml`;
- `image`, `image/png`, `image/jpeg`, `math/rand`;
- `c/libc`, `sys/posix`, `odin/parser`;
- `simd`, `hash`, `compress/*`, `archive/*`, and all 65 `crypto` directories.

A passing check means the package type-checks. It does not mean every procedure was run.

**The 22 unsupported directories stop at:**
- matrices: `math/linalg` (`outer_product`), `math/linalg/glsl`, `hlsl`;
- Objective-C: the `sys/darwin` framework packages and `sys/info`;
- `intrinsics.syscall`: `sys/darwin`, and through it `testing` and `terminal`;
- `f16` arithmetic and `llvm.sin.f16`: `math`, `math/cmplx`;
- `llvm.aarch64.neon.cls`: `simd/arm`;
- single items in `bufio`, `encoding/uuid`, `math/big`, `sys/llvm` and `sys/orca`.

**`core:testing`.** Test packages that import the unmodified `core:testing` build and run under `vili test`, among them ols's, markdown-preview's and upstream's `tests/core`. This holds even though the whole-package check of `core:testing` stops at `intrinsics.syscall`: those programs reach only its libc-based paths.

## Upstream tests and projects (375 targets)

`m7.5/scripts/realworld.sh` runs these 375 targets with both compilers:
- upstream's examples, `tests/core`, `tests/internal` and `tests/issues`;
- the four projects.

The targets are `m5.5/results/realworld/targets.tsv`, unchanged since alpha.1. Before M7.5's runs, the script was reviewed for harness errors and six were fixed; its header lists them. One fix affects the counts: official's failed-test count had been recorded as 0 in every test target. Results on the release candidate: `m7.5/results/realworld/realworld-m75-run3.tsv`.

| Group | Targets | same | compiles | checks | tests-same | tests-differ | vili-rejects | vili-ice | vili-accepts | vili-unsupported | vili-option | n/a |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| karl2d | 32 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 31 | 0 | 1 |
| odin-http | 7 | 0 | 4 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 2 |
| ols | 2 | 0 | 1 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| markdown-preview | 9 | 0 | 0 | 7 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 2 |
| Odin examples | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 2 |
| Odin tests/core | 63 | 0 | 0 | 0 | 46 | 0 | 0 | 0 | 0 | 16 | 0 | 1 |
| Odin tests/internal | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 |
| Odin tests/issues | 258 | 4 | 13 | 16 | 63 | 0 | 0 | 0 | 2 | 32 | 27 | 101 |
| **total** | **375** | **4** | **18** | **24** | **110** | **0** | **0** | **0** | **2** | **81** | **27** | **109** |

**Notes on the M7.5 results:**
- **Missing diagnostics (2):** `test_issue_soa_column_escape` needs escape analysis, and `test_issue_atomic_access` needs the atomic-access analysis. Vili has neither.
- **Unsupported features (81):**
  - matrices: all 31 karl2d targets, `tests/core/encoding/cbor` and `tests/internal`;
  - in `tests/core`: maps with `cstring` keys (`encoding/json`, `flags`), imaginary literals (`fmt`, `strconv`), the `using` statement (`runtime`), non-constant `static` initializers (`os`, `path/filepath`), Objective-C (`sys/darwin`, `sys/info`), and single items in `c/libc`, `encoding/uuid`, `math/big`, `math/ease` and `slice`;
  - `examples/demo` stops at local procedure groups;
  - the rest are `tests/issues` programs, each stopping at one named feature.
- **Unsupported options (27):** other targets and build modes, and options Vili does not implement (`-lifetime-markers`, `-integer-division-by-zero:`, `-path-prefix-map:`), and several input packages.

Categories:
- **Agreement:** `same`, `compiles` (both build; interactive programs and servers are not run), `checks` and `tests-same`.
- **`tests-same` and assets:** some upstream test packages need downloaded assets that the repository does not include. Their tests fail identically under both compilers, and still count as `tests-same`.
- **Defects in Vili:** `vili-rejects` is a wrong rejection, and `vili-accepts` a missing diagnostic.
- **Missing features:** `vili-unsupported` and `vili-option` name a feature or option Vili does not implement.
- **`n/a`:** the official compiler rejects the target too.

**History:**
- alpha.2: 48 `tests-same`, 2 `same`, 11 `compiles`, 14 `checks`, 5 wrong rejections, 157 unsupported, 24 options (`m5.5/results/realworld/realworld-run6-final.tsv`).
- M7: 123 agree, 15 wrong rejections, 3 internal errors (`m7/results/realworld/realworld-m7-final.tsv`).

## Command line

| Option | State |
|---|---|
| `build`, `run`, `check`, `test`, `version`, `-out:`, `-file`, `-collection:`, `-define:`, `-disable-assert`, `-no-entry-point`, `-extra-linker-flags:`, `-no-bounds-check` | Supported. |
| `-dynamic-literals`, `-no-dynamic-literals`, `-export-dependencies:make\|json`, `-export-dependencies-file:` | Supported. Dependency export applies to `build`, `run` and `test`, as upstream. |
| `-o:*`, `-debug`, `-vet*`, `-strict-style`, `-microarch:`, `-thread-count:`, `-use-separate-modules`, `-ignore-unused-defineables` | Accepted with no effect (some warn). |
| `-target:` other than `darwin_arm64`, `-build-mode:` other than `exe` (including `static` and `shared`), `-sandbox-root`, several input packages | Refused. |
| `-all-packages`, `-workspace`, `-overlay`, `-path-prefix-map:`, `-integer-division-by-zero:`, `-lifetime-markers`, `-ignore-warnings` and other options | Refused as unknown. |
