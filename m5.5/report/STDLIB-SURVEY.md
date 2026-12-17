# M5.5 step 3: standard library survey

Date: 2026-12-16. Compiler: the M5.5 working tree (uncommitted). Reference: official Odin dev-2026-12 (`709b1cf`).

## Method

`m5.5/scripts/core_check_survey.sh` checks each of the 272 directories under `third_party/odin/core` that contain `.odin` files, with both compilers:
- **Vili**: `vili check --runtime DIR`;
- **official**: `odin check DIR -no-entry-point`.

It records the first Vili diagnostic. Vili's result is one of:
- `ok`;
- `syntax`: a parse error;
- `error`: a checker error;
- `unsupported`: an explicit unsupported-feature diagnostic;
- `internal`: an internal compiler error.

Checking a directory checks every declaration of that package. A program that imports the package checks only the declarations it reaches, so an unsupported feature in an unreached procedure does not affect it (see "Impact on programs" below).

Raw results:
- `m5.5/results/stdlib/survey-start.tsv`: the M5 baseline, re-run at the start of M5.5;
- `m5.5/results/stdlib/survey-step3.tsv`: after step 3.
- `m5.5/results/stdlib/survey-step6.tsv`: re-run on the step-6 compiler. 74 ok/ok, 176 unsupported/ok, 9 unsupported/fails, 13 error/fails. One package more checks completely than after step 3; there are still no wrong rejections and no internal errors.

## Results

| Vili / official | Start (M5) | After step 3 |
|---|---|---|
| ok / ok | 55 | **73** |
| **error / ok (wrong rejection)** | **53** | **0** |
| **syntax / ok (wrong rejection)** | **9** | **0** |
| unsupported / ok | 133 | 177 |
| internal error | 0 reported (one hidden behind an earlier error) | **0** |
| error / fails (both reject) | 13 | 13 |
| syntax / fails | 3 | 0 |
| unsupported / fails | 6 | 9 |

All **62 wrong rejections** are resolved:
- 18 packages now check completely;
- 44 now stop at an explicit unsupported feature that sits deeper in the package.

The unsupported count grew because packages that used to stop at a wrong rejection now stop at the next unsupported feature. No package went from accepted to rejected.

How packages moved:

| Start → after step 3 | Packages |
|---|---|
| error/ok → ok/ok | 15 |
| error/ok → unsupported/ok | 38 |
| syntax/ok → ok/ok | 3 |
| syntax/ok → unsupported/ok | 6 |
| syntax/fails → unsupported/fails | 3 |

## Root causes fixed

Each fix is to the compiler, not to the package, and each has a regression test (`tests/odin/runtime/057`–`092`, `tests/odin/reject/m55_*`, `tests/odin/unsupported/m55_*`). Upstream sources were not modified.

**Scoping and declarations**
- An import may share its name with a package-level declaration (`compress`).
- `@(export) foreign import` is package-scoped (`sys/darwin`).
- Default parameter values resolve names in the declaring package (`core:os` `Permissions_Read_All`, `cbor` `Decoder_Flags`).
- `@(private="file")` procedures were never checked or emitted (an internal error).
- False cycles through distinct and procedure types (`thread`, `encoding/json`).

**Constants**
- Pointer and endian-specific constant conversions.
- `transmute` of integer and bit_set constants.
- Selectors on constant compound literals.
- Enum constants as array lengths.
- `min`/`max` of endian-specific types.
- Mixed untyped `min`/`max`.
- `len`/`cap` of enum types.
- `ODIN_ROOT`.

**Operators and expressions**
- Mixed boolean `&&`/`||`; conditions of any boolean type.
- An implicit selector on the left of a comparison is checked after the right operand (`.Invalid <= kind`).
- A conversion's implicit-selector operand takes the target type (`Major(.Bytes)`).
- A ternary converts to a union hint.
- `in` through `^map`.
- `cstring` comparison by contents.
- `d == nil` on dynamic arrays and maps (an internal error).

**Types**
- `#subtype` fields.
- `#raw_union #packed`.
- Typed defaults of polymorphic record parameters.
- Record parameters selected through the type (`C.D`).
- A pointer to a struct converts to the type of its `using`/`#subtype` field (`^Chan(T)` → `^Raw_Chan`).
- Untyped constants cast to unions.

**Statements**
- Iterating a dynamic-array value.
- `string16` and `^string` iteration.
- Enumerated-array iteration.
- A value `switch` on a union.
- `#partial label: switch`.
- Termination of a block ending in a nested procedure.
- Multi-value assignment with implicit conversion.

**Selection and addressing**
- Array element letters and swizzles (values and assignment targets).
- `&u.(T)`.
- Type assertions through pointers.
- Endian-specific index types.

**Calls and polymorphism**
- `any` and `#any_int` scoring in procedure groups.
- Groups selected as `pkg.proc`.
- Parameter-type hints no longer hide unsupported features.

**Intrinsics**
- `atomic_type_is_lock_free`.
- The `Atomic_Memory_Order` and `Futex_Operation` enums.
- `ptr_offset`, `ptr_sub` and `mem_zero_volatile`.

**Syntax**
- Triple-quoted strings, raw and escaped, with upstream's indentation rules and diagnostics.
- Parenthesized compound-literal types (`&([dynamic]T){}`).

## Why the remaining packages stop (177 packages, all explicit "unsupported")

Each diagnostic names the feature at its source position. None is a wrong rejection, and none is an internal error. Counts are by first diagnostic, so a package can contain further gaps.

| Feature (first diagnostic) | Packages | Release impact |
|---|---|---|
| Atomic intrinsics (`atomic_thread_fence`, `_load/_store/_exchange_explicit`, `atomic_or`) | 43 (36 of them `crypto`) | High. All of `crypto`, plus `sync`, `sync/chan`, `thread`, `mem/virtual`, `container/pool`, `debug/trace`, `encoding/pem`, `text/table`. Programs that use threads, synchronisation or crypto cannot be built. Deferred (R-28, LSE atomics). |
| `bit_field` types | 32 | Medium. `rexcode`, `sys/darwin` Mach types, `mem` rollback-stack allocator, `image` formats. Deferred (R-26). |
| `#align` above 16 | 17 | Medium. Cache-line-aligned types in `sync`, `container`, `crypto`. Deferred. |
| `#simd` parameters of `"c"` procedures | 13 | Low. SIMD helper packages. Deferred (R-28). |
| Enums and bit_sets with endian-specific bases | 13 | Low. Binary-format packages (`compress`, `image`, `debug/pe`). Deferred (R-69). |
| Objective-C (`objc_object`, `objc_class`) | 8 | Low on the command line; blocks `vendor/darwin`. Deferred (R-28). |
| SIMD intrinsics (`simd_shuffle`, `swizzle`, `simd_saturating_add`), NEON LLVM intrinsics, element-wise array operators | 9 | Low. Deferred (R-27, R-28). |
| `#soa`, matrices, complex numbers (`complex`, `conj`), 128-bit conversions and bit_sets | 10 | Medium for `math/linalg` and `strconv` (complex formatting). Deferred (R-26). |
| `intrinsics.read_cycle_counter` | 4 | Medium. `time` (the `perf` tick counter) and `testing`. Deferred (R-69). |
| `auto_cast`, `x->f()` calls, foreign variables, `alloca`, `c_va_list`, `cpu_relax`, `syscall`, `unlikely`, `type_is_numeric`, `[dynamic; N]T`, `#min_field_align`, and others (1–3 packages each) | ~25 | Low to medium. `sort` (`->`), `io` (`alloca`), `c` (`c_va_list`), `os` via `sys/posix` (foreign variables). Deferred (R-69). |
| Inferred results; multiple constant declarations | 2 | Parser and checker items, handled in step 4. |

### Impact on programs: the priority packages

Whole-package checks stop at unsupported features in procedures that a program may never call. A program using the priority packages builds and runs with output identical to the official compiler. The program below imports `fmt`, `math`, `os`, `strconv`, `time` and `mem` and calls:
- `math.sin`, `math.sqrt`, `math.floor`;
- `strconv.parse_int`, `strconv.write_float`;
- `os.args`;
- `time.Duration` formatting;
- `mem.align_forward_int`.

The program became the release test `tests/odin/runtime/115_m55_priority_packages.odin` in step 6.

| Package | Whole-package check | First unsupported feature in the package |
|---|---|---|
| `fmt`, `strings`, `bytes`, `slice`, `unicode`, `unicode/utf8`, `math/bits` | **ok** | none |
| `c` | unsupported | `intrinsics.c_va_list` (C `va_list` interop) |
| `os` | unsupported | foreign variables in `sys/posix` (`environ`) |
| `time` | unsupported | `intrinsics.read_cycle_counter` (`time.tick_now` and similar) |
| `strconv` | unsupported | complex-number formatting |
| `mem` | unsupported | `bit_field` in the rollback-stack allocator |
| `math` | unsupported | `f16` LLVM math intrinsics (`math.sin(f16)`) |

The real-world and upstream test evaluation (step 6) measures which programs reach these features.

## Packages that both compilers reject (22)

The official compiler also rejects these directories, so they are excluded from the compatibility count:
- `odin/format`, `odin/printer` and `path`: deprecated packages that `#panic` deliberately. Vili reports the same compile-time panic.
- Eleven `rexcode/isa/*/tools` directories: more than one `main` in one package. Vili reports the redeclaration.
- `rexcode/*/tablegen*`, `crypto/kmac`, `odin/parser`, `sys/freebsd` and `sys/linux/uring`: official fails for target or entry-point reasons. Vili stops earlier, at an unsupported feature.

## Distinguishing bugs from unsupported functionality

A result counts as a wrong rejection only when the official compiler accepts the package and Vili reports a checker or syntax error. After step 3 there are none.

Every remaining Vili rejection of a package that the official compiler accepts carries the `[unsupported]` category and names the feature. The `unsupported` corpus suite checks that such programs are refused and never miscompiled.

Two diagnostics were relabelled during the step:
- dynamic literals under `#+feature dynamic-literals` were reported as a type error and are now reported as unsupported;
- `bit_field` was reported at the start of the first file and is now reported at the type.

The stale "(M1 subset)" wording was removed from 21 diagnostics.
