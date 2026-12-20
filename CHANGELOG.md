# Changelog

All notable changes to Vili. Versions follow [Semantic Versioning](https://semver.org); while
Vili is `0.x`, any release may change behaviour. Each release links to the milestone reports
that hold the measurements and the evidence.

## Unreleased (M7) — draft

**Not released.** This section is a draft for the next release: it has no version number or
date, and its contents may change before a release. Milestone M7 (real-world Odin
compatibility). Evidence: [m7/report/WORKLOG.md](m7/report/WORKLOG.md),
[m7/report/M7-AUDIT.md](m7/report/M7-AUDIT.md), [m7/results/](m7/results).

### Real-world projects

- ols builds unmodified, passes 1081 of 1081 of its tests under `vili test` (official: 1081
  of 1081; Vili's runner is weaker) and gave LSP responses identical to official's build in
  3 of 3 scripted sessions.
- odin-http's `examples/minimal` builds unmodified and gave responses identical to
  official's build in an HTTP probe that includes 50 concurrent requests.
- markdown-preview's six test packages (281 tests) pass with both compilers; its app needs
  Objective-C and is not built.
- karl2d still does not build: `matrix`, then Objective-C on macOS.

### Language

- `[dynamic; N]T` fixed-capacity dynamic arrays.
- Dynamic array and map literals (`#+feature dynamic-literals`, `-dynamic-literals`).
- Atomics: loads, stores, exchange, compare-exchange, read-modify-write operations and
  fences with every Odin ordering, on 1- to 8-byte types, as ARMv8.1 LSE instructions;
  `cpu_relax`. 16-byte atomics are refused.
- `bit_field` types, including `using` bit_fields in structs.
- `#align` up to 4096; `#min_field_align` and `#max_field_align`.
- `#soa[N]T`, `#soa[]T` and `#soa[dynamic]T` with upstream's layout, `soa_zip`/`soa_unzip`
  and the runtime's `*_soa` procedures. `#soa` pointers, `for &v in` over `#soa`,
  `#soa[dynamic; N]T`, `#soa_split` and `#soa` literals are refused.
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
  `simd_shuffle`, `swizzle`, `prefetch_*`, `likely`/`unlikely`, `type_has_field`,
  `type_field_type`, `type_merge`, `type_base_type`, `offset_of_by_string`, `c_va_list`
  with `c_va_end`, `c_va_copy` and scalar `c_va_arg`.

### Standard library

- Whole-package checks of 202 of the 272 `core` directories pass with both compilers (74
  at the start of M7), including `sync`, `thread`, `net`, `nbio`, `time`, `encoding/json`,
  `encoding/cbor` and 47 of the 65 `crypto` directories. 55 still stop at a named
  unsupported feature, mostly SIMD and Objective-C. The survey found no wrong rejections.

### Fixed

- Silent miscompilations: `abs` of `-0.0` and negative NaN kept the sign (since M4); `""`
  constants had a non-nil data pointer, which made ols abort when freeing one (since M4);
  a named argument for a variadic parameter was taken as one element; constant
  `count_*` of `u128` values above `max(i128)` folded to 0 (since M5); `~` on a boolean
  differed from official at run time; found by the final audit, `soa_zip` with named
  arguments out of field order; and, found by the final sweep of upstream tests,
  `string16("...")` conversions and constant `string16` lengths used UTF-8, and after a
  `return` inside a nested block the rest of the procedure used the caller's `context`
  (deferred statements now also see the context of their `defer`, as upstream).
- Wrong rejections found by the final sweep: a struct value broadcast to a nested array
  (a regression introduced earlier in M7), and two `#+private file` files declaring the
  same name.
- An internal error on `for e in E` over an empty enum; a compile failure on
  `alloca(0, N)` in native fast mode.
- Wrong rejections fixed, among others: indexing through `^string`, `~` on bit_sets,
  untyped shift amounts, compound-literal arguments in procedure-group calls, local types
  used before their declaration (upstream issues 7430 and 7502), `'\uD800'`.
- Missing diagnostics added: a variable index into a constant, enumerated array literals
  without `#partial`, `offset_of` typed as `uintptr`, constant `cstring` to pointer casts,
  misaligned atomics through `transmute`, foreign declarations of one symbol with
  dissimilar signatures.
- `vili run -out:name` with a bare file name looked the program up on `PATH`.

### Verification and documentation

- `difftest m7fuzz`: structure-aware differential fuzzing with official as the oracle.
- `scripts/`: fetch and verify the official compiler and the project corpus; `verify.sh
  quick|full`; standard-library smoke check; project checks. See
  [VERIFYING.md](VERIFYING.md).
- CI: `differential` and `release` jobs, and a weekly full profile. They had not yet run
  on GitHub at the end of M7.
- [docs/INVARIANTS.md](docs/INVARIANTS.md), [docs/DECISIONS.md](docs/DECISIONS.md),
  [REVIEW-GUIDE.md](REVIEW-GUIDE.md); a maintainability review
  ([m7/report/MAINTAINABILITY-REVIEW.md](m7/report/MAINTAINABILITY-REVIEW.md)); ten
  documentation statements corrected to match the code.

### Performance

In these measurements, compiler instructions are 1.006–1.012× alpha.2's and
generated-code instructions 0.999–1.001×, on the 12 M6.5 workloads. Generated-code wall
time was not re-measured. Vili built ols in 445 ms against 1645 ms for official `-o:none`
(134 against 664 MiB peak). See [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

### Known limitations

Deferred: Objective-C, comprehensive SIMD (38 `simd_*` intrinsics), matrices,
`-build-mode:static` and `shared`, inline assembly and `syscall`, specialised map lowering.
Open audit items and official-compiler defects that Vili does not reproduce are listed in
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
