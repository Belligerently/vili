# Changelog

All notable changes to Vili. Versions follow [Semantic Versioning](https://semver.org); while
Vili is `0.x`, any release may change behaviour. Each release links to the milestone reports
that hold the measurements and the evidence.

## 0.1.0-alpha.3 — 2026-12-20

The first release since alpha.2. It contains two milestones: M7 (real-world Odin
compatibility) and M7.5 (compatibility hardening, SIMD and engineering assurance).
Evidence: [m7/report/](m7/report), [m7/results/](m7/results),
[m7.5/report/](m7.5/report) and [m7.5/results/](m7.5/results).

### Real-world projects

- ols builds unmodified and passes 1081 of 1081 of its tests under `vili test`, with leak
  and bad-free checking enforced (`ODIN_TEST_FAIL_ON_BAD_MEMORY`; official: 1081 of 1081).
  Its LSP responses were identical to official's build in 3 of 3 scripted sessions.
- odin-http: `examples/minimal`, `complete`, `readme` and `routing` build unmodified and
  give responses identical to official's builds (HTTP probes with concurrent requests).
- markdown-preview's six test packages (281 tests) pass with both compilers; its app needs
  Objective-C and is not built.
- karl2d still does not build: `matrix`, then Objective-C on macOS.

### SIMD (M7.5)

- All 71 of upstream's `simd_*` intrinsics, with NEON instructions on the native backend
  for 16-byte vectors (saturating arithmetic, per-lane shifts, lane insert and broadcast,
  whole-register copies) and upstream's out-of-range rules. Support matrix:
  [docs/SIMD.md](docs/SIMD.md).
- `#simd` parameters and results of `"c"` procedures, following AAPCS64 and checked against
  Apple Clang, including homogeneous short-vector aggregates and callbacks from C.
- The AArch64 LLVM intrinsics that `core:simd/arm`, `core:hash` and `core:crypto` bind to
  (CRC32, `pmull64`, dot products, SHA-1/256/512, AES), expanded inline.
- `#simd` element types and lengths that upstream refuses are now refused.
- Not supported: `simd_*` intrinsics that compute on `f16` lanes. Some operations are
  lowered lane by lane: correct, but slower than one NEON instruction.

### Language

- (M7.5) `#soa` pointers (`&s[i]`, `#soa ^T`), `for &v in` over `#soa` arrays,
  `#soa[dynamic; N]T`, and `#soa` array literals with positional elements.
- (M7.5) bit_sets wider than 64 bits with an array underlying type (`bit_set[E; [4]u64]`).
- (M7.5) Global and static `any` variables with constant initializers; constant slices as
  global initializers; constant aggregates as constant polymorphic arguments; comparison
  of constant compound literals; `#hash` of any constant string; static locals initialized
  from constants.
- (M7.5) `intrinsics.type_enum_is_contiguous`, `type_core_type` (reached by
  `core:math/rand`) and `type_elem_type`; `fused_mul_add`, and `sqrt` of `#simd` vectors
  (reached by `core:simd`).
- (M7.5) A constant parameter whose type uses a name bound by an earlier parameter
  (`box: Box($T), $f: proc(^T)`, `$N: T`).
- `[dynamic; N]T` fixed-capacity dynamic arrays.
- Dynamic array and map literals (`#+feature dynamic-literals`, `-dynamic-literals`).
- Atomics: loads, stores, exchange, compare-exchange, read-modify-write operations and
  fences with every Odin ordering, on 1- to 8-byte types, as ARMv8.1 LSE instructions;
  `cpu_relax`. 16-byte atomics are refused.
- `bit_field` types, including `using` bit_fields in structs.
- `#align` up to 4096; `#min_field_align` and `#max_field_align`.
- `#soa[N]T`, `#soa[]T` and `#soa[dynamic]T` with upstream's layout, `soa_zip`/`soa_unzip`
  and the runtime's `*_soa` procedures. `#soa_split` and literals of `#soa` slices and
  dynamic arrays are refused.
- Array programming on fixed arrays, enumerated arrays and `#simd` vectors.
- Enums and bit_sets with endian-specific base types.
- `#load`, `#load_directory`, `#exists`, `#load_hash`, `#hash`, `#location`, with
  upstream's path rules; `-export-dependencies` records the files they read.
- Map keys of comparable struct, union and array types.
- `for x in Enum_Type`; enum ranges in `case`; enum arithmetic.
- `auto_cast`; `x->f(..)` selector calls; `**x`/`expand_values`; foreign variables;
  order-independent constants in blocks and `when` branches; procedure-type
  specializations; `#simd[$N]$E` patterns; `or_else` with several values or a diverging
  default; two-value `&m[k]` and `&u.(T)`.
- Complex and quaternion arithmetic, `conj`, `abs`; run-time `f16` arithmetic.
- Intrinsics: `alloca` (native backend), `read_cycle_counter` and its frequency,
  `swizzle`, `prefetch_*`, `likely`/`unlikely`, `type_has_field`, `type_field_type`,
  `type_merge`, `type_base_type`, `offset_of_by_string`, `c_va_list` with `c_va_end`,
  `c_va_copy` and scalar `c_va_arg`.

### `vili test` (M7.5)

- Each test runs in its own process: a panic, failed assertion or signal fails that test
  and the run continues; `testing.expect_assert` and `expect_signal` work.
- Upstream's tracking allocator per test: leaks and bad frees are reported, and fail the
  test with `ODIN_TEST_FAIL_ON_BAD_MEMORY`; `testing.expect_leaks` works.
- `ODIN_TEST_RANDOM_SEED`, `ODIN_TEST_NAMES`, `ODIN_TEST_LOG_LEVEL`, expected failures;
  tests declared inside `when` blocks are found.
- Still different from upstream's runner: no thread pool, no timeouts, other output
  options ignored ([docs/release/KNOWN-LIMITATIONS.md](docs/release/KNOWN-LIMITATIONS.md)).

### Standard library

- Whole-package checks of 235 of the 272 `core` directories pass with both compilers (202
  at the end of M7, 74 at its start), including all 65 `crypto` directories and
  `core:simd`. 23 stop at a named unsupported feature (matrices, Objective-C, system calls,
  `f16` arithmetic and a few others); the other 14 fail with the official compiler too.
  The survey found no wrong rejections (`m7.5/results/stdlib/survey-final.tsv`).

### Fixed

- (M7.5) **Silent miscompilation:** in an assignment, Vili evaluated the right-hand side
  before the target's address (its index expressions, map keys and the pointers it goes
  through); upstream does the reverse. Any assignment whose two sides both have side
  effects, such as `data[i + int(next(g) % n)] = u8(next(g))`, stored a different value or
  to a different place. Present since M3, the first milestone with arrays (checked with
  the stored M3, M4 and M5 builds); found when upstream's `tests/core/compress` first
  built (its LZ4, LZMA and PPMd tests failed). Every assignment form now follows
  upstream's order (`=`, `op=`, several targets).
- (M7.5) **Silent miscompilation:** `@(init)` procedures declared `@(private="file")` in a
  library package never ran. `core:image/jpeg` has one, and progressive JPEG decoding was
  wrong without it.
- (M7.5) Four silent miscompilations in M7's `#soa` lowering, which had not been released:
  `&s[i][j]` and `for &v in s[i]` (an element of an array type) wrote to a temporary copy;
  `for v in s[i]` read a snapshot instead of each lane as its iteration starts; and a
  gathered element left the padding between fields uninitialized, so comparing it with an
  equal value could give false. Found by running upstream's `tests/core/runtime`.
- (M7.5) **Silent miscompilation:** float `simd_reduce_min` and `simd_reduce_max` returned
  NaN when the first lane was NaN, and did not order -0.0 below +0.0. Upstream skips NaN
  lanes and orders signed zeros (`llvm.vector.reduce.fmin`/`fmax`). Present in alpha.2;
  found by the M7.5 final audit.
- (M7.5) Wrong rejections, most found by running upstream's own tests: comparing a union
  with a converted variant; implicit selectors typed from context; `#hash` of a
  non-literal constant; a name declared later in the scope; static locals with constant
  aggregate initializers; constant aggregate polymorphic arguments; the `Type_Info`
  variant shim; a struct-literal field name form; multi-value calls in array literals.
- (M7.5) An empty slice literal `[]T{}` is nil, as upstream.
- (M7.5) Constants of union types: a variable initialized from `UC : U : 7` stopped Vili
  with an internal error, and `UC :: U(7)` was refused as not constant. Found by the M7.5
  final audit.
- (M7.5) `x in s` on a bit_set that holds bits outside its declared range (possible only
  through `transmute`) now reads the stored bit, as upstream; Vili answered false. Found by
  the M7.5 final audit.
- (M7.5) Missing diagnostics added: use of `@(private)` and `#+private` declarations from
  another package; names promoted twice by `using` fields of one struct; type assertions
  on constants; constant compound literals that store a value in an `any` field.
- (M7.5) `vili test` found no tests declared inside `when` blocks.
- Silent miscompilations (M7): `abs` of `-0.0` and negative NaN kept the sign (since M4);
  `""` constants had a non-nil data pointer, which made ols abort when freeing one (since
  M4); a named argument for a variadic parameter was taken as one element; constant
  `count_*` of `u128` values above `max(i128)` folded to 0 (since M5); `~` on a boolean
  differed from official at run time; `soa_zip` with named arguments out of field order;
  `string16("...")` conversions and constant `string16` lengths used UTF-8; after a
  `return` inside a nested block the rest of the procedure used the caller's `context`.
- Wrong rejections (M7), among others: a struct value broadcast to a nested array, two
  `#+private file` files declaring the same name, indexing through `^string`, `~` on
  bit_sets, untyped shift amounts, compound-literal arguments in procedure-group calls,
  local types used before their declaration (upstream issues 7430 and 7502), `'\uD800'`.
- Missing diagnostics added (M7): a variable index into a constant, enumerated array
  literals without `#partial`, `offset_of` typed as `uintptr`, constant `cstring` to
  pointer casts, misaligned atomics through `transmute`, foreign declarations of one
  symbol with dissimilar signatures.
- An internal error on `for e in E` over an empty enum; a compile failure on
  `alloca(0, N)` in native fast mode; `vili run -out:name` with a bare file name looked the
  program up on `PATH`.

### Verification and documentation

- (M7.5) Of the 13 compiler invariants M7 listed as unchecked, six are now checked and one
  partly, each check with a negative test. The other six are documented with the reason
  they are left as they are ([docs/INVARIANTS.md](docs/INVARIANTS.md) §9). The OIR
  verifier also runs on optimized OIR in debug builds (or with `VILI_VERIFY_OPT=1`).
- (M7.5) A 30-minute internal, AI-assisted final audit, not an independent or human review
  ([m7.5/report/M7.5-AUDIT.md](m7.5/report/M7.5-AUDIT.md)). It found one silent
  miscompilation, one internal error and four other defects, all fixed with tests above;
  six minor items are recorded, five of them in KNOWN-LIMITATIONS.
- (M7.5) The verification was re-run from a clean export of the published files, with
  dependencies from local mirrors ([VERIFYING.md](VERIFYING.md)).
- (M7.5) Of the 17 open findings of the M7 maintainability review, 16 are fixed and one
  partly, each with a recorded status ([m7.5/report/MAINTAINABILITY-RESOLUTION.md](m7.5/report/MAINTAINABILITY-RESOLUTION.md)).
- (M7.5) A codebase census ([docs/CODEBASE-CENSUS.md](docs/CODEBASE-CENSUS.md)): the
  repository's 1.4 million lines (1.3 million at M7) are mostly recorded benchmark data; the compiler is about
  50,000 lines of Rust code (45,000 at M7; tests and comments not counted).
- (M7.5) The real-world sweep of 375 upstream test targets was reviewed for harness errors
  and re-run; the fuzzer covers SIMD, wide bit_sets, `#soa` pointers and constant
  aggregates.
- `difftest m7fuzz`: structure-aware differential fuzzing with official as the oracle.
- `scripts/`: fetch and verify the official compiler and the project corpus; `verify.sh
  quick|full`; standard-library smoke check; project checks. See
  [VERIFYING.md](VERIFYING.md).
- CI: `differential` and `release` jobs, and a weekly full profile.
- [docs/DECISIONS.md](docs/DECISIONS.md), [REVIEW-GUIDE.md](REVIEW-GUIDE.md); the M7
  maintainability review ([m7/report/MAINTAINABILITY-REVIEW.md](m7/report/MAINTAINABILITY-REVIEW.md)).

### Performance

- (M7.5) Measured on 2026-12-20 against M7 and alpha.2 built from their commits
  ([m7.5/report/M7.5-report.md](m7.5/report/M7.5-report.md) §12–14):
  - **Compiler:** on the 12 benchmark programs, M7.5 retires 0.988–1.006× the
    instructions of M7, and its whole-build wall time is 0.994–1.011× M7's. On ols and
    odin-http it retires 1.1% and 0.7% more instructions than M7. ols builds in 357 ms
    with 135 MiB of peak memory (official `-o:none`: 1043 ms and 666 MiB).
  - **Generated code:** 0.988–1.001× M7's instructions; run time 0.23–0.93× official
    `-o:none` and 0.55–1.17× `-o:minimal`. `__text` is 3–17% smaller than M7's, because the
    runtime's `#simd` procedures (`memory_equal`, `memory_compare`, ChaCha8 refill) now use
    vector instructions.
  - **SIMD kernels:** five vector kernels take 0.28–1.48× as long as official `-o:none`
    code; official `-o:speed` and Apple Clang `-O2` are much faster ([docs/SIMD.md](docs/SIMD.md)).
- M7 re-measured instruction counts only: its compiler retired 0.6–1.2% more instructions
  than alpha.2's, and its generated code the same within 0.1%.

### Known limitations

Deferred: Objective-C, matrices, `-build-mode:static` and `shared`, inline assembly and
`syscall`, specialised map lowering, escape analysis. Missing features, missing
diagnostics and official-compiler defects that Vili does not reproduce are listed in
[docs/release/KNOWN-LIMITATIONS.md](docs/release/KNOWN-LIMITATIONS.md).

## 0.1.0-alpha.2 — 2026-12-19

Milestones M6 (native backend optimization) and M6.5 (compile latency and code generation
follow-up). Reports: [m6/report/M6-report.md](m6/report/M6-report.md),
[m6.5/report/M6.5-report.md](m6.5/report/M6.5-report.md).

### Generated code

- A block-local OIR cleanup runs before native code generation: store-to-load forwarding
  on private stack slots, aggregate copy expansion, local forwarding, constant locals,
  constant and address folding, dead-code and dead-write removal (M6).
- Locals that are never live at the same time share a home register or stack slot when a
  function has more locals than home registers (M6.5). This closed most of the gap on the
  matrix-multiplication benchmark.
- Failure paths (failed bounds checks, calls to procedures that never return) are laid out
  after the rest of the function and treated as cold (M6, M6.5).
- Locals that are live across no call may use caller-saved registers; prologue
  zero-initialization only for locals that may be read before they are written; no frame
  space for unused slots; a single `umulh` for 128-bit multiplication (M6).

Measured on the 12 benchmark programs (AC power; `docs/BENCHMARKS.md`): generated code runs
0.23–0.93× as long as official `-o:none` code (alpha.1: 0.30–2.39×; matmul, the slowest at alpha.1
with 2.39×, is now at 0.93×), and `__text` is about 35% smaller than at alpha.1. Part of the
standard-library programs' gain comes from honouring the libraries' own `#no_bounds_check`
(see below), not from code generation; the M6.5 report measures the two separately.

### Compile time

- M6's code generation improvements made compiling slower; M6.5 recovered it. The
  liveness and definite-assignment analyses run in reverse postorder and are skipped where
  a cheap test shows they cannot change the result; the lexer, the type table and the OIR
  builder do less work and allocate less.

The compiler retires 3.7–6.6% fewer instructions than alpha.1 (link excluded) on the
benchmark programs and 5–6% fewer on generated programs of 6k–208k lines; whole builds
take the same wall time as at alpha.1 (M6 had made them up to 8% slower). The code-generation phase
alone still costs more than at alpha.1; the frontend became cheaper by more than that.

### Language and options

- `#no_bounds_check` and `#bounds_check` on procedures and statements, and the
  `-no-bounds-check` option (which also makes `ODIN_NO_BOUNDS_CHECK` true), now take
  effect. In alpha.1 they were accepted and ignored: bounds checks stayed on.
- `#bounds_check`/`#no_bounds_check` in expression position, or on a statement upstream
  does not allow, are now syntax errors at the official compiler's position, instead of
  being accepted.

### Robustness

- Conditional branches out of range are relaxed, so procedures of up to about 128 MiB of
  machine code compile (alpha.1 refused procedures over about 1 MiB).
- Stack frames larger than 4 KiB are probed page by page.
- Calls with stack-argument areas of any size; two-result C calls (128-bit results).

### Fixed

- Two miscompiles found by the final audits before release, each with a regression test;
  no released version contained them: a returning call before a diverging one was treated
  as cold (M6), and home sharing could reuse the home of a local whose old value was still
  to be read (M6.5, under register pressure).
- Under `#no_bounds_check`, a constant out-of-range index into a non-constant array is no
  longer a compile-time error, as upstream (alpha.1 rejected such valid programs).
- The M6 audit's minor findings: scratch buffers kept on branch relaxation, `umulhi 0, x`
  folded, a self-copy check by address instead of by value id; a regression test for the
  address-folding overflow fix.

### Known limitations

Unchanged from alpha.1 except as listed above: see
[docs/release/KNOWN-LIMITATIONS.md](docs/release/KNOWN-LIMITATIONS.md).

## 0.1.0-alpha.1 — 2026-12-16

The first public alpha: milestones M0 to M5.5. A native-only build for Apple Silicon macOS
with the unmodified Odin `dev-2026-12` `base` and `core` libraries. Release notes:
[docs/release/RELEASE-NOTES.md](docs/release/RELEASE-NOTES.md) at
[v0.1.0-alpha.1](https://github.com/Belligerently/vili/blob/v0.1.0-alpha.1/docs/release/RELEASE-NOTES.md);
report: [m5.5/report/M5.5-COMPLETE-REPORT.md](m5.5/report/M5.5-COMPLETE-REPORT.md).
