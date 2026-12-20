# Known limitations of Vili (development state after M7)

Vili is alpha software. It implements a subset of the Odin language. Its reference is one pinned official release, Odin `dev-2026-12` (commit `709b1cf`). This file lists what is missing or different. [COMPATIBILITY.md](COMPATIBILITY.md) gives the measured results.

**This file describes the unreleased state at the end of milestone M7.** The latest release is still 0.1.0-alpha.2; its limitations are listed in this file as tagged at `v0.1.0-alpha.2`. M7 lifted many of them (see [CHANGELOG.md](../../CHANGELOG.md), "Unreleased (M7)").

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
| Matrices | `matrix[R, C]T` and its operations (`core:math/linalg/glsl`, `hlsl`; karl2d). Deferred by M7. |
| SIMD | 38 of upstream's `simd_*` intrinsics: masked, gather and scatter loads and stores; lane rotations and shifts; `interleave`/`deinterleave`; saturating arithmetic; `simd_clamp`; rounding; `to_bits`; the ordered, bisect and pairs reductions; `runtime_swizzle`; and others. Also `#simd` parameters and results of `"c"` procedures and the NEON LLVM intrinsics (`core:simd/arm`, and through it `core:compress/*`, most of `core:crypto`'s hardware paths and `core:archive`). `simd_extract`/`simd_replace` with a non-constant index on a vector whose length is not a power of two. Casts between `#simd` types or from scalars are limited to plain integer, float and boolean elements. Comprehensive SIMD is deferred by M7. |
| Inline assembly and system calls | `asm` templates; `intrinsics.syscall` and `syscall_bsd` (reached by `core:sys/darwin`'s XNU wrappers, and so by whole-package checks of `core:testing`, `core:terminal` and `core:os` in `--check-all` mode). Deferred by M7 with inline assembly. |
| `#soa` | `#soa` pointers (`&s[i]`, `#soa ^T`); `for &v in` over an `#soa` array; `#soa[dynamic; N]T`; `#soa_split`; `#soa` compound literals. The other forms are supported (see COMPATIBILITY.md). |
| Atomics | 16-byte atomics (`u128`, `complex128`), which official accepts on arm64; atomics on enums with a big-endian base. |
| Types | `bit_field` with big-endian fields or backing; `#align` above 4096; bit_sets backed by 128-bit integers, and operations on bit_sets wider than 64 bits beyond copies; some operations on 128-bit endian-specific integers (`&`, `~`, shifts); some 128-bit conversions; `f16` in some intrinsics (`abs`, LLVM `sin`); map keys of some types (for example `cstring`); `type_fixed_capacity_dynamic_array_len_offset`; `intrinsics.type_elem_type`; `type_has_field`/`type_field_type` on arrays, `#simd`, dynamic arrays, maps, complex and quaternion types; `using` fields of some non-struct types (`core:sys/orca`). |
| Array programming | Element types of 128 bits, endian-specific, complex or quaternion, and bit_sets over 64 bits; more than 4096 scalar operations in one expression (a Vili bound). `conj` of an untyped constant and element-wise `conj` on arrays. Assigning through a `swizzle(..)` call. |
| Procedures | Procedures as constant polymorphic parameters (`$f: proc(...)`); constant compound literals containing procedure values or union conversions; `#must_tail`; some calling conventions; polymorphic `deferred_*` procedures; some procedure aliases; bodies of procedures with `#c_vararg` parameters (so `c_va_start`); `c_va_arg` of an aggregate type; structs other than 1-, 2-, 4- or 8-byte `#raw_union`s as `#c_vararg` elements; enums with a big-endian base as parameters or results of `"c"` procedures; two foreign declarations of one symbol that differ as `uintptr` and `rawptr`. |
| Declarations | Multiple constant declarations of types or procedures; non-constant initializers of `static` locals (`core:bufio`); thread-local foreign variables; enum `case` ranges of more than 65536 values and `**x` over arrays of more than 4096 elements (Vili bounds). |
| Compile-time file access | The `system:` collection in paths; `-sandbox-root` (Vili does not confine `#load` and does not pretend to); files that are not regular files (FIFOs, devices) and files over 256 MiB. |
| Build | `-build-mode:` other than `exe`; `-all-packages`; several packages on one command line; `-workspace`, `-overlay`, `-path-prefix-map`, `-integer-division-by-zero:*`, `-lifetime-markers`, `-ignore-warnings`. These are refused. |
| Cranelift (development builds only) | `intrinsics.alloca`. The release build has only the native backend, which supports it. |

The standard-library survey (`m7/results/stdlib/survey-final.tsv` in the repository) lists, for each `core` directory, the first unsupported feature that a whole-package check reaches. Programs often build even when a package they import contains such a feature: Vili, like the official compiler, compiles only the declarations a program reaches.

## Open items from the M7 final audit

The M7 final audit (`m7/report/M7-AUDIT.md`) left two low-severity items open:

- **Missing diagnostic:** indexing a constant `#partial` enumerated array at an element its literal leaves out is accepted. Vili gives the zero value; official reports "Cannot index a constant 'K' with index 0".
- **Gap:** `for &v in` over an `#soa` array, and `#soa` pointers, are refused with `[unsupported]` (listed above).

## Valid programs Vili rejects

These valid programs are rejected with an ordinary error rather than an `[unsupported]` diagnostic. Each is a rejection; none produces wrong code.

From upstream's `tests/issues` (rechecked by hand in M7):
- comparing two constant compound literals (`A{0 = 0, 1 = 1} == {1 = 1, 0 = 0}`, issue 7260);
- a local constant compound literal, built from the enclosing procedure's constant parameters, passed as a constant polymorphic argument (`dims :: Dims{.C = I}; get_dims(dims)`, issue 7566). Vili's constant values have no aggregates;
- a type switch on a `Type_Info` variant through the deprecated by-value shim (`case runtime.Type_Info_Struct:` on a variant that is now a pointer; `case ^runtime.Type_Info_Struct:` works). Upstream accepts it with a warning.

Found by the M5.5 final audit and still open:
- a multi-value call inside an array literal (`[4]int{two(), two()}`); Vili reports "Expected 4 values".

Found by M7's final sweep of upstream test packages (each package checks with official; the first error Vili reports):
- `tests/core/archive/sevenz` and `archive/zip`: comparing a union value with a converted variant (`err == compress.Error(compress.General_Error.Canceled)`);
- `tests/core/compress`: an implicit selector (`.Level_1`) whose type comes from context;
- `tests/core/fmt`: an `#soa` compound literal with positional element values (`#soa[2]P{{1, "a"}, {2, "b"}}`);
- `tests/core/hash`: `#hash` of a constant that is not written as a string literal;
- `tests/core/runtime`: a name used before its declaration later in the procedure;
- `tests/core/text/edit`: a static local with a non-constant initializer;
- `tests/internal`: a bit_set over `[4]u64` (256 bits);
- issues 7188 (a struct-literal field name form), 2039 (a `using` conversion to a pointer argument) and 7700 (a type where Vili expects an expression).

M7 fixed the others listed here at alpha.2: local types used before their declaration in the same block (issues 7430 and 7502), and the surrogate rune literal `'\uD800'` (now U+FFFD, as upstream). A constant converted to a union with several array variants is rejected by both compilers at the same position; only the message differs. The standard-library survey at the end of M7 found no `core` package that Vili rejects with an error while official accepts it; the test packages above use language forms that the packages themselves do not.

## Defects in the official compiler that Vili does not reproduce

Comparing against official `dev-2026-12` during M7 found these defects in the official compiler. None was reported upstream. Since official is the oracle of every differential test, the corpus avoids these cases, and Vili's behaviour in them has no reference to be checked against.

- **`or_else` with several values and a plain call as the default.** With a failing left side (`next(-1) or_else pair()`), official returns the left side's zero values at `-o:none` and prints uninitialized memory at `-o:speed`. Vili returns the default's values, which is what the checker's typing describes.
- **`~` on a boolean.** Official's `~b` is a bitwise not of the whole byte, so `~true` is the byte 254, which is still true; Vili now matches this at run time. A typed constant `~bool(true)` crashes official (an assertion in `llvm_backend_expr.cpp`), and `transmute(u8)(~b)` crashes it too, so Vili's constant folding of `~bool` has no oracle and keeps its earlier result.
- **Constant index into a `#load(.., []T)` constant.** With a multi-byte `T`, official's `W[i]` returns byte `i` of the data, not element `i` (for the bytes `12 34 56 78 ff 01 02 03` and `[]u16`, `W[0]` prints 18 instead of 13330), at `-o:none`, `minimal` and `speed`. Through a variable it gives the right element. Vili gives the element in both forms.
- **Constant struct literal through a `using` bit_field.** A constant literal naming a field of a `using` bit_field field loses it (`A{lo = 3}` prints `lo = 0`). The non-constant form is right. Vili builds these literals at run time and stores the fields as written.
- **Iterating a big-endian bit_set.** `for e in s` over a `bit_set[E; u16be]` does not terminate in the official build (it prints `%!(BAD ENUM VALUE=2048)` until stopped). Vili visits each element once.
- **`count_*` on big-endian integers (inconsistent, but matched).** At run time official counts the stored, byte-swapped bits and reads the result back in that byte order (`count_leading_zeros(u32be(1<<20))` prints 318767104); on a constant it folds by value (11). Vili reproduces both, because both are official behaviour; the runtime's `card` of such a bit_set inherits the same result in both compilers.
- **`c_va_arg` of a struct.** `intrinsics.c_va_arg(&list, P)` for a struct `P` crashes official while compiling (SIGSEGV). Vili refuses it as unsupported.
- **Structs as `#c_vararg` elements.** Official passes each field in its own promoted slot (`printf("%llx", W{1, 2})` prints `1`), which is not the C ABI. Vili refuses such structs instead of copying either behaviour (1-, 2-, 4- and 8-byte `#raw_union`s are passed as one integer, as official does).
- **`soa_zip` with named arguments out of field order.** Official's checker accepts it and its LLVM backend then fails an assertion, so official builds nothing. Vili accepted it and miscompiled it until the M7 audit; it now takes the hint type only when the names come in its field order, so assigning the result to `#soa[]S` is a type error.
- **odin-http shutdown hang.** After a burst of 50 concurrent requests, `examples/minimal` hangs at shutdown (SIGINT) when built by either compiler: threads keep looping on connections in the `Closing` state. It reproduces with official, so it is not counted as a Vili defect; it was not investigated further.

Out-of-range float-to-integer lane casts (`cast(#simd[4]i32)` of `1e10`) are undefined in LLVM: official prints 0 and Vili saturates.

## Differences in behaviour

- **One error per run.** Vili stops at the first error. The official compiler reports up to 36. Error positions and categories aim to match the official compiler; the wording may differ.
- **Some invalid programs are accepted.** These are missing diagnostics, not miscompilations. Vili accepts some programs that the official compiler rejects, for example:
  - indexing a constant `#partial` enumerated array at an element its literal leaves out (M7 audit, above);
  - a polymorphic default value that mixes `$T` with an untyped constant (`x: T = T(7) / 2`);
  - a source file without the `.odin` extension given as the input;
  - writes to `@(rodata)` variables through atomics (Vili does not track `@(rodata)` on variables);
  - use from another package of a declaration that is `@(private)` or in a file tagged `#+private`: Vili does not enforce package privacy across packages (found by M7's final sweep);
  - a call to a procedure with a `deferred_*` attribute inside a ternary expression (upstream test `test_issue_5105_5569`);
  - a field written plainly that is also accessed atomically (upstream test `test_issue_atomic_access`).

  M7 added the missing diagnostics for indexing a constant with a non-constant index, enumerated array literals that leave cases out without `#partial`, `offset_of` as an untyped integer, a constant `cstring` cast to a pointer, and atomic accesses through `transmute` to a misaligned address.

  The programs Vili builds from such sources still behave as written.
- **Atomics.** Vili does not use a variable's own `@(align)` to raise its known alignment for the atomic alignment check, and does not emit upstream's warning when a local's address is taken only by atomics. A weak compare-exchange never fails spuriously, which the semantics allow. The multithreaded tests show what this hardware did in those runs; they do not prove that every weaker ordering is placed correctly.
- **`intrinsics.alloca`** has no stack probe, like official's `-o:none` build. Whether a very large size can step over the guard page was not checked in either compiler.
- **`prefetch_*`, `likely` and `unlikely`** are accepted and checked, but emit no prefetch instruction and no branch hint. Observable behaviour is the same.
- **`vili test` is a simple runner, not upstream's `core:testing` runner.** It runs each `@(test)` procedure in turn, on one thread. It counts errors logged through `context.logger`, runs cleanups, and exits with status 1 if any test failed. Differences from upstream's runner:
  - no parallel threads;
  - no tracking allocator, so `ODIN_TEST_FAIL_ON_BAD_MEMORY` checks nothing;
  - no timeouts and no other `ODIN_TEST_*` options;
  - a different output format;
  - a test that panics or calls `fail_now` ends the whole run instead of only that test;
  - with no tracking allocator, `testing.expect_leaks` reads the heap allocator as a tracking allocator, and upstream `tests/core/mem` crashes at its leak test.

  As under `odin test`, `ODIN_TEST` is `true`, and the runtime starts up as usual (`@(init)` procedures, global initializers, `os.args`) before the tests run. Equal pass counts (for example ols's 1081 tests) therefore rest on weaker checks than official's runner applies.
- **Options accepted with no effect.**
  - `-o:speed`, `-o:size`, `-debug`: Vili has one code quality level (a block-local cleanup and register allocation, always on; see below) and generates no debug information. It warns.
  - `-vet*`, `-strict-style`: no vetting.
  - Also accepted silently or with a warning: `-microarch:X`, `-use-separate-modules`, `-thread-count:N`, `-ignore-unused-defineables`.
- **No debug information.** There is no DWARF, so debuggers show no source lines or variables. The native backend emits compact unwind information only, so backtraces still work.
- **Generated code has one quality level.** The native backend runs a block-local cleanup and assigns registers, but does not inline, has no global optimizations and no optimizing mode. On the 12 benchmark programs of the M6.5 report (alpha.2) it ran 0.23–0.93× as long as official `-o:none` code, but official `-o:minimal` was faster on the map-heavy one, and Apple Clang `-O1` on 7 of 9 paired kernels. M7 did not re-measure wall time; in instructions, M7's generated code is within 0.1% of alpha.2's and executes more instructions than official `-o:minimal` on four of the twelve (1.08–1.82×). Maps go through the runtime's generic procedures (official specialises them; M7 did not implement specialization, which is planned for M9). Do not use Vili to measure program performance.
- **Deliberate differences where the official compiler has a bug.** Vili follows the C ABI where the official `dev-2026-12` compiler deviates from it. Examples: narrow unsigned results of exported `proc "c"` procedures are zero-extended, and small aggregates are passed to C in 8-byte stack slots. Details: `docs/ABI.md` in the repository. See also the section on official-compiler defects above.
- **Global `any` initializers.** `g: any = 41` at package level holds its value in Vili. The official `dev-2026-12` executables crash on this.

## Compiler limits

- Code nested more than 100 levels deep is refused with the official compiler's "Code nested too deeply" syntax error, at the same position.
- A single procedure of more than about 128 MiB of machine code is refused with an explicit error. It is never miscompiled.
- Stack frames are limited to 16 MiB. Frames larger than 4 KiB are probed page by page, so a frame that overflows the stack faults on the guard page.
- Types larger than 2 GiB are refused: OIR sizes are 32-bit.
- Record alignment (`#align`) is limited to 4096; upstream has no limit.
- Polymorphic instantiation depth is limited, as it is upstream.

## Performance claims

The measurements in [COMPATIBILITY.md](COMPATIBILITY.md), [BENCHMARKS.md](../BENCHMARKS.md) and the milestone reports come from one MacBook Air (M2, 8 GB) on the workloads named there. They show what Vili does on those programs. They are not a general statement that Vili is faster than the official compiler: Vili compiles less of the language, generates no debug information and has no optimizing mode.

## Not done yet

There is no incremental compilation and no parallel compilation. Both are on the roadmap for later milestones. M7 records the files that compile-time directives read (`-export-dependencies`), for future incremental compilation.
