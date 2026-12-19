# Changelog

All notable changes to Vili. Versions follow [Semantic Versioning](https://semver.org); while
Vili is `0.x`, any release may change behaviour. Each release links to the milestone reports
that hold the measurements and the evidence.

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
