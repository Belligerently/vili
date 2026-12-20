# Known limitations of Vili 0.1.0-alpha.3

Vili is alpha software. It implements a subset of the Odin language. Its reference is one pinned official release, Odin `dev-2026-12` (commit `709b1cf`). This file lists what is missing or different. [COMPATIBILITY.md](COMPATIBILITY.md) gives the measured results.

This file describes release 0.1.0-alpha.3 (milestones M7 and M7.5). Earlier releases have their own copy of this file at their tag. [CHANGELOG.md](../../CHANGELOG.md) lists what each release changed.

**The rule Vili follows:** a construct it does not implement is refused with an `[unsupported]` diagnostic that names the feature. It is never compiled on a best-effort basis. A program that Vili builds is meant to behave exactly as the official compiler's `-o:none` build does. Any difference is a bug; please report it (see [SECURITY.md](../../SECURITY.md) and [CONTRIBUTING.md](../../CONTRIBUTING.md)).

## Platform

- **arm64 macOS only.** Only `-target:darwin_arm64`, and only `-build-mode:exe`. No static or shared libraries, objects, assembly output, WebAssembly or cross-compilation. M7 looked at `-build-mode:static` and `-build-mode:shared` and deferred both: the official library modes also export runtime initialization with their own symbol visibility, and Vili could not show that it would preserve the ABI, symbol visibility and linkage.
- **Linking needs Apple's Command Line Tools** (`clang`, Apple `ld`). Vili generates machine code itself, and the release binary contains no LLVM or Cranelift code generator.
- **Programs Vili builds require the macOS version they were built on, or later.** The official compiler behaves the same way: neither passes a minimum version to the linker by default. `vili` itself runs on macOS 11 or later.
- **`@(extra_linker_flags=...)` on `foreign import` is passed to the linker,** before the library, as upstream does. Vili runs the linker without a shell, so the value is split at whitespace, and a value containing quotes, backslashes, `$` or backquotes is refused with an `[unsupported]` diagnostic. The official compiler also splits `-extra-linker-flags` at spaces, so neither compiler can pass a path containing a space that way.
- **The `vendor:` collection is not included** in the release archive. To try `vendor:` packages, set `ODIN_ROOT` to a full Odin `dev-2026-12` tree. Some of them need features from the next section, Objective-C in particular.

## Language and library features not supported yet

Each of these is refused with an `[unsupported]` diagnostic.

| Area | Not supported |
|---|---|
| Objective-C | `objc_*` attributes and intrinsics (`@(objc_class)`, `intrinsics.objc_object`, ...). This blocks the `core:sys/darwin` framework packages (Foundation, CoreFoundation, CoreGraphics, ...), `core:sys/info`, `vendor:darwin` packages such as AppKit and QuartzCore, karl2d's macOS platform layer and markdown-preview's app. Deferred by M7. |
| Matrices | `matrix[R, C]T` and its operations, and the intrinsics that work on them (`outer_product`, ...): `core:math/linalg`, `glsl`, `hlsl`; karl2d. Deferred by M7. |
| SIMD | All 71 of upstream's `simd_*` intrinsics are implemented (M7.5; [docs/SIMD.md](../SIMD.md) has the support matrix), as are `#simd` parameters and results of `"c"` procedures and the AArch64 LLVM intrinsics that `core:simd/arm`, `core:hash` and `core:crypto` use (CRC32, `pmull64`, dot products, SHA-1/256/512, AES). Not supported: `fused_mul_add` and `sqrt` on `f16` values and lanes; the `simd_*` intrinsics that compute on `f16` lanes (arithmetic, min/max, comparisons, reductions, rounding; storage, operators and lane movement of `f16` vectors work); other `llvm.*` foreign intrinsics; `#simd` results of fewer than 8 bytes from `"c"` procedures. Some operations are lowered lane by lane rather than to one NEON instruction: correct, but slower (see docs/SIMD.md). |
| Inline assembly and system calls | `asm` templates; `intrinsics.syscall` and `syscall_bsd` (reached by `core:sys/darwin`'s XNU wrappers, and so by whole-package checks of `core:testing`, `core:terminal` and `core:os` in `--check-all` mode). Deferred by M7 with inline assembly. |
| `#soa` | `#soa_split`; compound literals of `#soa` slices and dynamic arrays (fixed `#soa` array literals work); a field of a constant `#soa` array used where a constant is required (`N :: STUFF.n[2]`). `#soa` pointers, `for &v in` over `#soa` arrays and `#soa[dynamic; N]T` were added in M7.5. |
| Atomics | 16-byte atomics (`u128`, `complex128`), which official accepts on arm64; atomics on enums with a big-endian base. |
| Types | Imaginary literals (`2i`, `1.5j`, `3k`), and so complex and quaternion constants written with them (`7+3i`; `complex(..)`, `quaternion(..)` and complex arithmetic work: upstream's tests/core/fmt reaches this first); `bit_field` with big-endian fields or backing; `#align` above 4096; `#reverse for` over a bit_set; unary `-` and `+` on endian-specific values (`-x` with `x: f64le` or `i32be`); some operations on 128-bit endian-specific integers (`&`, `~`, shifts); some 128-bit conversions; `f16` in some intrinsics (`abs`, LLVM `sin`); map keys of some types (for example `cstring`); `type_fixed_capacity_dynamic_array_len_offset`; `type_has_field`/`type_field_type` on arrays, `#simd`, dynamic arrays, maps, complex and quaternion types; `using` fields of types other than structs and bit_fields (for example `using v: [3]f32`, `core:sys/orca`). Bit_sets wider than 64 bits, with an array underlying type such as `[4]u64`, were added in M7.5. |
| Array programming | Element types of 128 bits, endian-specific, complex or quaternion, and bit_sets over 64 bits; more than 4096 scalar operations in one expression (a Vili bound). `conj` of an untyped constant and element-wise `conj` on arrays. Assigning through a `swizzle(..)` call. |
| Control flow | `switch` on a bit_set value (`switch s { case B{1, 2}: ... }`). |
| Procedures | Procedures as constant polymorphic parameters (`$f: proc(...)`, called with a procedure; declaring one works); constant compound literals containing union conversions; `#must_tail`; some calling conventions; polymorphic `deferred_*` procedures; some procedure aliases; bodies of procedures with `#c_vararg` parameters (so `c_va_start`); `c_va_arg` of an aggregate type; structs other than 1-, 2-, 4- or 8-byte `#raw_union`s as `#c_vararg` elements; enums with a big-endian base as parameters or results of `"c"` procedures; two foreign declarations of one symbol that differ as `uintptr` and `rawptr`. |
| Declarations | `using` as a statement (`#+feature using-stmt`; upstream's tests/core/runtime reaches this first; `using` fields work); multiple constant declarations of types or procedures; `static` locals initialized with a compound literal that Vili cannot fold to a constant; thread-local foreign variables; enum `case` ranges of more than 65536 values and `**x` over arrays of more than 4096 elements (Vili bounds). |
| Compile-time file access | The `system:` collection in paths; `-sandbox-root` (Vili does not confine `#load` and does not pretend to); files that are not regular files (FIFOs, devices) and files over 256 MiB. |
| Build | `-build-mode:` other than `exe`; `-all-packages`; several packages on one command line; `-workspace`, `-overlay`, `-path-prefix-map`, `-integer-division-by-zero:*`, `-lifetime-markers`, `-ignore-warnings`. These are refused. |
| Cranelift (development builds only) | `intrinsics.alloca`. The release build has only the native backend, which supports it. |

The standard-library survey (`m7.5/results/stdlib/survey-final.tsv` in the repository) lists, for each `core` directory, the first unsupported feature that a whole-package check reaches: 23 of the 272 directories stop at one (matrices and `outer_product`; Objective-C; `intrinsics.syscall`; `f16` arithmetic and `llvm.sin.f16`; `llvm.aarch64.neon.cls` and `llvm.bitreverse`; operators on `u128be`; one 128-bit conversion in `core:math/big`; a non-constant `static` local initializer in `core:bufio`; a `using` field of a non-struct type in `core:sys/orca`). Programs often build even when a package they import contains such a feature: Vili, like the official compiler, compiles only the declarations a program reaches.

## Open items from the M7 final audit

Both items the M7 final audit (`m7/report/M7-AUDIT.md`) left open were fixed in M7.5. Indexing a constant `#partial` enumerated array at an element its literal leaves out is now reported as official reports it. `for &v in` over an `#soa` array and `#soa` pointers are implemented.

## Valid programs Vili rejects

This section lists valid programs that Vili rejects with an ordinary error rather than an `[unsupported]` diagnostic (a rejection, never wrong code). None are known at alpha.3. M7.5's sweep of the 375 upstream test targets (`m7.5/results/realworld/`) found none; every target that official accepts and Vili refuses stops at an `[unsupported]` diagnostic for a feature in the table above, or at a command-line option Vili does not support.

The fifteen that M7 listed here are fixed (comparing constant compound literals, issue 7260; constant aggregate polymorphic arguments, issue 7566; type switches through the `Type_Info` by-value shim; multi-value calls in array literals; comparing a union with a converted variant, `archive/sevenz` and `archive/zip`; an implicit selector typed from context, `compress`; positional `#soa` literals, `fmt`; `#hash` of a non-literal constant, `hash`; a name declared later in the procedure, `runtime`; static locals, `text/edit`; bit_sets over `[4]u64`, `internal`; issues 7188 and 2039), or now stop at a named unsupported feature (issue 7700: a field of a constant `#soa` array). Some of those packages then reached an unsupported feature (the `using` statement, imaginary literals, matrices) or, in `compress`, a silent miscompilation that M7.5 fixed (the order of evaluation in assignments; see the changelog).

## Defects in the official compiler that Vili does not reproduce

Comparing against official `dev-2026-12` during M7 and M7.5 found these defects in the official compiler. None was reported upstream. Since official is the oracle of every differential test, the corpus avoids these cases, and Vili's behaviour in them has no reference to be checked against.

- **`or_else` with several values and a plain call as the default.** With a failing left side (`next(-1) or_else pair()`), official returns the left side's zero values at `-o:none` and prints uninitialized memory at `-o:speed`. Vili returns the default's values, which is what the checker's typing describes.
- **`~` on a boolean.** Official's `~b` is a bitwise not of the whole byte, so `~true` is the byte 254, which is still true; Vili now matches this at run time. A typed constant `~bool(true)` crashes official (an assertion in `llvm_backend_expr.cpp`), and `transmute(u8)(~b)` crashes it too, so Vili's constant folding of `~bool` has no oracle and keeps its earlier result.
- **Constant index into a `#load(.., []T)` constant.** With a multi-byte `T`, official's `W[i]` returns byte `i` of the data, not element `i` (for the bytes `12 34 56 78 ff 01 02 03` and `[]u16`, `W[0]` prints 18 instead of 13330), at `-o:none`, `minimal` and `speed`. Through a variable it gives the right element. Vili gives the element in both forms.
- **Constant struct literal through a `using` bit_field.** A constant literal naming a field of a `using` bit_field field loses it (`A{lo = 3}` prints `lo = 0`). The non-constant form is right. Vili builds these literals at run time and stores the fields as written.
- **Iterating a big-endian bit_set.** `for e in s` over a `bit_set[E; u16be]` does not terminate in the official build (it prints `%!(BAD ENUM VALUE=2048)` until stopped). Vili visits each element once.
- **`count_*` on big-endian integers (inconsistent, but matched).** At run time official counts the stored, byte-swapped bits and reads the result back in that byte order (`count_leading_zeros(u32be(1<<20))` prints 318767104); on a constant it folds by value (11). Vili reproduces both, because both are official behaviour; the runtime's `card` of such a bit_set inherits the same result in both compilers.
- **`c_va_arg` of a struct.** `intrinsics.c_va_arg(&list, P)` for a struct `P` crashes official while compiling (SIGSEGV). Vili refuses it as unsupported.
- **Structs as `#c_vararg` elements.** Official passes each field in its own promoted slot (`printf("%llx", W{1, 2})` prints `1`), which is not the C ABI. Vili refuses such structs instead of copying either behaviour (1-, 2-, 4- and 8-byte `#raw_union`s are passed as one integer, as official does).
- **`soa_zip` with named arguments out of field order.** Official's checker accepts it and its LLVM backend then fails an assertion, so official builds nothing. Vili accepted it and miscompiled it until the M7 audit; it now takes the hint type only when the names come in its field order, so assigning the result to `#soa[]S` is a type error.
- **A global initialized from a constant literal with an `any` field.** For `g := [2]Pair{{"a", 1}, {"b", "two"}}` where `Pair` has an `any` field, official accepts the global (the literal is not a constant, so it is initialized at startup) but prints garbage for the `any` field (found in M7.5). Vili's result for this case has no reference, so the M7.5 test of `any` globals (runtime/229) leaves it out.
- **odin-http shutdown hang.** After a burst of 50 concurrent requests, `examples/minimal` hangs at shutdown (SIGINT) when built by either compiler: threads keep looping on connections in the `Closing` state. It reproduces with official, so it is not counted as a Vili defect; it was not investigated further.

Out-of-range float-to-integer lane casts (`cast(#simd[4]i32)` of `1e10`) are undefined in LLVM: official prints 0 and Vili saturates.

## Differences in behaviour

- **One error per run.** Vili stops at the first error. The official compiler reports up to 36. Error positions and categories aim to match the official compiler; the wording may differ.
- **Some invalid programs are accepted.** These are missing diagnostics, not miscompilations. Vili accepts some programs that the official compiler rejects, for example:
  - a polymorphic default value that mixes `$T` with an untyped constant (`x: T = T(7) / 2`);
  - a source file without the `.odin` extension given as the input;
  - writes to `@(rodata)` variables through atomics (Vili does not track `@(rodata)` on variables);
  - a call to a procedure with a `deferred_*` attribute inside a ternary expression (upstream test `test_issue_5105_5569`);
  - a field written plainly that is also accessed atomically (upstream test `test_issue_atomic_access`; official's atomics analysis);
  - returning the address of a local or a slice of a local array (`return &x`, `return a[:]`): Vili has no escape analysis (upstream test `test_issue_soa_column_escape`);
  - statements after a call to a diverging procedure (`-> !`), `panic`, `break` or `continue` in the same block, which official reports as never executed. After a `return`, Vili reports a different first error. Found by the M7.5 final audit.

  M7.5 added the missing diagnostics for use from another package of `@(private)` and `#+private` declarations, names promoted twice by `using` fields of one struct, type assertions on constants, the `#simd` element types and lengths upstream refuses, and constant compound literals that store a value in an `any` field. M7 added the missing diagnostics for indexing a constant with a non-constant index, enumerated array literals that leave cases out without `#partial`, `offset_of` as an untyped integer, a constant `cstring` cast to a pointer, and atomic accesses through `transmute` to a misaligned address.

  The programs Vili builds from such sources still behave as written.
- **Atomics.** Vili does not use a variable's own `@(align)` to raise its known alignment for the atomic alignment check, and does not emit upstream's warning when a local's address is taken only by atomics. A weak compare-exchange never fails spuriously, which the semantics allow. The multithreaded tests show what this hardware did in those runs; they do not prove that every weaker ordering is placed correctly.
- **Bounds check of a whole `#soa` element store.** In `s[i] = v`, where `s` is an `#soa` array, Vili checks `i` before evaluating `v`; official checks it when storing. A program differs only if `i` is out of range, and then only in the side effects of `v` that happen before the bounds-check panic. Stores to one field (`s[i].x = v`) and to ordinary arrays follow official's order. Found by the M7.5 final audit.
- **`intrinsics.alloca`** has no stack probe, like official's `-o:none` build. Whether a very large size can step over the guard page was not checked in either compiler.
- **`prefetch_*`, `likely` and `unlikely`** are accepted and checked, but emit no prefetch instruction and no branch hint. Observable behaviour is the same.
- **`vili test` is Vili's own runner, not upstream's `core:testing` runner.** Since M7.5 it keeps upstream's per-test behaviour where it can:
  - each test runs in its own process, so a panic, a failed `testing.fail_now`, or a signal fails that test and the run goes on; `testing.expect_assert` and `expect_signal` are honoured, with upstream's matching rules;
  - each test gets upstream's tracking allocator (`ODIN_TEST_TRACK_MEMORY`, default true); leaks and bad frees are reported, and fail the test with `ODIN_TEST_FAIL_ON_BAD_MEMORY`; `ODIN_TEST_ALWAYS_REPORT_MEMORY` and `ODIN_TEST_THREAD_MEMORY` are read too;
  - `ODIN_TEST_RANDOM_SEED`, `ODIN_TEST_NAMES` (`name` or `package.name`) and `ODIN_TEST_LOG_LEVEL` work as upstream;
  - tests declared inside `when` blocks are found.

  Differences that remain:
  - tests run one at a time, in source order, not on a thread pool (`ODIN_TEST_THREADS` is ignored);
  - no timeouts (`testing.set_fail_timeout` has no effect);
  - a test that calls `os.exit` ends only its own process: Vili reports the test with the exit code and goes on, where official's runner exits at once;
  - the output options (`ODIN_TEST_FANCY`, `ODIN_TEST_PROGRESS_WIDTH`, `ODIN_TEST_SHORT_LOGS`, `ODIN_TEST_JSON_REPORT`, `ODIN_TEST_CLIPBOARD`, `ODIN_TEST_GO_TO_ERROR`, `ODIN_TEST_LOG_STATE_CHANGES`) are ignored, and the output format differs.

  As under `odin test`, `ODIN_TEST` is `true`, and the runtime starts up as usual (`@(init)` procedures, global initializers, `os.args`) before the tests run.
- **Options accepted with no effect.**
  - `-o:speed`, `-o:size`, `-debug`: Vili has one code quality level (a block-local cleanup and register allocation, always on; see below) and generates no debug information. It warns.
  - `-vet*`, `-strict-style`: no vetting.
  - Also accepted silently or with a warning: `-microarch:X`, `-use-separate-modules`, `-thread-count:N`, `-ignore-unused-defineables`.
- **No debug information.** There is no DWARF, so debuggers show no source lines or variables. The native backend emits compact unwind information only, so backtraces still work.
- **Generated code has one quality level.** The native backend runs a block-local cleanup and assigns registers, but does not inline, has no global optimizations and no optimizing mode. On the 12 benchmark programs of the M6.5 report, measured at M7.5, it runs 0.23–0.93× as long as official `-o:none` code, but official `-o:minimal` is faster on the map-heavy one (RS1, 1.17×), and it executes more instructions than `-o:minimal` code on four of the twelve (1.08–1.82×). At alpha.2, Apple Clang `-O1` was faster on 7 of 9 paired kernels. Vector code is not optimized either: on five SIMD kernels official `-o:speed` and Clang `-O2` are 5–6× faster in total ([docs/SIMD.md](../SIMD.md)). Maps go through the runtime's generic procedures (official specialises them; Vili does not yet, which is planned for M9). Do not use Vili to measure program performance.
- **Deliberate differences where the official compiler has a bug.** Vili follows the C ABI where the official `dev-2026-12` compiler deviates from it. Examples: narrow unsigned results of exported `proc "c"` procedures are zero-extended, and small aggregates are passed to C in 8-byte stack slots. Details: `docs/ABI.md` in the repository. See also the section on official-compiler defects above.
- **Correction (M7.5):** earlier versions of this file said that a global `any` initializer such as `g: any = 41` holds its value in Vili while official executables crash. That was wrong. alpha.2 and M7 stopped with an internal error on it, and official prints 41. M7.5 implements these initializers; they now match official (test runtime/229).

## Compiler limits

- Code nested more than 100 levels deep is refused with the official compiler's "Code nested too deeply" syntax error, at the same position.
- A single procedure of more than about 128 MiB of machine code is refused with an explicit error. It is never miscompiled.
- Stack frames are limited to 16 MiB. Frames larger than 4 KiB are probed page by page, so a frame that overflows the stack faults on the guard page.
- Types larger than 2 GiB are refused: OIR sizes are 32-bit.
- Record alignment (`#align`) is limited to 4096; upstream has no limit.
- Polymorphic instantiation depth is limited, as it is upstream.
- **Very long chains of dependent declarations crash Vili.** Vili resolves a declaration's dependencies recursively. A chain of about 35,000 or more constants that each depend on the next (`A0 :: A1 + 1`, `A1 :: A2 + 1`, ...), or a similar chain of types, overflows the compiler's stack and aborts with "stack overflow" instead of giving a diagnostic. 25,000 works; official handles 50,000. Found by the M7.5 final audit; no real program is known to come near it.

## Performance claims

The measurements in [COMPATIBILITY.md](COMPATIBILITY.md), [BENCHMARKS.md](../BENCHMARKS.md) and the milestone reports come from one MacBook Air (M2, 8 GB) on the workloads named there. They show what Vili does on those programs. They are not a general statement that Vili is faster than the official compiler: Vili compiles less of the language, generates no debug information and has no optimizing mode.

## Not done yet

There is no incremental compilation and no parallel compilation. Both are on the roadmap for later milestones. M7 records the files that compile-time directives read (`-export-dependencies`), for future incremental compilation.
