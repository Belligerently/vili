# M3A report: frontend foundation and backend efficiency

Date: 2026-12-14. Baseline: `main` at `af4fe1b` (M0–M2 as accepted at Gate B, renamed to Vili).
Scope: behavior-preserving architecture work (M3 brief, Stages A–E). No language features
were added. Nothing has been committed or pushed; recovery points are local tar archives.
The detailed log, with every intermediate measurement, is
[docs/M3A-PROGRESS.md](../../docs/M3A-PROGRESS.md).

Measurement note: the machine was on battery for the whole of M3A. Following the M0/M2
methodology, no wall-clock benchmark was recorded as a result. Every comparison below uses
exact, power-independent counters:
- retired instructions;
- allocation bytes and calls from the counting allocator;
- peak RSS from `/usr/bin/time -l`;
- object and text sizes.

Each comparison ran the frozen M2 binaries (`work/baseline-bin`) and the M3A build in the
same session. Timed reproduction of the M2 benchmarks is still outstanding (§2, §13, §14).

---

## 1. Executive summary

- **Behavior is unchanged where it was meant to be.**
  - `m3/tools/equiv.py` finds 0 differences between the M2 binaries and the M3A build (and a
    no-eviction variant of it, for Stage D) on every input: diagnostics and exit status
    (exact text), verified OIR text, and byte-identical objects from all three backends.
  - The inputs are 86 run programs, 54 reject/unsupported/ABI programs, S3–S5, 3,841
    generated programs, 5,000 fuzz-mutated inputs, and 63 generated OIR workloads.
  - The single intended difference is native Fast-mode code under register pressure, from
    the new eviction (§10). It is isolated by an A/B build and verified differentially.
- **Frontend (lex → verified OIR): 52% fewer instructions** on S3, S4 and S5
  (S5: 1,764M → 844M), with 69% fewer allocation calls (2.24M → 0.69M).
- **Peak memory: `vili check` on S5 went from 142.7 MB to 67.3 MB** (−53%), and
  `vili build --backend native` from 142.8 MB to 69.2 MB (−52%).
- **Native backend:**
  - 2–29% fewer instructions on every one of the 24 workload × size cells. S5: 349M → 253M.
  - 3.8× fewer bytes allocated on S5 (46.9 → 12.3 MB) and 10× fewer calls.
  - Machine code is byte-identical except under register pressure, where eviction cuts
    stack loads and stores by 63% and code size by 20%.
- **Architecture now ready for M3B:**
  - an arena AST with interned identifiers;
  - hash-consed `TypeId`s with nominal named types;
  - recursive-type support and darwin_arm64 layout;
  - a modular checker with compact side tables;
  - flat OIR storage;
  - a per-module native pipeline that streams objects and reuses buffers.
- **Tests and corpus:**
  - Unit and integration tests: 25 → 44.
  - Two new corpus programs (register pressure, large frame).
  - A new always-on relocation invariant in the native backend.
- **Bug found by the differential suites:** an M3A bug (an eviction store between a
  relocation pair) was caught by the corpus before it reached any report, and is now
  guarded by a test and by the invariant.
- **Verification:** `m2/verify.sh` passes 27/27 on the final tree.
- **Timed (AC power, added at the gate, §15):** frontend wall time on S5 119.2 → 48.5 ms
  (2.46× faster); `vili build --backend native` end to end on S5 196.1 → 105.1 ms; native
  codegen 6–25% faster per OIR instruction on the 1M-instruction cells; generated code
  unchanged (same text sizes, runtimes within ±2%).

## 2. Baseline reproduction

- **Correctness.** `m2/verify.sh` was re-run on the unmodified tree at the start
  (`m3/results/baseline-verification.log`): **27/27 steps passed**. Every count matches the
  Gate B record: corpus 138, gen 2,100, abi 400 (with the same 29 official-only failures),
  oir 288,022 instructions, enc per-seed totals, fuzz acceptances and bench-check output.
- **Frozen binaries.** `work/baseline-bin/{vili,difftest}` is the M2 compiler, plus a
  difftest built from the same compiler sources with the new measurement subcommands. All
  before/after numbers in this report come from these binaries.
- **M2 benchmarks, by counts.** `m3/bench/counts.py` re-runs the M2 backend matrix (7 kinds
  × 10k/100k/1M OIR instructions, S3–S5, three backends) and the frontend phases with both
  builds (`m3/results/m3a-counts/`).
  - The M2 build reproduces the Gate B record (`m2/results/summary.json`). Across all 72
    cells, allocation bytes, allocation calls, object bytes, text bytes and OIR instruction
    counts are identical (360/360 fields). Retired-instruction medians are within 2.4%: 3
    repetitions here against 10 there. For example, S5 native is 349.0M against 344.6M.
  - Static code statistics reproduce exactly. The `m2/bench/codestats.py` method gives
    pressure 31.6% and large 11.1% stack operations, as in the M2 report.
- **M2 benchmarks, timed: reproduced at the gate (§15).** The run needed AC power; it was
  done after this report was first written, with both builds in one session
  (`m3/bench/m3a_timed.sh`).

## 3. Architectural changes

| Area | Before (M2) | After (M3A) |
|---|---|---|
| Lexer | Operator table scan, keyword string match | Byte dispatch; the old tables kept as test oracles |
| AST | One `Box` per node; `String` identifiers; inline `BigInt`/`String` literals | Per-file arenas with `u32` ids and list ranges; interned `Sym`; literal byte pool |
| Types | 2-byte `Type` enum of scalars | `TypeId(u32)` into a hash-consing `TypeTable`; nominal named types; layout engine |
| Checker | One 1,855-line file | 9 modules (`check/`) |
| Side tables | `Vec<Option<ConstVal>>` (64 B per expression) and others | Constant pool index, `u32` sentinels, sparse call map |
| Constants | Heap `BigInt` per value | Inline up to 128 bits, unique representation |
| OIR | `Vec<Inst>` per block, `Vec<ValueId>` per call | Flat instruction array, shared operand buffer |
| Native backend | Fresh buffers per function; all code held until the object is written | `Scratch` reuse with a retained-capacity bound; streaming `macho::Writer` |
| Register allocation | Spill new value on exhaustion | Next-use eviction (Fast mode) |
| Native invariants | — | Every relocation checked against the instruction it patches |

There are no new dependencies (`Cargo.toml`/`Cargo.lock` unchanged), no new `unsafe`, and
no nightly features.

## 4. AST storage design

- **Arenas.** `File` owns `exprs: Vec<Expr>`, `stmts: Vec<Stmt>` and shared list buffers
  (`expr_lists`, `stmt_lists`, `name_lists`, `clause_lists`, `item_lists`).
  - Children are dense typed ids (`ExprId`, `StmtId`).
  - Variable-length children are `List<T> { start, len }`.
  - `ExprKind`/`StmtKind` are `Copy`, and an `Expr` is 32 bytes (was 56+ plus boxes).
- **No allocation per list.** Lists are built on per-type scratch stacks above a mark and
  moved to the shared buffer on completion.
- **Capacity.** Arena capacities are reserved from the token count, which removed the
  doubling copies and the fragmentation seen in repeated runs.
- **Identifiers** are interned to `Sym(u32)` in first-occurrence order with an in-tree Fx
  hasher. The checker's scopes are keyed by `Sym`.
- **Literals.** String contents and float literal text go into one byte pool (`LitId`).
  Integers have a ≤19-digit decimal fast path, which is tested against the general path.
- **Persistence.** Ids are deterministic per parse but are not persistent keys. The
  incremental-cache keying design is in §8.

## 5. Before/after frontend benchmarks

`difftest frontend`, instructions retired (median of 3 in-process repetitions), M2 build →
M3A build:

| Phase | S3 (1k lines) | S4 (10k) | S5 (118k lines, 1.77 MB) |
|---|---|---|---|
| lex | 4.2M → 0.9M | 42.4M → 9.4M | 422.5M → 96.4M (−77%) |
| parse | 8.4M → 2.5M | 83.4M → 23.8M | 846.0M → 247.7M (−71%) |
| check | 6.0M → 3.3M | 57.9M → 32.0M | 592.6M → 323.7M (−45%) |
| lower | 2.5M → 2.4M | 25.1M → 23.7M | 258.7M → 235.4M (−9%) |
| verify | 0.7M → 0.4M | 6.4M → 3.5M | 63.9M → 34.1M (−47%) |
| **total** | **17.6M → 8.5M (−52%)** | **172.8M → 83.0M (−52%)** | **1,763.8M → 843.6M (−52%)** |

Per stage on S5 (from the progress log):
- B1, lexer dispatch: lex −77%.
- B2, arena AST: parse −69%, frontend total 1,728M → 1,105M.
- C, types, side tables, constants: check 520M → 321M, total → 881M.
- D3, flat OIR and the verifier change: lower 285M → 235M, verify → 33M, total → 833–844M.

Wall times were recorded later on AC power; see §15.

## 6. Memory and allocation

**Frontend allocations, S5:**

| Phase | Calls, M2 → M3A | Bytes, M2 → M3A |
|---|---|---|
| parse | 847,332 → 33,164 | 93.1 → 49.8 MB |
| check | 990,002 → 379,325 | 47.4 → 29.5 MB |
| lower | 313,555 → 264,055 | 45.0 → 47.8 MB |
| verify | 88,021 → 11,016 | 7.2 → 3.9 MB |
| total | 2.24M → 0.69M | 192.8 → 130.9 MB |

The `lower` byte increase (+6%) comes from the flat instruction vector's growth by
doubling. It is a candidate for reservation from the AST size; see §12.

**Retained after each phase (S5):**
- AST: 63.2 → 24.1 MB.
- Checker tables: 32.0 → 13.7 MB.

**Peak RSS (`/usr/bin/time -l`, smaller of two runs):**

| | M2 | M3A |
|---|---|---|
| `vili check` S5 | 142.7 MB | 67.3 MB (−53%) |
| `vili check` S4 | 16.8 MB | 9.3 MB |
| `vili build --backend native` S5 | 142.8 MB | 69.2 MB (−52%) |
| `vili build --backend native` S3/S4 | 40.0 / 40.2 MB | 40.0 / 40.7 MB (unchanged; this is the process floor, not data) |

**Native backend allocations** (`difftest bench`, every kind at 1M OIR instructions):
- native: 2.2–5.8× fewer bytes (for example call 183 → 53 MB, large 82 → 14 MB);
- native-baseline: 2–3× fewer bytes;
- allocation calls: down 10–75× in both modes.

Retained scratch capacity per buffer is bounded (`RETAIN` = 65,536 elements), so a
module's peak no longer scales with its largest function's history.

## 7. OIR decisions

- **Flat storage.** `Func::insts` holds every instruction and blocks hold an `InstRange`.
  Call arguments are an `Args` range into `Func::operands`.
  - `Inst` 48 → 32 bytes, `InstKind` 40 → 24, `Block` 40 → 24.
  - The builder writes the block being emitted straight into the flat array. Other open
    blocks wait in per-block vectors, and their emptied vectors are recycled.
  - Value ids stay in emission order, so the OIR text is unchanged.
- **The verifier** rejects instruction or argument ranges out of bounds. The printer
  tolerates them, so a malformed function can still be printed for a diagnostic.
- **Considered and not done:**
  - *Block parameters / SSA across blocks.* Not needed for the M3B features. Locals carry
    cross-block state, and values remain block-local, which is what keeps the
    single-pass allocator simple.
  - *Interning `Ty` into the instruction stream* (struct-of-arrays). Measured as
    unnecessary at the current sizes; it would complicate every consumer.
- **New memory operations** (M3B-F) will use the same operand-buffer pattern for their
  variable-length operands.

## 8. Type-system architecture

- **`TypeId(u32)`.**
  - The low 24 bits are the table index and the high 8 bits the *core class* of the
    underlying type.
  - Classification (`is_integer`, `int_ty`, `oir`, …) needs no table access, and a distinct
    type answers like its base.
  - The 25 predeclared types have fixed ids.
- **`TypeTable`.**
  - Structural types are hash-consed: pointer, multi-pointer, array, slice, struct, union,
    enum and bit_set literals, and procedure signatures. Identity follows upstream
    `are_types_identical_internal`.
  - Named types are nominal: `declare_named` creates a fresh id, then `set_base` fills it in.
    So `^Node` can be interned while `Node` is incomplete.
  - Relations: `identical`, `same_base`, `assignable`, `convertible`, `same_representation`
    and `nillable`.
- **Layout.**
  - A reimplementation of upstream's darwin_arm64 rules, with attribution in the source:
    zlib licence, algorithm reimplemented and not copied.
  - Covers `#packed`, `#raw_union`, `#align`, `#min_field_align`/`#max_field_align`,
    zero-length arrays, nil-tagged pointer unions and bit_set sizes.
  - Memoized per type. A by-value cycle is a `LayoutError::Cycle` with the path.
  - Unit-tested now; the ≥1,000-probe comparison with the official compiler is M3B-I.
- **Incremental readiness (design only).** Per-compilation ids are not cache keys. A future
  cache keys types by a structural content hash (named types by package path and name),
  and bodies by a token-stream hash plus the hashes of referenced signatures. The
  invalidation table is in the progress log; `resolve_sym` is the single place where
  dependency edges can be recorded.

## 9. Checker modularization

| Module | Lines | Contents |
|---|---|---|
| `mod.rs` | 405 | Data types, side tables, entry point, AST accessors |
| `scope.rs` | 70 | Symbols, scopes, universe |
| `decl.rs` | 287 | Declaration collection, ordered resolution, cycle detection, signatures |
| `typeres.rs` | 22 | Type expressions (grows in M3B) |
| `stmt.rs` | 422 | Statements, termination and break analysis |
| `expr.rs` | 458 | Operands, operators, shifts |
| `convert.rs` | 165 | Conversions, representability, float rounding |
| `consteval.rs` | 81 | Exact constant folding |
| `call.rs` | 68 | Procedure resolution and calls |

Functions were moved unchanged (the split was mechanical and verified by `equiv.py`).
Diagnostics name types through the table.

**Side tables per expression:**
- `TypeId` (4 B);
- a `u32` constant-pool index (was a 64-byte `Option<ConstVal>`);
- a `u32` symbol with a sentinel (was 16 B);
- call targets in a sparse map.

## 10. Native backend improvements

Each change was measured on its own (S5 native, instructions):
- buffer reuse: 345M → 266M;
- streaming objects: → 252M;
- flat OIR: 249M;
- eviction: 251M.

Bytes allocated went 46.9 MB → 12.3 MB.

| Item from the brief | Outcome |
|---|---|
| Per-function buffer reuse with bounded retained capacity | Done (`Scratch`, `RETAIN`) |
| Streaming object production via `object` | Done (`macho::Writer`); objects byte-identical |
| Next-use eviction | Done (Fast mode). Pressure stack ops 81,973 → 29,976 (31.6% → 14.4% of instructions; Cranelift 15.4%); code −20% |
| Caller-saved homes in leaf functions | Already present in M2 (x9–x11 / v16–v24); unchanged |
| Spill-slot reuse | Already present in M2 (per block); unchanged |
| Fewer callee-saved saves | Already minimal (pairs saved only if used); unchanged |
| Baseline mode kept | Unchanged and never evicts (tested) |
| Branch relaxation | Not needed. Documented, with boundary tests; out-of-range is a clean error, never a wrong encoding (§11) |
| Large-frame robustness | Tests at ~4.8 KiB, ~40 KiB, ~1 MiB and the 16 MiB limit; corpus program 150 |

**Eviction details.**
- The victim is the occupied register whose value's next use is furthest away. Operands of
  the current instruction are excluded.
- Next-use positions come from a per-block index built lazily on the block's first
  eviction, so blocks without pressure pay nothing.
- An evicted value is not reloaded into a register (no live-range splitting).
- No eviction happens if the slot would need the address temporary.

**Isolation.** A build with eviction disabled is byte-identical to M2 on the whole `equiv`
set. Eviction is therefore the only source of code changes.

**Bug found.** `GlobalGet` chose its destination after recording its relocations, so an
eviction store could sit on the `PAGEOFF12` address (`ld`: "embedded addend"). The corpus
caught it.
- Fix: the destination is now chosen first.
- New invariant: `check_relocs` runs on every function and makes any misplaced relocation
  a compile error.
- Regression test: it fails if the fix is reverted (checked).

## 11. Regression testing

**Equivalence (`m3/tools/equiv.py`)** was run after every step, as listed in the progress
log; 0 differences each time.
- Inputs: 86 run programs (diagnostics, OIR, objects ×3), 54 reject/unsupported/ABI
  programs, S3–S5 + hello, 3,841 generated programs, 5,000 fuzz inputs, and 63 generated
  OIR workloads at size 2,000 (objects ×3).
- Validated both ways: the baseline against itself gives 0 differences; the M1 binary
  against the baseline gives 281 differences.

**Differential suites on the final build:**

| Suite | Result |
|---|---|
| corpus (official compiler vs three backends) | 140/140 |
| gen 2100 2026 | 2,100/2,100 |
| abi 400 77 | 400/400 (29 official-only failures, as in M2) |
| oir 500 99, 500 4242, 300 7 | all pass |
| enc ×3 | 0 failures (28,742 / 28,702 / 28,692 instructions) |
| unwind | pass |
| fuzz 60000 77 | 0 failures |
| bench-check, 7 kinds at 100k | every backend matches the interpreter |

**Workspace tests: 25 → 44.** New tests:
- lexer operator and keyword oracles;
- integer fast path;
- predeclared type ids;
- type table relations;
- layout (scalars, structs, arrays/unions/bit_sets, recursion);
- OIR builder interleaving;
- verifier range checks;
- relocation invariant;
- eviction;
- branch range boundaries (exact `llvm-mc` encodings);
- frame and branch limits.

**Corpus:** `149_register_pressure.odin`, `150_large_frame.odin`.

Final `m2/verify.sh` run on the M3A tree: 27/27 (§14).

## 12. Technical debt

- **Lowering allocation bytes** rose 6% on S5 (flat vector doubling). Reserve
  `func.insts` from the AST size.
- **Locals beyond the 10 register homes** stay in slots: 11.1% stack operations on `large`.
  Fixing this needs live-range splitting or a global allocator; left for M6.
- **No reloads after eviction.** An evicted value keeps its slot even if registers free up.
  Splitting would help further under pressure.
- **Branch relaxation** is designed but not implemented. Functions over ~1 MiB of code are
  rejected with a clear error.
- **The default backend is still Cranelift** (`DEFAULT_BACKEND`). Switching is permitted by
  Gate B but was kept out of a behavior-preserving milestone. Recommended at the start of
  M3B.
- **Persistent cache keys** are designed, not implemented (M7).

## 13. Deviations

1. **Wall-clock results came last.** The machine was on battery during development, so
   exact counters were used for every comparison during the work (`m3/bench/counts.py`).
   The timed reproduction ran at the gate on AC power (§15). Its first attempt failed in
   the runtime stage on a relative-path bug in `m3/bench/m3a_timed.sh` (fixed; the partial
   output is kept in `m3/results/m2-reproduction/m2-build-attempt1-relpath/`).
2. **Three of the listed register-allocation items** (leaf caller-saved homes, spill-slot
   reuse, minimal callee-saved saves) already existed in M2. They were verified and
   documented rather than reimplemented. Only eviction was new work.
3. **Branch relaxation** was documented and boundary-tested but not implemented, per the
   brief's "only if needed".
4. **New corpus programs 149 and 150** were added to `tests/odin/run`. Existing tests and
   seeds are unchanged.
5. **Error-message change:** frames of 16 MiB or more now report the frame-limit error
   instead of an internal encoding error. Both are refusals; neither ever produced an
   object.

## 14. Acceptance

| Criterion | Status |
|---|---|
| All suites pass | Yes: 27/27 (`m2/verify.sh`), plus equivalence and additional OIR seeds |
| Behavior preserved (except listed, verified intended differences) | Yes: 0 differences; eviction isolated by A/B |
| Frontend arena AST, interned TypeIds and relations, recursive types, checker modules, layout, compact side tables | Done (§4, §8, §9) |
| OIR and backend efficiency, each change measured | Done (§7, §10) |
| M2 benchmarks reproduced | **Yes: by counts (360/360 exact fields) and timed on AC power (§15)** |
| Report items 1–14 | This document |
| Docs and provenance current | `docs/M3A-PROGRESS.md`; README/ROADMAP updated with verified facts only |

**Final verification:** `VERIFY_OUT=work/verify-m3a bash m2/verify.sh` on the M3A tree,
with logs in `m3/results/m3a-verification/` and the summary in
`m3/results/m3a-verification.log`. **27/27 steps passed, status 0.**

| Step | Result |
|---|---|
| fmt; clippy ×4 configurations; tests ×3 configurations | pass |
| Native-only dependency graph (no Cranelift/regalloc/LLVM/gimli) | pass |
| Native-only binary refuses `--backend cranelift` | pass |
| corpus | 140/140 (M2: 138; +149, +150) |
| gen 2100 2026 | 2,100/2,100 |
| abi 400 77 | 400/400; 29 official-only failures (unchanged) |
| oir 500 99 | 500/500, 288,022 OIR instructions (unchanged) |
| enc ×3 | 28,742 / 28,702 / 28,692 valid instructions, 0 failures (unchanged) |
| unwind | pass |
| fuzz 60000 77 | 0 failures; 1,912 accepted from 160 seeds |
| bench-check ×7 | every backend matches the interpreter |

The fuzz acceptance count differs from M2's 1,969 only because the two new corpus files
are also fuzz seeds. With them moved aside, the M3A build gives exactly 1,969 accepted
inputs from 158 seeds, with 0 failures.

**Verdict.** Every acceptance criterion is met, including the timed reproduction (§15).
M3A is closed and M3B proceeds.

## 15. Addendum: timed benchmarks on AC power (gate closure)

**Run.** `bash m3/bench/m3a_timed.sh` on 2026-12-14, 16:31–16:54. Both builds ran in one
session on AC power (checked before every stage; log in `m3/results/m3a-timed.log`):
- the frozen M2 build (`work/baseline-bin`);
- the M3A build (`work/target-m3/release`, preserved as `work/m3a-bin`).

**Suites.** The M2 suites `backend`, `retry`, `e2e` and `runtime` from `m2/bench/bench.py`,
written to `m3/results/m2-reproduction/{m2-build,m3a-build}` (`m2/results` is untouched),
plus the frontend benchmark `m3/bench/frontend.py` (`m3/results/frontend/`).

**Tables.** `python3 -I m3/bench/compare_timed.py` renders them into
`m3/results/m3a-timed-comparison.md`. Every value below comes from that file.

### Frontend (lex → verified OIR, median wall time)

| Workload | M2 | M3A | M3A / M2 |
|---|---:|---:|---:|
| S3 (1k lines) | 1.276 ms | 0.719 ms | 0.56 |
| S4 (10k) | 11.29 ms | 4.73 ms | 0.42 |
| S5 (118k) | 119.2 ms | 48.5 ms | **0.41** |

- **Allocation.** On S5, allocated bytes went from 192.8 to 130.9 MB and allocation calls
  from 2.24M to 0.69M.
- **Peak RSS** of the frontend process on S5 went from 193 to 163 MB.
- **Per phase on S5:**

  | Phase | M2 | M3A |
  |---|---:|---:|
  | lex | 40.8 ms | 5.7 ms |
  | parse | 66.4 ms | 14.8 ms |
  | check | 33.2 ms | 18.7 ms |
  | lower | 16.3 ms | 13.2 ms |
  | verify | 3.9 ms | 1.8 ms |

  The wall-time ratios follow the instruction-count ratios of §5.

### End to end (`vili build`, median wall time)

| Workload | native | native-baseline | cranelift |
|---|---|---|---|
| S4 | 48.1 → 39.4 ms | 49.2 → 40.0 ms | 68.7 → 60.4 ms |
| S5 | **196.1 → 105.1 ms** | 208.7 → 116.1 ms | 394.0 → 307.4 ms |

For reference, the official compiler on S5 in the same session took 1,134 ms at `-o:none`
and 1,025 ms at `-o:minimal`.

### Backend

Measured in ns per OIR instruction, median of 20 repetitions in process.
- **1M-instruction cells** (CV 0.1–1.5% for both builds): native improved by 6–25%. For
  example, `small` went from 69.3 to 52.3, `float` from 38.0 to 31.7, and `call` from 66.4
  to 57.1. Native-baseline improved by similar factors. Cranelift was unchanged (within ±1%).
- **10k/100k cells: CV is 6–18% for both builds.** These cells take 0.4–8 ms. Their
  variance stayed above 5% after the bounded retries (at most two per cell), as it already
  had in the M2 record. Following the methodology, it is reported as measured: the ratios
  in these cells are indicative only.

### Generated code

The `runtime` suite measures seven programs on three backends, comparing the M2 build to
the M3A build:
- **Text sizes are identical** in every cell.
- **Median runtimes are within ±2%.** This is consistent with the byte-identical objects
  of §11. The only intended code change, eviction, affects only programs under register
  pressure.

### Variance and retries

- Every cell with CV above 5% was re-run by the bench scripts at most twice.
- The `retry` stage also re-measured the 10k cells: three rounds each, with CVs of 10–17%
  for both builds.
- All raw data is kept: `m3/results/m2-reproduction/*/raw`, `m3/results/frontend/*/raw`
  and the failed first attempt.
