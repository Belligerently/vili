# Review guide for compiler developers

This guide is for experienced compiler developers who want to review or reproduce Vili, an independent Odin compiler written in Rust. It covers four things:

- where the code is;
- which parts carry the most risk;
- what correctness currently rests on;
- where an outside review would help most.

Vili is developed with substantial AI assistance (see [README.md](README.md#development-with-ai-assistance)). All reviews so far have been time-limited audits run by the same AI; **no independent human review has taken place.** Findings, disagreement and reproduction reports are welcome as GitHub issues.

## Reproducing the results

[VERIFYING.md](VERIFYING.md) goes from a fresh clone to the full verification profile. You need an Apple Silicon Mac; the commands are:

```bash
cargo build --release --locked
scripts/fetch-official.sh          # official Odin dev-2026-12, verified by SHA-256
scripts/verify.sh quick            # tests, corpus vs official, stdlib smoke
scripts/verify.sh full             # plus random generators and fuzzing
```

## Where the code is

| Directory | Lines (M7.5) | What it does |
|---|---|---|
| `crates/vili/src/` (top level) | 12,700 | driver, lexer, parser, AST, package loader, ABI classification (`abi.rs`), lowering entry (`lower.rs`) |
| `crates/vili/src/check/` | 18,400 | name resolution, constant evaluation, type checking, polymorphism, builtins and intrinsics |
| `crates/vili/src/lower/` | 7,600 | checked AST to OIR: calls, statements, maps, SIMD and the AArch64 crypto intrinsics, `bit_field`, `#soa`, wide bit_sets, type info |
| `crates/vili/src/types/` | 2,700 | interned types, layout (size, alignment, offsets) |
| `crates/oir/src/` | 4,500 | the backend-neutral IR: definitions, verifier, block-local cleanup pass (`opt.rs`), reference interpreter |
| `crates/codegen_native/src/` | 5,200 | Vili's own AArch64 backend: instruction selection, register allocation and frames (`func.rs`), encoder (`enc.rs`), Mach-O writer |
| `crates/codegen_cranelift/src/` | 790 | Cranelift backend, kept for comparison |
| `crates/difftest/src/` | 7,800 | differential-testing harness and random program generators |
| `tests/odin/` | 743 tests | the regression corpus, compared with the official compiler |

Design documents:

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): the pipeline;
- [docs/DECISIONS.md](docs/DECISIONS.md): why it is built this way;
- [docs/INVARIANTS.md](docs/INVARIANTS.md): what each stage guarantees, and how;
- [docs/NATIVE-BACKEND.md](docs/NATIVE-BACKEND.md) and [docs/ABI.md](docs/ABI.md): code generation and calling conventions;
- [docs/SIMD.md](docs/SIMD.md): the SIMD support matrix and how vectors are lowered.

## High-risk components

These are ordered by how much damage a bug would do and how weakly it is checked:

1. **Native register allocation and frames** (`crates/codegen_native/src/func.rs`, about 3,500 lines in one file).
   - The allocator is single-pass and greedy, with eviction, register hints and local "homes". M6 added sharing of homes between locals.
   - The M6 and M6.5 audit miscompilations both came from here.
   - The only checks are executions: the corpus, `difftest oir`/`oirmem`, and the corpus re-run with home sharing forced everywhere.
2. **C ABI classification** (`crates/vili/src/abi.rs`) and its mirror in the backend's argument assignment.
   - The two placement algorithms are written twice (`abi.rs` and `func.rs`), and only tests tie them together.
   - They are covered by `difftest abi` (random C↔Odin signatures, checked against clang).
3. **Lowering** (`crates/vili/src/lower.rs` and `lower/`).
   - Lowering relies on facts the checker records in side tables; a missing fact becomes an `[internal-error]`, not wrong code.
   - Wrong code would come from a fact that is present but wrong.
   - M7 added several value representations here:
     - big-endian enums and bit_sets, which are native in registers and byte-swapped in memory;
     - `bit_field` access and `#soa` columns;
     - over-aligned frames.
   - M7.5 added SIMD lowering (`lower/simd.rs`, `lower/crypto.rs`), wide bit_sets and
     `#soa` pointers. It also changed the order of evaluation in every assignment
     (`lower/stmt.rs`, `Lower::hold_place`): targets' addresses first, as upstream. Vili
     had evaluated values first since M3, a silent miscompilation found only by upstream's
     compress tests.
4. **The OIR cleanup pass** (`crates/oir/src/opt.rs`, M6). Its output is re-verified in debug builds and with `VILI_VERIFY_OPT=1`, but not by default in release builds.
5. **Untyped constants and conversions** (`crates/vili/src/check/convert.rs`, `expr.rs`). These have many special cases copied from upstream behaviour, including several upstream defects that Vili deliberately does not reproduce.

## Current correctness assumptions

M7 listed 13 invariants that were assumed and not checked by code. M7.5 added a check for
six of them, partly checked one, and left six unchanged with a reason
([docs/INVARIANTS.md](docs/INVARIANTS.md) §9). Still assumed:

- Destination-written-last and narrow upper bits in the native backend have no assertion;
  only execution covers them.
- Atomic address alignment is not checked in compiled code (the interpreter checks it).
- `alloca` and large frames have no stack probe.
- Checker facts used by lowering are not validated: a missing fact is an `[internal-error]`;
  a fact that is present but wrong would be wrong code.
- The ABI placement check ties `abi.rs` to the native backend only, not to Cranelift.

## Known weaknesses

- **Compatibility gaps.** Vili implements a subset of Odin; see [docs/release/KNOWN-LIMITATIONS.md](docs/release/KNOWN-LIMITATIONS.md). Unsupported features are refused with `[unsupported]`, never compiled on a best-effort basis.
- **One oracle.** Every differential check uses the official compiler `dev-2026-12`. Where it is wrong, so is a matching Vili. M7 found several official defects and recorded them in the known-limitations document.
- **Maintainability.** The M7 maintainability review is in [m7/report/MAINTAINABILITY-REVIEW.md](m7/report/MAINTAINABILITY-REVIEW.md). It found duplicated rules (complex-number runtime names, memory-order tables, `Place` kinds) and very large files (`lower.rs`, `func.rs`, `check/intrinsics.rs`). M7.5 resolved the duplicated rules and recorded a status for each finding ([m7.5/report/MAINTAINABILITY-RESOLUTION.md](m7.5/report/MAINTAINABILITY-RESOLUTION.md)); the large files remain.
- **Testing limits.** Debug information is not verified. Multi-threaded behaviour is exercised only lightly (odin-http). Comparisons cover output and exit status, not memory contents.
- **SIMD coverage (M7.5).** The intrinsics are tested by hand-written programs compared with official, and by the `m75types` snippets of `difftest m7fuzz`. The random C ABI generator (`difftest abi`) has no `#simd` types, and the random encoder check (`difftest enc`) does not cover the NEON encoders: they have a unit test against Apple Clang's encodings instead (`enc::tests::vectors`). The final audit's edge-lane probes found a NaN miscompile in float reductions that these tests had missed.

## Previously discovered miscompilations

All of these were fixed, each with a regression test. Most were found by differential testing or by the random generators; one was found by a real-world project. The record of each is in the report named.

| Milestone | Defect | Found by | Record |
|---|---|---|---|
| M3B | Darwin alignment-16 aggregate pairs passed in the wrong registers | ABI corpus | `m3/report/M3-report.md` |
| M3B | Native float store clobbered its base register (latent since M2) | `difftest layout` | same |
| M3B | Native register hint given to a value defined by a multi-result call | `difftest oirmem` (19/200 failing) | same |
| M3B | Types too large for 32-bit OIR sizes silently truncated | robustness probes | same |
| M5.5 | `@(disabled=true)` ignored: disabled procedures ran | real-world evaluation (upstream tests) | `m5.5/report/M5.5-COMPLETE-REPORT.md` |
| M6 | Cold-call rule treated every call in a block ending in `unreachable` as non-returning | final audit | `m6/report/M6-AUDIT.md` |
| M6.5 | Home-sharing interference walk missed a read of a local's old value | final audit | `m6.5/report/M6.5-AUDIT.md` |
| M7 | Empty string constants had a non-nil data pointer; `delete` then aborted (since M4) | ols | `m7/report/WORKLOG.md` |
| M7 | `abs` of `-0.0` and of a negative NaN kept the sign (since M4) | M7 stdlib work | same |
| M7 | Constant `count_ones`/`count_*_zeros` of `u128` constants above `max(i128)` folded to 0 (since M5) | tracing a maintainability finding | same |
| M7 | `soa_zip` with named arguments in another order than the hint's fields put columns under the wrong fields | final audit | `m7/report/M7-AUDIT.md` |
| M7 | A named argument for a variadic parameter was taken as one element (before M7) | ols | `m7/report/WORKLOG.md` |
| M7 | `~` on a boolean lowered as `!` (since M5.5) | comparing array arithmetic | same |
| M7 | `string16("...")` and constant `string16` lengths used UTF-8 (before M7) | upstream `tests/core/strings`, final sweep | `m7/report/M7-report.md` §7 |
| M7 | After a `return` in a nested block, later code used the caller's `context`; deferred statements used the exit-time context (before M7) | upstream `tests/core/net`, final sweep | same |
| M7.5 | `@(init)` procedures declared `@(private="file")` in library packages never ran (progressive JPEG decoding was wrong) | upstream `tests/core/image` | `m7.5/report/WORKLOG.md` |
| M7.5 | Assignments evaluated the value before the target's address, so `a[next()] = next()` differed (since M3) | upstream `tests/core/compress`, once two missing intrinsics were added | same |
| M7.5 | Four in M7's `#soa` lowering (never released): `&s[i][j]` and `for &v in s[i]` wrote to a copy; `for v in s[i]` read a snapshot; gathered elements left padding uninitialized | upstream `tests/core/runtime` | same |
| M7.5 | Float `simd_reduce_min`/`max` mishandled NaN lanes and signed zeros (since alpha.2) | final audit | `m7.5/report/M7.5-AUDIT.md` |

Three of these came from the 30-minute audits rather than the automated suites. Two were in control-flow-sensitive register allocation, and one was in a rarely used builtin whose hint was checked loosely. Both areas are poorly reached by the generators. Most of M7's came from earlier milestones and were found only when real code or upstream tests reached them. The last two (`string16`, `context` after an early return) turned up after the audit, in the sweep of upstream test packages. The lesson: the upstream test packages and real projects reach code paths that neither the corpus nor the generators reach. M7.5's confirm it: six of its seven were found by upstream test packages, and the evaluation-order defect had survived every generator since M3 because no generated assignment has side effects on both sides. The seventh, in float reductions, came from the audit's edge-case probes (NaN in each lane position), which no test had tried.

## Where independent review would help most

1. **`func.rs` register allocation.** Look at home sharing, eviction and the cold-call rule, and check whether liveness is computed soundly across every block shape the lowering can produce.
2. **ABI conformance beyond the generator's space.**
   - Unusual aggregates: HFAs of nested arrays, `#packed` records, alignment-16 records.
   - Mixed `"c"`/Odin calls through procedure values.
3. **`oir::opt`.** Its block-local rewrites, and whether re-verifying its output should be made mandatory.
4. **Untyped constant semantics** (`check/convert.rs`, `check/expr.rs`) against the Odin specification rather than against the official compiler's behaviour.
5. **The test harness itself** (`crates/difftest`):
   - Do the generators reach the interesting cases?
   - Does the corpus comparison miss differences? For example, it compares the first diagnostic only.
