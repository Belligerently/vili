# Known limitations of Vili 0.1.0-alpha.2

Vili is alpha software. It implements a subset of the Odin language. Its reference is one pinned official release, Odin `dev-2026-12` (commit `709b1cf`). This file lists what is missing or different. [COMPATIBILITY.md](COMPATIBILITY.md) gives the measured results.

**The rule Vili follows:** a construct it does not implement is refused with an `[unsupported]` diagnostic that names the feature. It is never compiled on a best-effort basis. A program that Vili builds is meant to behave exactly as the official compiler's `-o:none` build does. Any difference is a bug; please report it (see [SECURITY.md](../../SECURITY.md) and [CONTRIBUTING.md](../../CONTRIBUTING.md)).

## Platform

- **arm64 macOS only.** Only `-target:darwin_arm64`, and only `-build-mode:exe`. No libraries, objects, assembly output, WebAssembly or cross-compilation.
- **Linking needs Apple's Command Line Tools** (`clang`, Apple `ld`). Vili generates machine code itself, and the release binary contains no LLVM or Cranelift code generator.
- **Programs Vili builds require the macOS version they were built on, or later.** The official compiler behaves the same way: neither passes a minimum version to the linker by default. `vili` itself runs on macOS 11 or later.
- **`@(extra_linker_flags=...)` on `foreign import` is passed to the linker,** before the library, as upstream does. Vili runs the linker without a shell, so the value is split at whitespace, and a value containing quotes, backslashes, `$` or backquotes is refused with an `[unsupported]` diagnostic.
- **The `vendor:` collection is not included** in the release archive. To try `vendor:` packages, set `ODIN_ROOT` to a full Odin `dev-2026-12` tree. Most of them need features from the next section.

## Language and library features not supported yet

Each of these is refused with an `[unsupported]` diagnostic.

| Area | Not supported |
|---|---|
| Concurrency | Atomic intrinsics (`atomic_load_explicit`, `atomic_thread_fence`, ...). This blocks `core:sync`, `core:thread`, all of `core:crypto` and `core:mem/virtual`. |
| Types | `[dynamic; N]T` fixed-capacity dynamic arrays (used by `core:nbio`, and so by most network code); `bit_field`; `#soa` and `#soa_split`; matrices; complex and quaternion arithmetic beyond conversions; `f16` arithmetic in some intrinsics; enums and bit_sets with endian-specific base types; operations on bit_sets wider than 64 bits; `#align` above 16; 128-bit endian-specific shifts; some 128-bit conversions; maps with some key types. |
| SIMD | Most SIMD intrinsics (`simd_shuffle`, `swizzle`, saturating operations); element-wise array arithmetic; element-wise casts between array types; `#simd` parameters of `"c"` procedures; NEON LLVM intrinsics. |
| Procedures | Procedures as constant polymorphic parameters (`$f: proc(...)`); constant compound literals containing procedure values or union conversions; `#must_tail`; inline `asm`; some calling conventions; polymorphic `deferred_*` procedures; some procedure aliases. |
| Declarations | Local types used before their declaration in the same block; `#load`, `#load_directory`, `#exists` and `#location`; iterating over the values of a type (`for x in E`); multiple constant declarations of types or procedures; foreign variables; compound literals of dynamic arrays and maps (`#+feature dynamic-literals`). |
| Interop | Objective-C (`objc_*` attributes, `objc_object`); C `va_list` (`c_va_list`); `intrinsics.read_cycle_counter` (the `core:time` tick counter); `alloca`; `syscall`. |
| Build | `-all-packages`; several packages on one command line; `-workspace`, `-overlay`, `-path-prefix-map`, `-integer-division-by-zero:*`, `-lifetime-markers`, `-ignore-warnings`. These are refused as unknown options. `-collection`, `-define`, `-disable-assert` and `-no-entry-point` are supported. |

The standard-library survey ([m5.5/report/STDLIB-SURVEY.md](../../m5.5/report/STDLIB-SURVEY.md) in the repository) lists, for each `core` package, the first unsupported feature that a whole-package check reaches. Programs often build even when a package they import contains such a feature: Vili, like the official compiler, compiles only the declarations a program reaches.

## Valid programs Vili rejects

The real-world evaluation ([m5.5/report/REALWORLD.md](../../m5.5/report/REALWORLD.md) in the repository) found valid programs that Vili still rejects with an ordinary error rather than an `[unsupported]` diagnostic. Each is a rejection; none produces wrong code. All come from upstream's `tests/issues`:

- comparing two constant compound literals (`A{0 = 0, 1 = 1} == {1 = 1, 0 = 0}`);
- a type switch on a `Type_Info` variant through the deprecated by-value shim (`case runtime.Type_Info_Struct:` on a variant that is now a pointer; `case ^runtime.Type_Info_Struct:` works);
- a local type used before its declaration in the same block (also listed above; two upstream tests);
- a local constant compound literal, built from the enclosing procedure's constant parameters, passed as a constant polymorphic argument (`dims :: Dims{.C = I}; get_dims(dims)`).

The final audit found three more, not from `tests/issues`:
- a multi-value call inside an array literal (`[5]int{0, 1, three()}`);
- a constant converted to a union with several array variants it fits (the official compiler picks the closest; Vili reports an ambiguity);
- the surrogate rune literal `'\uD800'`.

The final hardening pass fixed the other nine reported here before: `using` fields named in struct literals, `$T` in default parameter values, multi-value calls filling struct literal fields, cycles through procedure bodies, implicit selectors with polymorphic records, untyped constants to complex and quaternion types, constant broadcast to enumerated arrays of `distinct` types, `foreign` blocks naming a library declared in a later `when`, and `using` subtypes matched by `^$T` patterns.

## Differences in behaviour

- **One error per run.** Vili stops at the first error. The official compiler reports up to 36. Error positions and categories aim to match the official compiler; the wording may differ.
- **Some invalid programs are accepted.** These are missing diagnostics, not miscompilations. Vili accepts some programs that the official compiler rejects, for example:
  - indexing a constant array with a non-constant index;
  - an enumerated array literal with `field = value` elements that leaves cases out, without `#partial`;
  - a polymorphic default value that mixes `$T` with an untyped constant (`x: T = T(7) / 2`);
  - a source file without the `.odin` extension given as the input.

  The final hardening pass added the missing diagnostics for duplicate `switch` cases, missing `return`s after `or_break`/`or_else`, one-variant `#no_nil` unions, cyclic global `when`s, the official nesting limit, and array literals with too few values.

  The programs Vili builds from such sources still behave as written.
- **`vili test` is a simple runner, not upstream's `core:testing` runner.** It runs each `@(test)` procedure in turn, on one thread. It counts errors logged through `context.logger`, runs cleanups, and exits with status 1 if any test failed. Differences from upstream's runner:
  - no parallel threads;
  - no per-test memory tracking or timeouts;
  - no `ODIN_TEST_*` options;
  - a different output format;
  - a test that panics or calls `fail_now` ends the whole run instead of only that test.

  As under `odin test`, `ODIN_TEST` is `true`, and the runtime starts up as usual (`@(init)` procedures, global initializers, `os.args`) before the tests run.
- **Options accepted with no effect.**
  - `-o:speed`, `-o:size`, `-debug`: Vili has one code quality level (a block-local cleanup and register allocation, always on; see below) and generates no debug information. It warns.
  - `-vet*`, `-strict-style`: no vetting.
  - Also accepted silently or with a warning: `-microarch:X`, `-use-separate-modules`, `-thread-count:N`, `-ignore-unused-defineables`.
- **No debug information.** There is no DWARF, so debuggers show no source lines or variables. The native backend emits compact unwind information only, so backtraces still work.
- **Generated code has one quality level.** The native backend runs a block-local cleanup and assigns registers, but does not inline, has no global optimizations and no optimizing mode. On the 12 benchmark programs of the M6.5 report it ran 0.23–0.93× as long as official `-o:none` code, but official `-o:minimal` was faster on the map-heavy one, and Apple Clang `-O1` on 7 of 9 paired kernels. Maps go through the runtime's generic procedures (official specialises them). Do not use Vili to measure program performance.
- **Deliberate differences where the official compiler has a bug.** Vili follows the C ABI where the official `dev-2026-12` compiler deviates from it. Examples: narrow unsigned results of exported `proc "c"` procedures are zero-extended, and small aggregates are passed to C in 8-byte stack slots. Details: `docs/ABI.md` in the repository.
- **Global `any` initializers.** `g: any = 41` at package level holds its value in Vili. The official `dev-2026-12` executables crash on this.

## Compiler limits

- Code nested more than 100 levels deep is refused with the official compiler's "Code nested too deeply" syntax error, at the same position.
- A single procedure of more than about 128 MiB of machine code is refused with an explicit error. (Since alpha.2, conditional branches out of their ±1 MiB range are relaxed; before, the limit was about 1 MiB.) It is never miscompiled.
- Stack frames are limited to 16 MiB. Since alpha.2, frames larger than 4 KiB are probed page by page, so a frame that overflows the stack faults on the guard page.
- Types larger than 2 GiB are refused: OIR sizes are 32-bit.
- Polymorphic instantiation depth is limited, as it is upstream.

## Performance claims

The measurements in [COMPATIBILITY.md](COMPATIBILITY.md), [BENCHMARKS.md](../BENCHMARKS.md) and the milestone reports come from one MacBook Air (M2, 8 GB) on the workloads named there. They show what Vili does on those programs. They are not a general statement that Vili is faster than the official compiler: Vili compiles less of the language, generates no debug information and has no optimizing mode.

## Not done yet

There is no incremental compilation and no parallel compilation. Both are on the roadmap for later milestones.
