# M3A progress log (architecture, behaviour-preserving)

Started 2026-12-14 after Gate B acceptance. M3A changes architecture only: every observable
behaviour (diagnostics, OIR, objects, executables) must stay identical to the M2 checkpoint
unless a change is listed here as an intended difference. M0–M2 reports and results are not
modified.

## Stage A: baseline

### Repository and checkpoint

- `main` at `af4fe1b` (rename to Vili) on top of `986ecf1` (M0–M2 as reviewed at Gate B);
  working tree clean before M3 work; `origin` = private `Belligerently/vili`.
- Local recovery points (no commits during M3 without approval):
  `work/checkpoints/m3a-stageA-start-2026-12-14.tar.gz`
  (sha256 `14a02a610568cf3698f1108e711573c5c408f76a284cba295cfe54cd47ced953`),
  frozen baseline binaries `work/checkpoints/vili-m3a-baseline` (identical to the binary
  verified below) and `work/baseline-bin/{vili,difftest}` (the baseline compiler plus a
  difftest built from the same compiler sources with the new measurement subcommands).

### Correctness baseline (re-run of `m2/verify.sh`)

`VERIFY_OUT=m3/results/baseline-verification bash m2/verify.sh` →
`m3/results/baseline-verification.log`: **27/27 steps passed**, status 0.

| Step | Result |
|---|---|
| fmt, clippy ×4 configurations, tests ×3 configurations | pass |
| dependency graph (native-only build has no Cranelift/LLVM/regalloc/gimli) | pass |
| native-only binary refuses `--backend cranelift` | pass |
| corpus | 138/138 |
| gen 2100 2026 | 2100/2100 |
| abi 400 77 | pass; 29 programs where only the official compiler fails (F1) |
| oir 500 99 | 500/500, 288,022 OIR instructions |
| enc ×3 | 28,742 / 28,702 / 28,692 valid instructions, 0 failures |
| unwind | pass (3 backends) |
| fuzz 60000 77 | 0 failures; 1,969 inputs accepted, verified and compiled by every backend |
| bench-check ×7 kinds at 100k | every backend matches the interpreter |

**Differences from the Gate B record** (`m2/results/verification.log`): none in results.
That log ends with status 1 because its first pass flagged formatting and three clippy
lints in test tooling; the M2 report (§11 footnote) records the fixes and the passing
re-runs (`m2/results/verification/*_rerun.log`). This run passes every step on the first
pass. All counts (gen, abi incl. the 29 F1 programs, oir instruction total, enc
per-seed totals, fuzz acceptances, bench-check instruction counts) are identical. Command
lines differ only by the rename (`-p vili`, `vili/native`).

### New measurement and equivalence tooling (no compiler changes)

- `difftest frontend FILE [REPS]` (`crates/difftest/src/frontbench.rs`): in-process,
  per-phase (lex, parse, check, lower, verify, drop) wall time, instructions retired,
  allocated bytes and calls, peak and retained heap. The counting allocator now also
  tracks live/peak bytes; `difftest bench` output is unchanged.
- `difftest fuzz-dump N SEED DIR`: writes the fuzzer's mutated inputs deterministically.
- `m3/bench/frontend.py LABEL`: runs the above (5 processes per workload, M0 retry rule)
  plus `vili check` under `/usr/bin/time -l`, into `m3/results/frontend/LABEL/`.
- `m3/tools/equiv.py OLD NEW`: behaviour-preservation check between two compiler binaries:
  exit status + full stderr + verified OIR text on tests/odin (138), S3–S5, all generated
  programs in `work/difftest/gen` (3,841), and 5,000 fuzz-mutated inputs; byte-identical
  objects for all three backends on the run corpus and S3–S5. Validated both ways: the
  baseline against itself (0 differences) and the M1 binary against the baseline
  (281 differences detected).
- `m2/bench/bench.py`, `tables.py`: optional `VILI_BIN`, `DIFFTEST_BIN`, `BENCH_RESULTS`
  overrides so M2 benchmarks can be reproduced without touching `m2/results`
  (defaults unchanged).

### Performance baseline: deferred to AC power

At the end of the verification run the machine was on battery (`pmset -g batt`: 92%,
discharging). The M0 methodology requires AC power, so the timed baselines were not run
then. Instead the baseline binaries are frozen (above) and every before/after comparison is
measured with both binaries in the same session, interleaved, on AC power. Instruction
counts are recorded alongside times because they are insensitive to power state.

### First profile (indicative only: battery, background load)

`difftest frontend` on S5 (1.77 MB, 118,265 lines, 594,071 tokens, 264,014 expressions): frontend ≈ 140 ms, of
which lexing ≈ 45 ms (≈ 420M instructions, ≈ 240 instructions per source byte), parsing
≈ 35 ms beyond lexing, checking ≈ 38 ms, lowering ≈ 20 ms, verification ≈ 4 ms, dropping
≈ 9 ms; 193 MB allocated in 2.24M calls; `vili check` peak RSS 143 MB (≈ 80× the source).
Findings that drive Stage B:

1. The lexer matched operators by scanning a 60-entry table and keywords with a 38-arm
   string match: lexing was a third of the frontend.
2. Every AST node is a separate `Box`; identifiers are `String`s cloned into the
   checker's scope maps (SipHash); string and float literals are separate heap strings.
3. Retained memory after parsing (the AST) is ≈ 10× the source size.

## Stage B: syntax storage

### B1. Lexer dispatch (done)

- `operator()`: dispatch on the first byte, then the next one or two bytes. The previous
  table is kept in the tests as the oracle; `operator_table_oracle` checks every string of
  up to three bytes over the operator alphabet (24,388 inputs) for identical token and
  length.
- `keyword()`: dispatch on the first byte and length bounds; `keyword_oracle` checks all
  keywords, their prefixes and one-byte extensions against the old list.
- S5 lexing (instructions retired, same machine state): 419.7M → 96.6M (−77%).
  Timed before/after on AC power: done at the gate (S5 lex 40.8 → 5.7 ms; M3A-report §15).

### B2. Arena AST, interned identifiers, literal pool (done)

Design (`crates/vili/src/ast.rs`, `crates/vili/src/intern.rs`):

- `File` owns flat arenas: `exprs: Vec<Expr>`, `stmts: Vec<Stmt>`, plus shared list buffers
  (`expr_lists`, `stmt_lists`, `name_lists`, `clause_lists`, `item_lists`). Children are
  typed dense ids (`ExprId(u32)`, `StmtId(u32)`); variable-length children are
  `List<T> { start, len }` ranges. `ExprKind` and `StmtKind` are now `Copy`; an `Expr` is
  32 bytes (was 56+ with boxed children and inline `String`/`BigInt`/`Vec`).
- The parser builds lists on per-type scratch stacks (a list's items sit above a mark and
  are moved to the shared buffer when complete; nested lists complete first), so building
  a list allocates nothing. Bare-expression `if`/`for`/`switch` headers no longer create a
  statement node that is then discarded.
- Identifiers are interned (`Sym(u32)`, first-occurrence order) with an in-tree
  multiply-rotate ("Fx") hasher; the checker's scopes are `HashMap<Sym, SymId>` with that
  hasher instead of `HashMap<String, SymId>` with SipHash. Predeclared names still get a
  symbol each (symbol ids unchanged) but are bound only if the name occurs in the source.
- String contents and float literal text live in one byte pool (`LitId`); `0h` literal bit
  patterns are stored there as 8 bytes so no node needs 8-byte alignment.
- No `unsafe` anywhere in the frontend; `#![forbid(unsafe_code)]` scope unchanged.
- Arena capacities are reserved from the token count (½ expressions, ⅛ statements per
  token; S5 has 0.44 expressions per token), which removed the reallocation copies.
- Integer literals that are plain decimals of ≤ 19 digits take a fast path (one `u64`
  fold) instead of a filtered copy plus four bignum temporaries per 9 digits;
  `tests::int_fast_path` checks equality with the general path.

Ids are deterministic for a given source but are indices into one parse: they are not
persistent keys (relevant to the incremental-readiness notes in Stage C).

Equivalence (`m3/tools/equiv.py` against the frozen baseline): **0 differences** over 84
run programs (OIR + objects of all three backends byte-identical), 54 reject/unsupported/
ABI programs, S3–S5 + hello, 3,841 generated programs and 5,000 fuzz-mutated inputs
(exit status and full diagnostic text identical). Unit tests and clippy (`-D warnings`) pass.

Measured (instructions retired and allocation counters are exact and power-independent;
wall times are indicative, on battery):

| S5 (1.77 MB) | baseline | after B1+B2 |
|---|---|---|
| lex (instructions) | 419M | 94M |
| parse incl. lex (instructions) | 831M | 261M (−69%) |
| parse allocation calls | 847,332 | 107,417 (−87%) |
| parse allocated bytes | 93.1 MB | 48.9 MB |
| AST retained after parse | 63.2 MB | 24.1 MB (−62%) |
| check (instructions) | 582M | 520M |
| check allocation calls | 990,002 | 934,794 |
| drop (instructions) | 126M | 50M |
| frontend total (instructions) | 1,728M | 1,105M (−36%) |
| frontend allocation calls | 2.24M | 1.46M |
| `vili check` peak RSS (`/usr/bin/time -l`) | 142.8 MB | 93.7 MB (−34%) |

| | S3 baseline | S3 after | S4 baseline | S4 after |
|---|---|---|---|---|
| frontend instructions | 17M | 11M | 172M | 110M |
| parse instructions | 8M | 2M | 83M | 25M |
| parse allocation calls | 8k | 1k | 84k | 10k |
| AST retained | 0.63 MB | 0.23 MB | 6.37 MB | 2.28 MB |

Intermediate step worth recording: before the capacity reservation, the arena `Vec`s grew
by doubling and the in-process measurement's footprint after five repetitions rose to
184 MB (fragmentation), although a single `vili check` already used 94 MB. Reserving
capacity fixed both (140 MB after five repetitions, below the baseline's 149 MB).

Remaining frontend cost is now mostly the checker (520M instructions, 935k allocations
on S5) and lowering (260M, 327k): Stage C.

Checkpoint: `work/checkpoints/m3a-stageB-2026-12-14.tar.gz`
(sha256 `57fc23cd8282330c6fff2963cade8006180001ed1fb0207e7c5a0e35cdee5743`).

## Stage C — semantic architecture

### C1. Interned types (`crates/vili/src/types/`)

- `TypeId(u32)`: the bottom 24 bits index the `TypeTable`, and the top 8 bits hold the
  *core class* of the underlying type (`Core::Int(IntTy)`, `Bool`, `F32`, ..., `Pointer`,
  `Array`, `Struct`, ...). The common classification queries (`is_integer`, `is_float`,
  `int_ty`, `default_type`, `oir`) therefore need no table access, and a distinct type gives
  the same answers as its base. The 25 predeclared types have fixed ids; all other types are
  created in the table.
- `TypeTable` (`table.rs`):
  - Structural types are hash-consed: pointer, multi-pointer, array, slice, struct, union,
    enum and bit_set literals, and procedure signatures. Upstream identity
    (`are_types_identical_internal`) compares these structurally; for struct, union and enum
    literals that includes field names, order, flags and alignment.
  - Declared types are nominal: `declare_named` creates a fresh id, and `set_base` fills in
    the base later.
  - Non-distinct declarations of non-record types are aliases and use the aliased id.
- Relations:
  - identity is `==`;
  - `same_base`: structural equivalence, i.e. the same underlying type;
  - `assignable`: implicit conversion of typed values (identity; pointer to `rawptr`; nil
    to nillable types);
  - `convertible`: explicit conversion (numeric, bool and integer, same base, pointer and
    `rawptr`/`uintptr`/`cstring`);
  - `same_representation`: equal size and alignment.

  The existing untyped-constant rules stay in the checker (`convert.rs`).
- Recursive types and forward declarations:
  - A named type's id exists before its base is resolved. Its core class comes from the
    declaration's syntax (for example `struct`) or from resolving a non-recursive base first.
  - `^Node` can therefore be interned while `Node` is incomplete.
  - The table checks that the eventual base agrees with the declared core class.
- Layout (`layout.rs`) reimplements upstream `type_size_of_internal`,
  `type_align_of_internal`, `type_set_offsets_of` and `union_tag_size` for darwin_arm64
  (8-byte pointer and `int`, maximum alignment 16). It covers:
  - `#packed`, `#raw_union`, `#align`, `#min_field_align` and `#max_field_align`;
  - zero-length arrays;
  - nil-tagged single-pointer unions;
  - bit_set sizes.

  Results and struct offsets are memoized. A by-value cycle returns `LayoutError::Cycle`
  with the path, and the failure is not memoized. Unit tests cover these cases; the
  ≥ 1,000-probe comparison with the official compiler is M3B-I.
- Behavior preserved: the M1/M2 language has only scalar types, so this changes no output.
  Every `Type` use became `TypeId`; pattern matches on integer and float classes now match
  on `core()`. Diagnostics name types through the table (`tname`).

### C2. Checker modules (`crates/vili/src/check/`)

The 1,855-line `check.rs` is split into a module directory:

| Module | Contents |
|---|---|
| `mod.rs` | Data types, side tables, entry point and AST accessors |
| `scope.rs` | Symbols, scopes and the universe |
| `decl.rs` | Declaration collection, ordered resolution, cycle detection, signatures |
| `typeres.rs` | Type expressions |
| `stmt.rs` | Statements, termination and break analysis |
| `expr.rs` | Operands, operators and shifts |
| `convert.rs` | Implicit/explicit conversion and representability, including the float rounding rules |
| `consteval.rs` | Exact constant folding |
| `call.rs` | Procedure resolution and calls |

The functions were moved unchanged.

### C3. Compact side tables and constants

| Per expression | Before | After |
|---|---|---|
| type | `Type` (2 B) | `TypeId` (4 B) |
| constant | `Option<ConstVal>` (64 B) | `u32` index into a constant pool, entries only for constants |
| identifier → symbol | `Option<usize>` (16 B) | `u32` with sentinel |
| call target | `Option<CallTarget>` (16 B) | sparse `FxHashMap` (calls only) |

- `BigInt` stores up to 4 limbs (128 bits, which covers every integer type) inline. Each
  value has exactly one representation: at most 4 limbs is always inline, more is always on
  the heap. Cloning a constant therefore no longer allocates. The existing randomized
  bignum tests pass unchanged.
- `FVal::Exact` boxes its rational, since exact rationals are rare.
- `decl_syms` and the lowering's string and local maps use the in-tree Fx hasher. None of
  them is iterated, so output order is unaffected.

### Incremental-compilation readiness (design only; nothing implemented)

- Per-compilation ids are not persistent keys. This covers `ExprId`/`StmtId` (arena
  indices), `Sym` (first-occurrence order), `TypeId` (creation order) and `SymId`.
  A future cache would key:
  - types by a structural content hash: the kind with member types replaced by their hashes,
    and named types by package path plus declaration name;
  - declarations by package path plus name;
  - procedure bodies by a hash of their token stream plus the content hashes of the
    signatures they reference.
- Invalidation table (planned):

  | Input change | Invalidates |
  |---|---|
  | Procedure body tokens | That procedure's OIR and object code only |
  | Signature, or a constant's/type's definition | Every dependent body, through the reverse dependency edges the checker can record per declaration (`resolve_sym` is the single place those edges are known) |
  | Layout-affecting change (struct field, `#packed`, `#align`) | Every type containing the type by value, and every procedure using their layouts |
  | Target or flags | Everything |

- The `TypeTable` memoizes layout per type, so recomputing after an invalidation is
  per-type.

### Measurements after Stage C (S5, instructions exact; times indicative, battery)

| | baseline | after B | after C |
|---|---|---|---|
| check (instructions) | 582M | 520M | 321M |
| check allocation calls | 990,002 | 934,794 | 379,325 |
| check bytes allocated | 47.4 MB | 44.9 MB | 29.5 MB |
| checker tables retained | 32.0 MB | 31.4 MB | 13.7 MB |
| frontend total (instructions) | 1,728M | 1,105M | 881M (−49%) |
| `vili check` peak RSS | 142.8 MB | 93.7 MB | 72.3 MB (−49%) |

Equivalence: 0 differences on the full `m3/tools/equiv.py` set. Unit tests (25) and clippy
pass.

Checkpoint: `work/checkpoints/m3a-stageC-2026-12-14.tar.gz`
(sha256 `bdc892198c042e5d78633eb158e4796ea844fb3d596c675574a9a77f722559e5`).

## Stage D: OIR and native backend efficiency

Each change was measured on its own (S5 = `work/m1bench/S5_synth_100k.odin`; instruction and
allocation counts are exact; times are indicative only, on battery).

### D1. Per-function buffer reuse (`func::Scratch`)

- Every per-function vector of the native backend (code, relocations, fixups, per-value
  and per-local analysis arrays, prologue/epilogue, output words) is taken from a
  `Scratch` carried across the module and given back afterwards.
- Retained capacity is bounded: a buffer above `RETAIN` (65,536 elements) is dropped after
  its function, so one huge function does not keep its memory for the rest of the module.
- Output bytes are unchanged (equivalence: 0 differences).

### D2. Streaming object production (`macho::Writer`)

- Before: every function's machine code was held until the end, then the object was built.
- Now: `Writer::add_func` appends each function's code, symbol, relocations and unwind
  entry as soon as it is compiled, and its buffers are recycled. Symbol and relocation
  order is unchanged, so objects are byte-identical.

| S5, native | M2 baseline | after D1 | after D2 |
|---|---|---|---|
| backend instructions | 345M | 266M | 252M |
| bytes allocated / calls | 46.9 MB / 256k | 18.6 MB / 55k | 12.3 MB / 25k |
| native-baseline instructions | 497M | 411M | 396M |
| native-baseline bytes / calls | 80.9 MB / 248k | 46.0 MB / 47k | 26.2 MB / 16.7k |

### D3. OIR footprint: flat storage and a shared operand buffer

- Before: each block owned a `Vec<Inst>`, and each call owned a `Vec<ValueId>` of arguments.
- Now: one `Func::insts` array per function, with blocks holding an `InstRange`; call
  arguments are an `Args { start, len }` range into one `Func::operands` buffer.
- `FuncBuilder` writes the block being emitted straight into the flat array (the common
  case: one block from start to terminator). Instructions for other open blocks wait in
  per-block vectors and are appended when the block is terminated. Value ids are still
  assigned in emission order, so OIR text and objects are unchanged.
- Sizes: `Inst` 48 → 32 bytes, `InstKind` 40 → 24, `Block` 40 → 24.
- The verifier rejects instruction and argument ranges that are out of bounds
  (two new negative tests). `oir/tests/builder.rs` checks interleaved block emission.
- The verifier's per-block "live" array is replaced by one per-function array tagged with
  the block number (no allocation per block).

| S5 | after C | after D3 |
|---|---|---|
| lower: instructions | 285M | 235M |
| lower: allocation calls / bytes | 341k / 63.8 MB | 264k / 47.8 MB |
| verify: instructions | 61–67M | 33M |
| verify: allocation calls | 88k | 11k |
| frontend total (lex → verified OIR) instructions | 912M | 833M |
| `vili check` peak RSS | 72.3 MB | 68.3 MB |

Equivalence after D1–D3: 0 differences on the full `m3/tools/equiv.py` set, including the 63
generated-workload objects (size 2,000, seeds 1–3, three backends). Checkpoint:
`work/checkpoints/m3a-stageD1-2026-12-14.tar.gz`
(sha256 `ecd8702a5fe5bde6b4366b268a2af67166d1e4f4e87da77cba0640eaefca05fd`).

### D4. Register allocation: next-use eviction (Fast mode only)

Before writing code, the M2 allocator was checked against the improvements the M3 brief
lists:

| Improvement | Status before M3A |
|---|---|
| Caller-saved homes in leaf functions | Already present (M2): x9–x11 / v16–v24 |
| Spill-slot reuse | Already present (M2): slots are freed at a value's last use and reused within the block |
| Fewer callee-saved saves | Already minimal: pairs are saved only when a register in them is used |
| Eviction | **Missing**: when a pool was empty, the *new* value went to a slot |

**Implemented: eviction.**
- When no register is free for a new value `v` at instruction `i`, the allocator looks at
  the occupied registers of the right class: callee-saved only if `v` crosses a call.
- It picks the value whose next use is furthest away (Belady), excluding operands of `i`.
- If that next use is later than `v`'s first use, the victim is stored to a slot and `v`
  takes its register. Otherwise `v` goes to a slot, as before.
- An evicted value stays in its slot until its last use; there are no reloads into
  registers (no split live ranges).
- Next-use positions come from a per-block index (`use_off`/`use_pos`). It is built
  lazily on the block's first eviction, so blocks without pressure pay nothing.
- The eviction store comes before the instruction writes its destination. It addresses
  the slot directly from `sp`. A slot beyond the scaled 12-bit range would need the
  address temporary, which an instruction may be holding, so eviction is not attempted
  there and the M2 behavior applies.
- The baseline mode is unchanged and never evicts.

**Bug found and fixed during D4.**
- `GlobalGet` recorded its `PAGEOFF12` relocation before choosing its destination. An
  eviction store could therefore land on the relocated address. The corpus caught it:
  `ld` rejected 050/093 with "embedded addend".
- The destination is now chosen first.
- New invariant `func::check_relocs`, run on every function: each relocation must sit on
  the instruction kind it patches (BL / ADRP / ADD-imm or unsigned-offset load/store),
  with a zero immediate. A violation is a compile error, never an object.
- Tests:
  - `func::tests::relocation_targets_are_checked`.
  - `tests/regalloc.rs`. It fails if the old `GlobalGet` order is restored; checked by
    temporarily reverting the fix.
  - Corpus program `149_register_pressure.odin`: about 30 live values at global loads,
    calls and float chains. Output matches the official compiler.

**Static code quality.** Measured with `m2/bench/codestats.py` (stack loads+stores,
excluding frame-record and callee-saved traffic); size 100,000, seed 1.

| Workload (native) | M2 | after D4 | Cranelift (M2) |
|---|---|---|---|
| pressure: instructions | 259,500 | 208,019 (−20%) | — |
| pressure: stack ops | 81,973 (31.6%) | 29,976 (14.4%) | 15.4% |
| large, call, float, small, S5 | unchanged | unchanged (no evictions) | |

Backend cost (S5 has no evictions): 249M → 251M instructions (+1%). Pressure workload:
111M in M2, 112M now, with allocations down from 16.9 MB to 5.0 MB thanks to D1–D3.

Remaining weakness, unchanged: in `large`, the locals beyond the 10 register homes live
in slots (11.1%). Raising the home cap or splitting live ranges is a register-allocation
redesign, not a bounded change; it is left for M6.

### D5. Branch range and large frames

**Branch relaxation is not implemented, because nothing needs it yet.**
- `b.cond`/`cbz`/`cbnz` reach ±1 MiB, which is about 262,000 instructions; `b`/`bl` reach
  ±128 MiB.
- The largest function in the corpus, the generated suites and the benchmark workloads is
  far below 1 MiB.
- An out-of-range displacement is rejected by the encoder. The function then fails with
  "function too large for a single-pass branch layout"; it is never encoded wrongly.
- If relaxation is needed later, the planned design is: on that error, recompile the
  function in a long-branch mode that emits an inverted conditional over a `b`.

**Tests:**
- `enc::tests::branch_range_boundaries`. The extreme in-range displacements of
  `b.cond`/`cbz`/`cbnz`/`b`/`bl` encode exactly as `llvm-mc` does. One step beyond, or a
  misaligned displacement, is an error.
- `tests/limits.rs::conditional_branch_range`. A conditional branch over ~0.8 MiB of code
  compiles; one over ~1.2 MiB is rejected with that error.
- `tests/limits.rs::large_frames_compile`. Frames of ~4.8 KiB, ~40 KiB (slots past the
  scaled-offset range) and ~1 MiB compile in both modes, deterministically.
- `tests/limits.rs::frame_limit_is_an_error`. A frame of 16 MiB or more is rejected with
  the frame-limit message. This test found that such frames used to fail with an
  "internal error" (a refused slot encoding, never a wrong one). The frame limit is now
  checked before body errors are reported.
- Corpus program `150_large_frame.odin`: 4,500 live locals, a frame of about 35 KiB.
  The output of native (1,187 far-slot address computations), native-baseline (100,212)
  and Cranelift matches the official compiler.

### Verification after Stage D

- **A/B isolation of D4.** A one-off build with eviction disabled (a temporary edit,
  reverted right after the build) was compared with the frozen M2 binaries by
  `m3/tools/equiv.py`: **0 differences** on every group, including the new corpus programs
  149/150. So eviction is the only source of object changes in Stage D; the `GlobalGet`
  reordering, relocation check and frame-limit check change no output bytes.
- **Differential suites on the eviction build:**

  | Suite | Result |
  |---|---|
  | `difftest corpus` (vs official compiler, three backends) | 140 passed, 0 failed |
  | `difftest gen 2100 2026` | 2,100 passed |
  | `difftest abi 400 77` | 400 passed (29 official-only failures, as in M2) |
  | `difftest oir 500 99`, `500 4242`, `300 7` | all passed |
  | `difftest unwind` | passed |
  | `difftest fuzz 60000 77` | 0 failures |
  | `bench-check` (all seven kinds, size 100,000) | every backend matches the interpreter |

- `cargo test --workspace`, clippy `-D warnings` and fmt are clean.

Checkpoint: `work/checkpoints/m3a-stageD-2026-12-14.tar.gz`
(sha256 `c7651429d6659af805d56fb6891a155dccc566e96d6f41bb2635e9d6aa3d42d9`).

## Stage E: acceptance

- `m2/verify.sh` on the final tree: 27/27, status 0 (`m3/results/m3a-verification.log`).
- Deterministic M2 benchmark reproduction by counts (`m3/bench/counts.py`,
  `m3/results/m3a-counts/`). The M2 build matches the Gate B record exactly on all 360
  count fields.
- Report: [m3/report/M3A-report.md](../m3/report/M3A-report.md).
- Open: timed reproduction of the M2 benchmarks (AC power required; the machine stayed on
  battery).

Checkpoint: `work/checkpoints/m3a-stageE-2026-12-14.tar.gz`
(sha256 `43d06432fc0446eac367ad2af88151d6fcecb8fafc3bf24b6f993daadbbc754a`; taken before
this paragraph was added).
