# Compatibility of Vili (development state after M7)

This document reports what was measured against one pinned reference: official Odin `dev-2026-12` (commit `709b1cf`), on arm64 macOS. It is a record of results on named code, not a promise about other code. What is missing is listed in [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md).

**Which version this describes.** The sections marked M7 describe the unreleased state at the end of milestone M7 (Real-World Odin Compatibility). The latest release is still 0.1.0-alpha.2. Sections marked alpha.2 were measured on the 0.1.0-alpha.1 release candidate and re-checked for 0.1.0-alpha.2, and were not repeated in M7.

**How to read it:**
- **Same** means the same output (stdout, stderr and exit status), or for test packages the same numbers of passing and failing tests and the same exit status.
- **Unsupported** means Vili stopped with an `[unsupported]` diagnostic naming a feature it does not implement. That is a refusal, not wrong code.
- **Wrong rejection** means Vili rejected valid code with an ordinary error. It is a bug in Vili.

Agreement on these programs does not prove that Vili is correct on other programs. The evidence for M7 lives under `m7/` in the repository: `m7/report/WORKLOG.md`, `m7/report/M7-AUDIT.md` and the raw results under `m7/results/`. The alpha.2 evidence is under `m5.5/` and `m6.5/`.

## Summary

| Evaluation | Result |
|---|---|
| Real projects, unmodified (M7) | 2 of 4 build and pass functional checks (ols, odin-http `examples/minimal`); markdown-preview passes all 6 of its test packages, but its app is not built; karl2d does not build (see below) |
| Whole-package check of every `core` directory, 272 (M7) | **202** check with both compilers (74 at the start of M7, same script); 55 stop at a named unsupported feature; 14 fail with both compilers; 1 stops at an unsupported feature where official fails too; **0 wrong rejections, 0 internal errors, 0 hangs** |
| Vili test corpus (`tests/odin`): official vs every Vili backend vs the OIR interpreter | 651 of 651 on the final M7 code (alpha.2: 458 programs; M7 report §7 lists the suites) |
| M7 structure-aware fuzzer (`difftest m7fuzz`), official as the oracle | valid programs: 800 of 800 agree (seed 6); programs with one injected error: 400 of 400 reject at the same first position (seeds 4 and 5). These cover only the generator's space. |
| Parser over every `.odin` file of the pinned upstream tree (alpha.2) | 3,343 of 3,347 files parse; the other 4 are invalid fixtures that the official compiler also rejects |
| Upstream examples, `tests/core`, `tests/internal`, `tests/issues` and projects: 375 targets (M7, re-run at the end) | 81 test packages with the same results as official (alpha.2: 48); 42 targets compile or check alike; 5 differ, all for environmental reasons; 15 wrong rejections; 2 missing diagnostics; 115 stop at an unsupported feature or option. Details: M7 report §6, `m7/results/realworld/realworld-m7-final.tsv`. |

M7 found and fixed eight silent miscompilations, seven of them older than M7. The final audit found one (`soa_zip` with named arguments in an order other than the hint's fields). The sweep of upstream tests after it found two more (`string16` constants; the `context` after an early `return`). Each has a test. The open items are listed in KNOWN-LIMITATIONS.md. Neither the audit nor the test suites can establish that no other miscompilation exists.

## Real projects (M7)

All four projects are pinned and used unmodified, against the pinned upstream `core:`: ols `d2d09b5`, odin-http `5e301be`, markdown-preview `8d17653`, karl2d `0f9f6a3`. Details: `m7/results/projects/`.

| Project | Parses | Checks | Compiles | Links | Executes | Tests / functional check |
|---|---|---|---|---|---|---|
| ols | yes | yes | yes | yes | yes | 1081/1081 tests under `vili test` (official: 1081/1081); a scripted LSP session gave normalized responses identical to official's build in 3 of 3 runs |
| odin-http (`examples/minimal`) | yes | yes | yes | yes | yes | an HTTP probe (GETs, a POST, keep-alive, 50 concurrent requests) gave responses identical to official's build, `date` header masked |
| markdown-preview | yes | test packages only | test packages | test packages | test packages | 6 of 6 test packages (281 tests) pass with both compilers; the app needs Objective-C and `-build-mode:static` |
| karl2d | yes | no: `matrix[4, 4]f32`, then Objective-C on macOS | — | — | — | — |

Caveats:
- `vili test` is a weaker runner than official's (no tracking allocator, no per-test panic recovery, no timeouts), so ols's equal pass count rests on weaker checks.
- After the concurrent burst, both builds of odin-http hang at shutdown; this reproduces with official.
- Not checked: other odin-http examples, HTTPS, ols's `odinfmt`, performance under load, long-running sessions.
- markdown-preview's test script copies a prebuilt library into a temporary directory because both compilers split `-extra-linker-flags` at spaces.

## Language features (M7)

| Feature | State |
|---|---|
| Scalars: integers up to 128 bits, floats, booleans, runes, endian-specific integers | supported. Run-time `f16` arithmetic since M7. `f16` in some intrinsics, some 128-bit conversions and some operations on 128-bit endian-specific integers are unsupported. |
| Complex and quaternion values | arithmetic, `complex()`/`quaternion()`, `conj`, `abs` supported (M7). `conj` of untyped constants and element-wise on arrays is unsupported. |
| Strings, `cstring`, `string16` | supported. Since M7 an empty string constant has a nil data pointer, as upstream. |
| Arrays, slices, dynamic arrays, maps, enumerated arrays | supported, including `[dynamic; N]T` (M7), dynamic array and map literals under `#+feature dynamic-literals` (M7), map keys of comparable struct, union and array types (M7), and `[?]T` literals with indexed elements. Map keys of some other types (for example `cstring`) are unsupported. |
| Array programming | `+ - * / % %% & \| ~ &~` and unary `- + ~` on fixed arrays, enumerated arrays and `#simd` vectors, and compound assignment (M7). Some element types, and expressions of more than 4096 scalar operations, are unsupported. |
| Structs (`#packed`, `#raw_union`, `#align`, `#min_field_align`, `#max_field_align`, `using` fields, `#subtype`), unions (`#no_nil`, `#shared_nil`), enums, bit_sets | supported. `#align` up to 4096 since M7 (above that unsupported). Enums and bit_sets with endian-specific bases since M7, with a few refusals (atomics on big-endian enums, big-endian enums in `"c"` signatures). Bit_sets wider than 64 bits beyond copies are unsupported. |
| `bit_field` | supported (M7), including `using` bit_fields in structs, conversions and the `type_field_bit_*` intrinsics. Big-endian fields or backings are unsupported. |
| `#soa` | `#soa[N]T`, `#soa[]T` and `#soa[dynamic]T`, with upstream's layout: indexing, field access, `len`/`cap`, `for` by value, slicing, `append_soa`/`make_soa`/`delete_soa`/`clear_soa`, `soa_zip`/`soa_unzip`, polymorphic patterns (M7). `#soa` pointers, `for &v in`, `#soa[dynamic; N]T`, `#soa_split` and `#soa` compound literals are unsupported. |
| Matrices | unsupported |
| Procedures: Odin and C calling conventions, multiple results, named results, default values, variadics, `#c_vararg`, procedure groups, procedure values, nested procedures (Odin has no closures), `x->f(..)` selector calls (M7) | supported. Some calling conventions, `#must_tail` and bodies of procedures with `#c_vararg` parameters are unsupported. |
| Parametric polymorphism: `$T`, `$N`, polymorphic records, `where` clauses, specialisation, `#simd[$N]$E` patterns (M7), procedure-type specializations (M7) | supported. Procedures as constant polymorphic parameters and polymorphic `deferred_*` are unsupported. |
| Control flow: `if`, `for` (including ranges, strings, maps, enumerated arrays and, since M7, enum types), `switch` (including type switches and, since M7, enum ranges in `case`), `defer`, labels, `fallthrough`, `or_return`, `or_else` (multi-value and diverging forms since M7), `or_break`, `or_continue` | supported |
| Declarations | order-independent constants and types inside blocks and statement-level `when` branches (M7); foreign variables (M7, not thread-local) |
| `when`, `#config`, `-define`, `#defined`, `#assert`, `#panic`, build tags and file suffixes | supported |
| Type information, `any`, `typeid`, reflection through `core:reflect` | supported |
| `@(init)`, `@(fini)`, `@(disabled)`, `@(private)`, `@(export)`, `@(link_name)`, `@(require_results)`, `@(thread_local)` | supported |
| `#load`, `#load_directory`, `#exists`, `#load_hash`, `#hash`, `#location` | supported (M7), with upstream's path rules. `-sandbox-root`, the `system:` collection, non-regular files and files over 256 MiB are refused. |
| Atomics | loads, stores, exchange, compare-exchange, arithmetic and bitwise read-modify-write, fences, all six orderings, on 1- to 8-byte types; `cpu_relax` (M7). 16-byte atomics are unsupported. |
| Other intrinsics (M7) | `alloca` (native backend), `read_cycle_counter`, `read_cycle_counter_frequency`, `simd_shuffle`, `swizzle`, `simd_extract`/`simd_replace` with a variable index, `prefetch_*`, `likely`/`unlikely`, `type_has_field`, `type_field_type`, `type_merge`, `type_base_type`, `offset_of_by_string`, `expand_values`/`**x`, `c_va_list` with `c_va_end`, `c_va_copy` and scalar `c_va_arg` |
| SIMD | `#simd` arithmetic, shuffles and lane-wise casts are supported. 38 of upstream's `simd_*` intrinsics, `#simd` parameters of `"c"` procedures and NEON intrinsics are unsupported. |
| Objective-C, inline `asm`, `syscall` | unsupported |
| `foreign import` of system libraries, frameworks, `.a`, `.o` and `.dylib` files | supported |

## Standard library (M7)

A program builds when the declarations it actually reaches are supported. The survey below is stricter: `vili check DIR --runtime` checks every declaration of the package, against `odin check DIR -no-entry-point`. The exit status decides, and crashes and time-outs have their own categories. Script: `m7/scripts/stdlib_survey.sh`; results: `m7/results/stdlib/survey-final.tsv` (and `survey-start.tsv` for the start of M7).

| Category | Start of M7 | End of M7 |
|---|---:|---:|
| ok with both compilers | 74 | 202 |
| unsupported in Vili, ok in official | 183 | 55 |
| fail with both (deprecated packages, tool `main` redeclarations, Linux-only `uring`) | 13 | 14 |
| unsupported in Vili, failing in official too | 2 | 1 |
| Vili error where official is ok (wrong rejection) | 0 | 0 |

The M5.5 survey script classified the same starting point as 74 ok, 176 unsupported and 22 rejected by official. The M7 script is stricter (see its header), so the categories other than ok differ.

Whole-package checks that pass at the end of M7 include `fmt`, `strings`, `bytes`, `strconv`, `os`, `mem`, `mem/virtual`, `sync`, `sync/chan`, `thread`, `time`, `net`, `nbio`, `log`, `flags`, `reflect`, `encoding/json`, `encoding/cbor`, `encoding/xml`, `image`, `image/bmp`, `math/rand`, `c/libc`, `sys/posix`, `odin/parser`, and 47 of the 65 `crypto` directories. A passing whole-package check means the package type-checks; it does not mean every procedure was run.

The 55 remaining unsupported directories stop at, most often:
- `#simd` parameters of `"c"` procedures (29 directories: `core:simd/arm`, and through it `compress/*`, `archive/*`, `encoding/uuid/legacy` and the hardware paths of `crypto/*`);
- Objective-C (8: the `sys/darwin` framework packages and `sys/info`);
- `intrinsics.syscall` (3: `sys/darwin`, and through it `testing` and `terminal`);
- other SIMD intrinsics (`simd`, `image/png`, `image/jpeg`), matrices (`math/linalg/glsl`, `hlsl`), `f16` intrinsics (`math`, `math/cmplx`), and single items in `bufio`, `hash`, `math/big`, `math/linalg`, `encoding/uuid`, `sys/llvm`, `sys/orca`, `text/scanner`.

Test packages that import the unmodified `core:testing` build and run under `vili test` (ols's and markdown-preview's), although the whole-package check of `core:testing` stops at `intrinsics.syscall`: those programs reach only its libc-based paths.

## Upstream tests and real projects (alpha.2)

Run 6 of `m5.5/scripts/realworld.sh`, on the alpha.1 release candidate after the final hardening pass, and re-run for 0.1.0-alpha.2 (M6.5 final verification, 2026-12-19) with byte-identical results (`m6.5/results/verification/realworld.tsv`). Projects are pinned and unmodified: ols `d2d09b5`, karl2d `0f9f6a3`, odin-http `5e301be`, markdown-preview `8d17653`. Full results: `m5.5/results/realworld/realworld-run6-final.tsv`; analysis: `m5.5/report/REALWORLD.md`. M7 re-ran this evaluation at its end; the summary above has the M7 results, and the table below stays as the alpha.2 record.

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

Of the five `tests/issues` wrong rejections above, M7 fixed two (7430 and 7502, local types used before their declaration); 7260, 7566 and `type_info_variant_shim` remain.

## Command line (M7)

| Option | State |
|---|---|
| `build`, `run`, `check`, `test`, `version`, `-out:`, `-file`, `-collection:`, `-define:`, `-disable-assert`, `-no-entry-point`, `-extra-linker-flags:`, `-no-bounds-check` | supported |
| `-dynamic-literals`, `-no-dynamic-literals`, `-export-dependencies:make\|json`, `-export-dependencies-file:` | supported (M7). Dependency export applies to `build`, `run` and `test`, as upstream. |
| `-o:*`, `-debug`, `-vet*`, `-strict-style`, `-microarch:`, `-thread-count:`, `-use-separate-modules`, `-ignore-unused-defineables` | accepted with no effect (some warn) |
| `-target:` other than `darwin_arm64`, `-build-mode:` other than `exe` (including `static` and `shared`), `-sandbox-root` | refused |
| `-all-packages`, `-workspace`, `-overlay`, `-path-prefix-map:`, `-integer-division-by-zero:`, `-lifetime-markers`, `-ignore-warnings` and other options | refused as unknown |
