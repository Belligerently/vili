# M3 report: frontend foundation, type system and ABI

Date: 2026-12-14. Baseline: `main` at `af4fe1b` (M0–M2 as accepted at Gate B, renamed to
Vili). This document covers all of M3:
- **M3A**: behaviour-preserving architecture work, Stages A–E;
- **M3B**: language, type system, memory operations and ABI, Stages F–J.

M3A has its own detailed report, [M3A-report.md](M3A-report.md), which is unchanged. Part I
summarizes it. Part II is the M3B report (items 1–27 of the brief), followed by the M4
recommendations.

Nothing has been committed or pushed. Recovery points are tar archives in
`work/checkpoints/`. The working logs are [docs/M3A-PROGRESS.md](../../docs/M3A-PROGRESS.md)
and [docs/M3B-PROGRESS.md](../../docs/M3B-PROGRESS.md).

**Post-review update (2026-12-14).** You approved decision 1 (§26): the default backend is
now `native` (`DEFAULT_BACKEND` in `crates/vili/src/main.rs`). Cranelift remains the
default only in a build that has no native backend. Every measurement in this report passed
`--backend` explicitly, so none of them is affected. After the switch:
- a build without `--backend` gives a byte-identical object to `--backend native`;
- clippy is clean in the default, native-only, Cranelift-only and frontend-only builds;
- the 49 Rust tests and the corpus pass.

Labels: **[V]** verified by a recorded test or measurement; **[E]** engineering estimate;
**[R]** recommendation; **[Q]** open question.

---

# Part I: M3A (summary)

M3A rebuilt the frontend's data structures and tightened the native backend without
changing behaviour. `m3/tools/equiv.py` found 0 differences between the M2 binaries and
the M3A build on every input [V]: diagnostics, verified OIR text, and byte-identical objects
from all three backends. The inputs were 86 run programs, 54 others, S3–S5, 3,841 generated
programs, 5,000 fuzz inputs and 63 OIR workloads. The one intended difference is native
code under register pressure (eviction), isolated by an A/B build.

| | M2 | M3A | Change |
|---|---:|---:|---:|
| Frontend instructions, S5 (lex → verified OIR) | 1,764M | 844M | −52% [V]¹ |
| Frontend wall time, S5 (AC power, median) | 119.2 ms | 48.5 ms | 0.41× [V] |
| `vili check` peak RSS, S5 | 142.7 MB | 67.3 MB | −53% [V] |
| `vili build --backend native`, S5 (median) | 196.1 ms | 105.1 ms | 0.54× [V] |
| Native backend instructions, S5 | 349M | 253M | −28% [V] |
| Generated code | | | byte-identical except under register pressure (−63% stack traffic there) [V] |

¹ The M3A report's headline figure. That report gives a range of 833–844M across its runs
(its §5). The M3B session re-measured the frozen M3A binary at 835.4M (§15), which is inside
that range.

**Architecture:**
- arena syntax trees with `u32` ids;
- interned names;
- a hash-consed `TypeTable` (`TypeId`) with identity relations and recursive-type support;
- a type-layout module;
- the checker split into nine modules;
- compact side tables;
- OIR footprint and buffer reuse;
- register eviction in the native allocator.

Acceptance: `m2/verify.sh` 27/27, and the M2 benchmarks reproduced by exact counts and
timed on AC power. M3A closed on 2026-12-14 (M3A report §14–15).

---

# Part II: M3B

## 1. Executive summary

- **Vili now compiles a substantial typed subset of Odin**, with the same results as the
  official compiler:
  - pointers;
  - fixed arrays;
  - slices;
  - strings;
  - structs (`#packed`, `#align`, `#raw_union`);
  - tagged and maybe-pointer unions;
  - enums;
  - distinct types;
  - bit_sets;
  - procedure groups;
  - multiple and named results;
  - aggregate parameters and results;
  - `defer`;
  - minimal multi-file packages.

  Everything outside the subset is refused with an `unsupported` diagnostic, never
  compiled approximately (§2–3).
- **One ABI component** (`crates/vili/src/abi.rs`) lowers every signature for both backends
  and the interpreter. It implements the Apple arm64 C convention and, separately, the
  official compiler's Odin convention. It was checked against clang and against the
  official compiler [V]. The randomized aggregate ABI matrix passed **400/400 programs** on
  every Vili backend, with C compiled at -O0, -O1, -O2 and -Os (§11).
- **New official-compiler ABI deviation found.** In `proc "c"` signatures, official
  dev-2026-12 lowers small (≤ 8-byte, non-HFA) aggregates as `iN` instead of clang's `i64`.
  On the stack this misplaces them and every later argument (§11, `docs/ABI.md`). It is
  recorded separately and not reproduced, as the brief requires.
- **Verification** (§10–14), all on the final code: `m3/verify.sh`, 30 steps,
  all passed (`verification status: 0`).
  - 27,105 layout probes in 300 programs, all agreeing with official;
  - 204 corpus programs;
  - 300 generated semantic programs;
  - 2,100 generated scalar programs;
  - 400 ABI programs;
  - 700 OIR programs (500 scalar, 200 memory);
  - three encoder runs;
  - unwind;
  - 60,000 fuzz mutations.

  Every comparison covers official, the interpreter, Cranelift, native and native-baseline
  wherever the path exists.
- **12 defects were found and fixed** (§12, `docs/M3B-PROGRESS.md`). Four were
  miscompilations:
  - the native float store, latent since M2;
  - native multi-result calls;
  - the alignment-16 register pair;
  - the silent truncation of types too large for OIR's 32-bit sizes (a 1 TiB array became
    an 8-byte stack slot).

  Each has a regression test. **No known miscompilation remains in the supported subset.**
- **Performance** (§15–19, AC power) [V]:
  - **End to end on aggregate-heavy code** (A3: 91,184 lines, 685,923 OIR instructions,
    33% of them memory operations), `vili build --backend native` takes **202 ms**, against
    2,134 ms for official `-o:none`: 10.6× on this workload. Peak RSS is 119 MB against
    567 MB.
  - **The native backend** costs **46 ns per OIR instruction** on A3, about 24× less than
    Cranelift.
  - **Generated code** from native is faster than official `-o:none` on 4 of the 5 aggregate
    runtime programs (1.4–3.2×). It is 7% slower on the fifth, and 6–39% slower than
    Cranelift on all five.
  - **Measured regression:** on the unchanged M2 scalar workloads, the M3B frontend
    executes 21.7% more instructions than M3A (S5: 835M → 1,017M). End to end, S5 takes
    103 → 115 ms with native. The generated code is byte-identical (§15).
  - **The 10.6× figure does not compare equal work.** The official compiler also compiles
    and links `base:runtime`, builds type information and supports the whole language.
    Vili compiles the subset in subset mode, with no runtime. The figure is not a claim
    that Vili is faster than Odin (see the correction in §15). M2's 12.9× is a different
    measurement: native versus Cranelift backend time on identical OIR.
- **Decisions for you** (§26):
  - switching the default backend to native;
  - the 2 GiB type limit;
  - recording the recursive-type divergence instead of reproducing it;
  - the M4 scope.

## 2. Supported language features

All features below are verified against official dev-2026-12 by the corpus (`tests/odin/
run/300–325`, `package/`), by `difftest sem`, and by `difftest layout` [V].

| Area | Supported |
|---|---|
| Pointers | `^T`, `&x`, `p^`, `nil`, `rawptr`, multi-pointers `[^]T` with indexing, `uintptr` ↔ pointer, `rawptr` conversions; addressable locals and globals; pointers to fields and elements |
| Arrays | `[N]T`, nested arrays, positional, indexed and `[?]` literals, copies, `len`, constant-index checks at compile time, run-time bounds checks (trap), `for v, i in a`, `for &v in a` |
| Slices | `[]T`, slicing arrays, slices and strings (`a[lo:hi]`, open bounds), writes through slices, `len`, iteration by value and by reference, slice-bounds checks |
| Strings | literals, indexing, slicing, `len`, `==`/`<`/…, `switch` on strings, constant concatenation |
| Structs | literals (positional and named), nested and anonymous structs, field access through pointers, `#packed`, `#align(N)`, `#raw_union`, assignment and copies, `offset_of` |
| Unions | tagged unions, `#no_nil`, `#shared_nil`, `#align`, maybe-pointer unions, type switches, `.(T)` (trapping and `v, ok` forms) |
| Enums | explicit underlying type and values, conversions, complete `switch` checking |
| Distinct | nominal identity; conversions to and from the base type |
| bit_set | over enums and ranges, explicit underlying types up to 64 bits, `|` `&` `~` `-` `&~` `+`, `in`, `not_in`, subset comparisons, `card` |
| Procedures | procedure groups (package-level), multiple results, named results with bare `return`, `_` targets, aggregate parameters and results (registers, stack, indirect, `sret`), the Odin convention with a trailing `context` pointer |
| `defer` | LIFO at every scope exit: fallthrough, `return`, `break`, `continue`, labelled `break`; runs after return values are evaluated |
| Builtins | `size_of`, `align_of`, `offset_of`, `len`, `card`, `transmute` (equal sizes) |
| Packages | a directory of `.odin` files forming one package (minimal; see §21) |

The subset mode of M1 remains: Vili emits a C `main`, and there is no `base:runtime`.
`context` is a null pointer created by the subset-mode entry point and forwarded as the last
argument of every Odin-convention call. **Vili does not claim context compatibility**: real
context initialization is M4 work.

## 3. Remaining unsupported features

Each is refused with an `[unsupported]` diagnostic (the corpus checks 13 representative
programs).

| Area | Not supported yet | Why / milestone |
|---|---|---|
| Runtime-backed | `context` contents, `assert`/panics through the runtime, dynamic arrays, maps, `any`, type info, `fmt` | needs `base:runtime` (M4) |
| Strings | rune iteration (`for r in s`), `cstring` variables and results | runtime/UTF-8 decoding (M4) |
| Packages | `import`, collections, other packages, build tags, `#+` file tags, OS/arch-suffixed files | M4 (runtime packages) |
| Types | enumerated arrays, bit_sets over 64 bits, `i128`/`u128`, `#soa`, matrices, SIMD, polymorphic types and parameters, procedure types and values, types over 2 GiB | M4–M8 |
| Procedures | Odin variadics, default parameters, named arguments, nested procedures, indirect calls, `-> !` | M4–M5 |
| Statements | `when`, `using`, `or_else`/`or_return`, `for e in Enum`, enum ranges in `case` | M4–M5 |
| Globals | non-constant (compound-literal) initializers | M4 (static initialization) |

## 4. Type layout architecture

- **Code**: `crates/vili/src/types/layout.rs`, a reimplementation of upstream
  `type_size_of_internal`, `type_align_of_internal`, `type_set_offsets_of`,
  `union_tag_size` and `is_type_union_maybe_pointer` (zlib, attributed in
  `docs/PROVENANCE.md`).
- **Memoization**: layouts are computed per `TypeId` on demand and memoized in the
  `TypeTable`, so each type is laid out once per compilation.
- **Recursion**:
  - recursion through pointers, slices and procedures is allowed, because those have fixed
    sizes;
  - by-value cycles are detected with an in-progress stack and reported at the first
    declared type, as upstream.
- **Size limit**:
  - types above 2^31 − 1 bytes are refused, because OIR sizes and offsets are 32-bit;
  - array sizes are computed in 128-bit arithmetic;
  - a final checker pass verifies every variable's and expression's type.

  Before this fix, a 1 TiB local array silently became an 8-byte slot. The official compiler
  instead wraps its 64-bit size arithmetic, printing negative `size_of` values or failing
  an assertion in its LLVM backend (`m3/robustness-probes/size-overflow/`).
- **Validation**: `difftest layout` generates programs of 20–29 random types:
  - structs with packed, aligned and raw-union variants;
  - unions with no_nil, shared_nil and align variants;
  - enums;
  - bit_sets;
  - distinct types;
  - arrays of any of these.

  It prints `size_of`, `align_of` and every `offset_of`, and round-trips values through
  procedures (identity, field swaps, multi-result returns). It compares the official
  compiler, the interpreter and all three backends (§10).

## 5. Shared ABI-lowering architecture

**One component.** `abi::lower_sig(types, params, results, Mode)` turns a source signature
into an OIR `Sig` of scalar parameters, plus a description of how each source parameter
maps onto them:
- register parts;
- filler parameters;
- an indirect address;
- `sret`;
- the order of multiple results.

The checker runs it once per procedure and stores the result in `ProcInfo::abi`. Lowering
uses it for both definitions and calls. Backends never see aggregates, and no backend type
reaches the frontend.

**Rules (Apple arm64; full table and evidence in `docs/ABI.md`):**
- Scalars go in the next register of their class, then on the stack at natural size and
  alignment (Apple packs stack arguments).
- An HFA (1–4 members of one float type) goes in consecutive SIMD registers, or entirely
  on the stack.
- Other aggregates of at most 16 bytes go in one or two general registers, with **no
  even-pair rounding on Darwin even at alignment 16**, or entirely on the stack, 16-byte
  aligned there for alignment 16. Evidence: clang output in `m3/abi-probes/a16*`.
- "Entirely on the stack" is expressed as filler parameters that use up the remaining
  registers (AAPCS64 C.11/C.13). The backends therefore need nothing beyond plain scalar
  assignment.
- Larger aggregates are passed by address; larger results go through x8 (`sret`).

**`Mode::C` vs `Mode::Odin`.** They differ only where the official compiler differs from
clang:
- in Odin mode, small stack aggregates are `iN`;
- Odin-mode large parameters are passed by address with no copy (parameters are
  immutable);
- Odin mode appends a trailing `context` pointer;
- Odin mode returns several results as a tuple, in registers when it fits, otherwise
  through out-pointers.

Evidence for the Odin mode: `m3/abi-probes/cc_probe.odin` and the official compiler's LLVM
`define` lines.

**Caller and callee responsibilities:**
- the caller extends narrow arguments and makes the copy for C-mode indirect arguments;
- the callee extends narrow results (the C convention, which official F1 violates);
- the `sret` buffer belongs to the caller.

**Tests:**
- `abi.rs` unit tests, including register exhaustion and the alignment-16 cases;
- `tests/odin/abi/abi_aggregates.*`, a C object and an Odin program calling in both
  directions;
- `difftest abi` (§11).

## 6. New OIR memory operations

Specified in `docs/OIR-MEMORY.md`, covering lifetime, alignment, address representation,
copy semantics, aliasing, validity and initialization.

| Operation | Meaning |
|---|---|
| `SlotAddr s` | address of stack slot `s` (size and alignment declared per function; contents undefined at entry) |
| `StaticAddr s`, `DataAddr d` | address of a writable static or of read-only data |
| `PtrAdd ptr, idx, scale, off` | `ptr + idx*scale + off`, wrapping |
| `Load ty [ptr+off]`, `Store ty [ptr+off], v` | typed access, any alignment |
| `MemCopy dst, src, n`, `MemZero dst, n` | aggregate copy (overlap is invalid) and zeroing |
| `BoundsCheck idx, len`, `SliceCheck lo, hi, len` | trap unless in range (unsigned) |
| `CallResult k`, `RetN`, `Sig::sret` | multiple results and indirect results |

For each instruction:
1. semantics are documented;
2. the verifier checks ids, types and size limits;
3. the interpreter implements it;
4. the native backend implements it;
5. Cranelift implements it;
6. differential tests (`oirmem`, `sem`, `layout`, corpus) cover it;
7. there are regression tests for the defects found.

The existing Verified-OIR boundary is unchanged: backends accept only `verify::Verified`
modules.

## 7. Native backend implementation details

Full detail is in `docs/NATIVE-BACKEND.md` §2 and §10.
- **Slot addresses** are rematerialized in Fast mode. They cost no register and fold into
  sp-relative `ldr`/`str`, using scaled `imm12` or signed `imm9` offsets.
- **`PtrAdd`** folds constant indices into the offset. Other indices use `add` with
  `lsl #log2(scale)`, or `madd`.
- **`MemCopy`/`MemZero`** are unrolled inline up to 128 bytes. Above that, an inline 16-byte
  `ldp`/`stp` loop. No library calls.
- **Checks** compare and branch to one shared `brk #1` per function (SIGTRAP, like the
  official compiler).
- **Multiple results** come from x1–x7 and v1–v7 as `abi.rs` assigns them. Values defined by
  multi-result calls take no register hints (defect 4); `sret` goes in x8.
- **Two native defects were fixed** (§12): the float-store base clobber, latent since M2,
  and multi-result hints.
- The crate keeps `#![forbid(unsafe_code)]`.

## 8. Cranelift implementation details

- **Slots** are `ExplicitSlot` stack slots carrying the declared alignment.
- **Statics** are `cranelift-module` data objects with data and function relocations.
- **Loads and stores** use plain `MemFlags`, so unaligned access is allowed.
- **`MemCopy`/`MemZero`** use inline 8/4/2/1-byte chunks up to 128 bytes, then
  `call_memmove`/`call_memset`. This is the one place where Cranelift output calls libc.
- **`sret`** is `ArgumentPurpose::StructReturn` (x8). Multiple results use Cranelift's
  multi-value returns, in the registers the shared ABI assigns.
- **Checks and `Unreachable`** use `debugtrap`, then `trap`. They now give SIGTRAP like
  native and official (defect 5).
- Cranelift remains a temporary reference backend (D2a). It shares only `abi.rs` with
  native, so agreement between the two backends alone is never taken as ABI evidence:
  §11 compares against clang and official.

## 9. Interpreter memory model

The interpreter is the reference for OIR semantics (`docs/OIR-MEMORY.md`).
- **Pointers** encode an object number and a biased offset, so null is 0.
- **Objects** are data, statics and per-call stack slots that are never reused. Every
  object has bounds, a per-byte initialization map, and a liveness flag.
- **Invalid accesses stop the run** with a named trap: null, out of bounds, dead object
  (use after return), write to read-only data, uninitialized read, or overlapping copy.
- **Traps on `BoundsCheck`/`SliceCheck`** match the native and official behaviour.
- **Address-dependent programs** (output that depends on numeric addresses) cannot be
  compared with native code. The generators never produce them, and this is documented.
- **Unsupported oracle path:** the interpreter cannot call arbitrary C functions. It
  supports `printf`, `puts`, `putchar`, `exit` and `fflush`. Programs calling other C
  functions (the ABI matrix, the runtime benchmarks' `bench_n`) are compared across official
  and the backends only, and the harness says so.

## 10. Type-layout probe results

`difftest layout 300 2026` [V]: **300/300 programs, 27,105 probes**.
- **Per program**: 20–29 random types (as listed in §4), with size, alignment and every
  field offset printed for each.
- **Value round trips**: identity procedures, field-swapping procedures and multi-result
  procedures.
- **Compared**: the official compiler, the interpreter, Cranelift, native and native-baseline.
- **Found two defects**, both fixed with regression tests:
  - the native float store (a SIGSEGV);
  - `union{rawptr}` laid out at 16 bytes instead of 8.
- **Not inflated by repetition**: every program draws new random type shapes, nesting and
  attributes.

Final-run result: 300 passed, 0 failed, 27,105 probes.

## 11. Randomized scalar and aggregate ABI results

`difftest abi 400 77` [V] extends the M2 scalar matrix.
- **Per program**: 4 Odin→C and 3 C→Odin aggregate cases, plus the scalar cases.
- **Aggregates** are random structs of scalars, arrays and nested structs, some `#packed`,
  some `#align(16)`.
- **Signatures** mix scalar and aggregate parameters past register exhaustion, and include
  HFAs, indirect results and callbacks (C calling Odin back).
- **Checks on both sides**: layouts are checked against C `sizeof`/`offsetof`. The C callee
  clobbers its aggregate parameters, and the caller rechecks its locals (copy semantics).
- **Optimization levels**: the C side is compiled at -O0, -O1, -O2 or -Os, rotating by seed.

| Result | Count |
|---|---:|
| Programs passing on every Vili backend (native, native-baseline, Cranelift) | 400/400 |
| Programs where only the official compiler fails checks | 51 |

All 51 official-only failures trace to the two known deviations:
- **F1 (M2)**: narrow unsigned results from exported `proc "c"` are not zero-extended.
- **F2 (new in M3B)**: small (≤ 8-byte, non-HFA) aggregates in `proc "c"` signatures are
  lowered as `iN`.
  - Official IR: `declare i64 @take(..., i8 signext, i8, i8 signext, i32)`.
  - Clang: `(..., i8 signext, i64, i8 signext, i64)`.
  - Stack offsets: clang 0/8/16/24, official 0/1/2/4.
  - Evidence: `m3/abi-probes/small-agg-stack/`.

The harness tolerates these failures for the official build only, and only for the checks
the deviations predict (`stack_suspects`). Vili follows clang.

## 12. Differential testing results

| Suite | Seeds / size | Result |
|---|---|---|
| Corpus: run (112), abi (5), reject (67), unsupported (13), package (7) | — | 204/204 |
| `difftest sem` (new) | 300 programs, seed 2026 | 300/300 |
| `difftest gen` (M2 scalar generator) | 2,100 programs of 40 statements, seed 2026 | 2,100/2,100 |
| `difftest oir` (scalar OIR) | 500 modules (288,022 instructions), seed 99 | 500/500 |
| `difftest oirmem` (memory OIR, multi-result, `sret`) | 200 modules (207,356 instructions), seed 7 | 200/200 |

Also in the final run: 49 Rust unit and integration tests in 16 test binaries, the
frontend-only and native-only test configurations, and the seven M2 `bench-check`
workloads (100,000 OIR instructions each), where every backend matches the interpreter.

**Run programs** compare official, the interpreter and every backend. **Reject programs**
compare the diagnostic position and category; for packages, the file as well.

**`difftest sem`** generates programs from parameterized snippets:
- pointer aliasing;
- slices aliasing arrays;
- strings;
- procedure groups;
- multiple results;
- `defer` across `return`, `break` and `continue`;
- evaluation order (side-effecting calls in operands, arguments, literals and multiple
  assignment);
- addressable globals;
- value semantics of copies;
- conversions;
- enums and bit_sets.

Each snippet kind appears in 200 or more of 330 programs. Every index is in range and every
value is defined, so outputs never depend on unspecified behaviour.

**Defects found by differential testing in M3B**, all fixed with regression tests:
1. **Darwin alignment-16 pairs** in `abi.rs` (miscompile; ABI corpus).
2. **Native float-store base clobber** (miscompile, latent since M2; `layout`).
3. **`union{rawptr}` size** (wrong layout; `layout`).
4. **Native multi-result register hint** (miscompile; `oirmem`, 19/200 failing).
5. **Cranelift trap signal** (SIGILL instead of SIGTRAP).
6. **Interpreter `fflush`**.
7. **Five diagnostic positions or categories.**
8. **Silent truncation of types too large for 32-bit OIR sizes** (miscompile; robustness
   probes).
9. **bit_set `+` rejected** (found by benchmark RA5).
10. **Six robustness diagnostics.**
11. **`for e in Enum` category.**
12. **Two slots for zero-initialized aggregates** (frame size).

Details: `docs/M3B-PROGRESS.md`.

## 13. Instruction encoder validation

The `enc` suite is unchanged from M2: three runs of 30,000 random encodings each, compared
against `llvm-mc` and clang's assembler. Final run: 0 failures in all three. Seeds 1, 2 and 3 gave 28,742, 28,702 and 28,692
valid instructions; 942, 1,007 and 1,004 invalid encodings rejected by both tools; and 72,
61 and 76 unpredictable pair forms rejected by policy.

The M3B memory lowering uses existing encoder forms plus the 16-byte `ldp`/`stp`
post-index loop:
- the random `enc` validation checks `ldp`/`stp` with X or D registers in post-index,
  pre-index and offset forms, so the loop's encodings are covered;
- its execution is covered by the >128-byte copies in `sem`, `layout` and `oirmem`;
- `difftest unwind` still passes (3 backends).

## 14. Fuzzing and robustness results

- **Mutation fuzzing** (`difftest fuzz 60000 77`): **0 failures** over 60,000 mutated
  inputs. 1,902 of them were accepted by the checker, then verified and compiled by every
  backend. There were 217 seeds: the 197 single-file corpus programs (`run`, `reject`,
  `unsupported`, `abi`), including every M3B program, plus 20 generated programs. The
  mutations therefore reach the new syntax and types. Package directories are not seeds.
- **Robustness probes**, each compared with the official compiler for position and
  category, now reject tests:
  - recursive value types, direct and mutual;
  - recursion through pointers and slices (accepted; `run/323`);
  - array counts ≥ 2^60 and negative counts;
  - `#packed` + `#align` and non-power-of-two `#align`;
  - pointer arithmetic on `^T`;
  - dereferencing a non-pointer;
  - invalid struct-to-int and pointer-to-int casts;
  - pointer type mismatches;
  - bit_set ranges over 128 bits.
- **Large objects**:
  - types over 2^31 − 1 bytes are refused (defect 8);
  - frames of 16 MiB or more are refused by native, as in M3A;
  - a 16 MiB local overflows the 8 MiB main-thread stack under official and Cranelift
    alike (SIGSEGV) — consistent behaviour, recorded.
- **Malformed OIR memory instructions**: `crates/oir/tests/verify_negative.rs`.
- **Branch distance and register pressure**: the M3A boundary tests
  (`crates/codegen_native/tests/limits.rs`, `regalloc.rs`) still pass. Aggregate-heavy
  register pressure is exercised by `sem`, `layout` and the A3 workload.
- **Workspace configurations**: default, native-only, Cranelift-enabled and frontend-only
  builds are each clippy-clean and tested. The native-only dependency graph and
  deterministic object output are verified (§20).

## 15. Compilation performance

**Setup** [V]:
- 2026-12-14, 19:06–19:35, AC power, no thermal warnings before or after any section.
- Driver: `m3/bench/m3b_timed.sh`.
- Binaries frozen in `work/m3a-bin` and `work/m3b-bin`:
  - M3A `vili` `cebe93fc…`, `difftest` `9c24fec2…`;
  - M3B `vili` `d0533c5e…`, `difftest` `d42e4fe1…`.
- hyperfine 2.0.0 (`-N`, 3 warmups; 10 runs, or 5 for A3).
- In-process phase timings come from `difftest frontend` and `difftest bench`: 5–50
  repetitions per process, 5 processes for the frontend, and the counting allocator.
- Retry rule: a cell with CV > 5% was re-run at most twice, with all runs pooled and kept.
- Raw data: `m3/results/m3b-timed/`, `m3/results/frontend/`, `m3/results/m3b-bench/raw/`,
  and the log `m3/results/m3b-timed.log`.

**Aggregate workloads** (new): A1/A2/A3 are `difftest sem-emit` 50/500/5000 with seed 3.
These are 899, 9,406 and 91,184 lines; 108, 946 and 9,807 procedures; and 7,051, 67,985 and
685,923 OIR instructions. On A3, 224,534 (32.7%) of the OIR instructions are memory
operations:
- 62,687 slot addresses;
- 37,388 integer loads;
- 29,457 `ptr.add`;
- 27,465 integer stores;
- 9,703 bounds checks;
- 8,848 copies and 4,490 zeroings.

All five builds of A3 print identical output.

**End to end on aggregate code** (`build` to a linked executable; median, CV in brackets):

| | A1 | A2 | A3 |
|---|---:|---:|---:|
| official `-o:none` | 103.0 ms (2.2%) | 286.4 ms (1.3%) | 2,133.9 ms (0.5%) |
| official `-o:minimal` | 98.3 ms (0.8%) | 255.6 ms (0.4%) | 1,844.7 ms (0.4%) |
| vili native | **33.8 ms** (0.7%) | **48.5 ms** (2.3%) | **202.0 ms** (0.7%) |
| vili native-baseline | 33.8 ms (1.2%) | 49.6 ms (1.2%) | 218.7 ms (0.2%) |
| vili cranelift | 41.6 ms (0.7%) | 119.6 ms (1.6%) | 919.8 ms (1.4%) |
| native vs official `-o:none` | 3.0× | 5.9× | 10.6× |
| Instructions retired, native / official `-o:none` | 45M / 1,172M | 256M / 3,455M | 2,413M / 26,485M |

**Where the time goes**, A3 with `vili build --backend native`, from Vili's own phase
timers in the same runs:

| Phase | ms |
|---|---:|
| startup | 2.9 |
| read | 1.5 |
| parse | 29.4 |
| check | 45.0 |
| lower | 42.2 |
| verify | 5.2 |
| codegen (native) | 33.6 (native-baseline 46.8, cranelift 750.0) |
| write object | 0.8 |
| link (`clang`/`ld`) | 37.3 |

Parsing, checking and lowering are now 58% of the native build. Linking is a nearly
constant ~30–37 ms, which dominates A1. Type layout is computed lazily inside `check` and
is not timed separately. It cannot be separated without new instrumentation, so it is
reported as part of check.

**Frontend alone** (in process: lex → verified OIR):

| | A1 | A2 | A3 |
|---|---:|---:|---:|
| Median | 1.36 ms (CV 4.7%) | 10.50 ms (0.7%) | 114.8 ms (0.2%) |
| Instructions | 17.8M | 174.0M | 1,758.9M |
| Phases (lex / parse / check / lower / verify), ms | 0.13 / 0.34 / 0.53 / 0.42 / 0.06 | 0.98 / 2.53 / 3.99 / 3.57 / 0.41 | 9.43 / 26.56 / 43.06 / 40.19 / 4.79 |

**Backend alone** (OIR → object, ns per OIR instruction, in process):

| | A1 | A2 | A3 |
|---|---:|---:|---:|
| native | 44 (CV 5.3%) | 47 (3.4%) | **46** (0.7%) |
| native-baseline | 111 (11.8%) | 70 (9.9%) | 64 (0.7%) |
| cranelift | 989 (11.8%) | 1,053 (1.1%) | 1,086 (0.2%) |
| Instructions per OIR instruction, A3 | native 754 · baseline 1,073 · cranelift 14,362 | | |

The A1 and A2 baseline cells and the A1 Cranelift cell kept CVs above 5% after two re-runs.
Those runs take 0.3–3 ms per repetition. The A3 cells, under 1%, are the ones relied on.
Native costs 46 ns per instruction on aggregate code, against 30–56 ns on the M2 scalar
workloads: memory operations do not make it slower per instruction.

**M3A vs M3B on the M2 scalar workloads** (the same programs; generated code byte-identical):

| S5 (100k-line scalar synthetic) | M3A build | M3B build | Change |
|---|---:|---:|---:|
| Frontend, in process (median) | 48.4 ms | 57.5 ms | +18.6% |
| Frontend instructions | 835.4M | 1,017.0M | +21.7% |
| … parse / check / lower (M instructions) | 245 / 321 / 235 | 252 / 380 / 345 | +3% / +18% / +47% |
| … allocation calls | 687,560 | 913,095 | +33% |
| `vili build --backend native`, end to end | 103.4 ms | 115.1 ms | +11.3% |
| … instructions retired | 1,169M | 1,369M | +17% |
| `vili build --backend cranelift` | 304.4 ms | 317.4 ms | +4.3% |
| Native backend, ns/OIR instruction (S5) | 30 | 31 | within noise |
| official `-o:none` (same session, control) | 1,142.4 ms | 1,143.8 ms | 0.1% |

**This is a real regression from the M3B language work** [V for the size, E for the
cause]:
- The OIR produced is the same (451,027 instructions in both builds), so the extra cost is
  in the frontend's own work.
- Lowering carries most of it, including 154k more allocations. The likely sources are the per-call ABI argument vectors (`vals`, `flat`, fillers) and the
  aggregate-aware place handling, which scalar code now also goes through.
- The checker's 18% comes from the larger type relation and expression paths.
- It was found during final measurement and not tuned away. Tuning would have required
  re-verification. §25 recommends fixing it first in M4.

The other M2 workloads give the same picture:
- backend ns/instruction for every M2 kind and size is within run-to-run noise between
  the builds (`m3/results/m3b-timed/*/summary.json`);
- S3 and S4 end to end are within 2%;
- every Vili executable is byte-identical between the builds.

**Correction (after M3 acceptance, 2026-12-14).** An earlier version of this paragraph
compared the end-to-end ratio against official Odin with "M2's 12.9×". That was wrong: the
two are different measurements.

| Measurement | What is compared | Figure |
|---|---|---|
| M2 headline (Gate B report) | **Backend only.** Vili's native backend vs Vili's Cranelift backend, on identical verified OIR, geometric mean over 25 workloads | 12.9× |
| M3 end to end, S5 | `vili build --backend native` vs official `odin build -o:none`, **not equal work** | M2 5.8× (202 vs 1,174 ms); M3A 11.0× (103.4 vs 1,142.4 ms); M3B 9.9× (115.1 vs 1,143.8 ms) |
| M3 end to end, A3 | the same comparison on aggregate code, **not equal work** | 10.6× (202.0 vs 2,133.9 ms) |

**Not equal work.** The end-to-end rows are not a speed comparison between compilers. The
official compiler also compiles and links `base:runtime`, builds type information, runs
LLVM and supports the whole language. Vili compiles only the subset, in subset mode, with
no runtime and no debug info. These rows show where Vili's own time goes. An equal-work
comparison needs Vili to compile the same runtime, which is the M4 objective.

**Measurement noise in the M2 backend suite** [V]: at the 10k and 100k sizes, most native
and baseline cells kept CVs of 6–17% after two re-runs (repetitions of 0.6–10 ms). The
1M-instruction cells all have CV ≤ 2% and support the comparisons above. All attempts are
in the raw data and in the log (`retry` lines).

## 16. Generated-code performance

Each program is checked first: every build must print the same output before it is timed
(`m3/bench/runtime/*.odin.body`, iteration count from `BENCH_N`, hyperfine with 2 warmups
and 10 runs; median in ms, CV ≤ 3% in every cell).

| Program | official `-o:none` | official `-o:minimal` | native | native-baseline | cranelift | native vs `-o:none` |
|---|---:|---:|---:|---:|---:|---:|
| RA1_matmul (n=12,000): 8×8 float matrices in fixed arrays | 432 | 682 | 170 | 1,775 | **160** | 2.54× faster |
| RA2_particles (15,000): struct array, slices, procedures by pointer | 279 | **70** | 199 | 927 | 143 | 1.40× faster |
| RA3_strings (250,000): slicing, comparison, `switch` | 497 | 266 | 156 | 1,128 | **123** | 3.19× faster |
| RA4_sort (3,000): insertion sort through slices | 309 | 296 | 145 | 1,031 | **129** | 2.13× faster |
| RA5_bigstruct (8,000,000): 64-byte struct results by value, `defer` | 213 | 193 | 227 | 433 | **184** | 0.94× (6.6% slower) |

The M2 scalar runtime programs R1–R7 give the same times with the M3A and M3B builds, to
within 1% (e.g. R1 67 → 66 ms, R7 117 → 117 ms native), as expected from byte-identical code.

**Reading the results:**
- Native beats official `-o:none` where official's unoptimized LLVM keeps every value in
  memory (RA1, RA3, RA4).
- On RA2 the official compiler's light optimization (`-o:minimal`) wins by 2.8×.
- Native is slower than Cranelift on all five aggregate programs, by 6–39%; RA2 is the
  worst. Profiling was not done [Q]. The frame statistics (§18) suggest the cause:
  aggregate temporaries are copied through stack slots that Cranelift partly removes.
- native-baseline is a reference mode, 2–10× slower than native, as in M2.

## 17. Machine-code size

**Text section bytes** [V] (`size -m`; the official compiler's text includes its runtime,
about 31.0 KB at `-o:none` and 21.7 KB at `-o:minimal`, from the empty program RA0):

| | A1 | A2 | A3 | A3 relative to official `-o:none` without runtime |
|---|---:|---:|---:|---:|
| official `-o:none` | 60,340 | 312,300 | 2,846,492 | 1.00 |
| official `-o:minimal` | 44,328 | 232,644 | 2,118,136 | 0.74 |
| native | 30,584 | 299,936 | 3,019,968 | 1.07 |
| native-baseline | 81,016 | 781,412 | 7,880,708 | 2.80 |
| cranelift | 39,732 | 404,136 | 4,021,916 | 1.43 |

On A3, native code is 7% larger than official `-o:none` and 44% larger than `-o:minimal`.
It is 25% smaller than Cranelift's. A likely contributor [E] is that Cranelift inlines
copies of up to 128 bytes as 8-byte chunks, where native uses 16-byte chunks.

Runtime-program kernels (text minus RA0, so runtime and startup excluded), in bytes:

| | RA1 | RA2 | RA3 | RA4 | RA5 |
|---|---:|---:|---:|---:|---:|
| official `-o:none` | 1,252 | 1,744 | 2,180 | 1,788 | 1,968 |
| native | 1,040 | 1,608 | 1,492 | 1,652 | 1,812 |
| cranelift | 1,100 | 1,548 | 1,224 | 1,516 | 2,188 |

On the M2 scalar workloads, code size is unchanged from M3A: identical bytes.

## 18. Stack-frame behavior

**Static frame statistics** for every program procedure of A3 (9,805 functions,
`m3/bench/frames.py` over `otool -tvV`; `m3/results/m3b-frames.md` and `.json`) [V]:

| Build | Instructions | Stack loads/stores | Share | Frame bytes (sum) | Median | Max |
|---|---:|---:|---:|---:|---:|---:|
| official `-o:none` | 696,906 | 323,322 | 46.4% | 1,130,080 | 64 | 528 |
| official `-o:minimal` | 519,524 | 169,380 | 32.6% | 699,056 | 48 | 336 |
| native | 754,928 | 218,700 | **29.0%** | 1,160,976 | 64 | 576 |
| native-baseline | 1,970,004 | 1,289,967 | 65.5% | 1,561,936 | 112 | 624 |
| cranelift | 1,005,430 | 167,711 | 16.7% | 786,496 | 48 | 448 |

"Stack loads/stores" counts loads and stores addressed from `sp` or `x29`, including
callee-saved saves and restores. Frame bytes are what the prologue allocates.

**Findings:**
- Native frames are about as large as official `-o:none` (median 64 bytes, sum 3% larger),
  with fewer stack accesses (29% of instructions against 46%).
- Cranelift's frames are 32% smaller and it has 23% fewer stack accesses. This is
  consistent with its runtime lead (§16). That it promotes or reuses more aggregate
  temporaries is an inference that was not verified [E].
- **Native gives every OIR slot its own frame space, with no slot reuse between
  non-overlapping lifetimes.** This is the main frame-size opportunity [R, §25].
- One frame defect was fixed in M3B (defect 12): an uninitialized aggregate local used to
  get a zero-filled temporary slot plus its own slot. A 16 MiB local array took a 32 MiB
  frame; now it takes 16 MiB.
- Large frames: native refuses frames of 16 MiB or more (M3A limit, unchanged). A 16 MiB
  local overflows the default 8 MiB main-thread stack under every compiler, official
  included (§14).

For M2 scalar programs, frames are unchanged from M3A (identical code).

## 19. Memory measurements

**Peak RSS and allocation** [V] (RSS from hyperfine/`time -l`; allocations from the
counting allocator):

| | A3 (aggregate) | S5 (scalar), M3A build | S5, M3B build |
|---|---:|---:|---:|
| `vili check`, peak RSS | 115.4 MB | 67.3 MB | 71.5 MB |
| Frontend allocations | 227.0 MB in 1,891,906 calls | 130.9 MB in 687,560 | 142.3 MB in 913,095 |
| Frontend peak footprint | — | 143.5 MB | 146.1 MB |
| `vili build` native, peak RSS | **118.6 MB** | 69.2 MB | 72.3 MB |
| `vili build` native-baseline | 123.1 MB | 71.9 MB | 76.4 MB |
| `vili build` cranelift | 137.4 MB | 70.3 MB | 74.9 MB |
| official `-o:none` build | 567.4 MB | 414.9 MB | 415.4 MB |
| official `-o:minimal` build | 577.2 MB | — | — |

Backend allocation on A3: native 42.8 MB in 58,035 calls, native-baseline 59.8 MB, and
Cranelift 739.6 MB, 17× native.

**Findings:**
- On aggregate code, `vili build --backend native` peaks at 21% of the official compiler's
  RSS.
- The M3B frontend adds 4.2 MB of RSS (+6%) and 8.7% allocated bytes on S5, from the same
  growth described in §15.
- Memory use stays far below the 8 GB machine's limits at these sizes.

## 20. Native-only dependency verification

`m3/verify.sh` steps `tree_native_only` and `native_only_binary` [V]:
- A native-only build (`--no-default-features --features native`) depends only on `oir` and
  `object`, plus `object`'s permissive dependencies. There is no `cranelift-*`, `regalloc2`,
  `gimli`, `wasmtime-*` or LLVM crate.
- The native-only binary lists `native` and `native-baseline` and builds and runs a corpus
  program. It refuses `--backend cranelift` with an explicit error; there is no silent
  fallback.
- Final run: both steps passed; the dependency check found no forbidden crate.

## 21. Compatibility limitations

- **Subset only** (§2–3), single package. In multi-file packages:
  - `import` is unsupported;
  - OS/arch-suffixed files are refused rather than selected;
  - `foreign import` names are file-scoped, as upstream.
- **`context`** is a placeholder null pointer.
- **No runtime**: bounds-check and assertion failures trap with `brk #1` instead of printing
  the runtime's message. Official also traps (SIGTRAP) but prints a message first. The tests
  compare the output before the trap and the signal.
- **Intentional divergences from official:**
  - Vili rejects recursive types that upstream irregularly accepts (`T :: []T`);
  - types over 2 GiB are refused;
  - bit_set ranges whose width overflows i64 are refused (upstream accepts them through
    overflow).
- **Official ABI bugs are not reproduced:** F1 and F2 in C-convention code.
- **Diagnostics** match official in position and category, not always in wording.
- **No DWARF.** macOS arm64 only.

## 22. Deviations from the approved plan

1. **One combined M3 report** at your request ("make an entire m3 report"). The M3A report
   stays as written, and the brief's M3A/M3B separation is kept as Parts I and II.
2. **Stage order.** Test generators were extended alongside each feature rather than
   strictly before it. `layout`, `sem` and the aggregate ABI matrix came after the first
   implementations of their features, and they found defects in those implementations
   (§12).
3. **The default backend stayed Cranelift during M3B.** The M3A report recommended
   switching at the start of M3B, but the switch changes user-visible behaviour, so it was
   left for your approval (§26). You approved it after review, and it is now done (see the
   update at the top).
4. **Minimal multi-file support** came late in Stage H. The final verification was
   therefore restarted after it, and once more after the bit_set fix. The partial runs are
   kept in `m3/results/m3-verification-attempt-pre-bitset*`.
5. **Not done:**
   - `-export-semantics` comparison of checker output (an M3 acceptance item in the
     original roadmap). Checker results are compared indirectly through run, reject and
     layout outputs.
   - Coverage-guided fuzzing and LLVM 22 reference measurements (both optional per the
     brief).
6. **Benchmark harness fix during the timed run.** The aggregate suite's end-to-end section
   crashed: my wrapper read hyperfine 1's JSON field `times`, while hyperfine 2 writes
   `measurements`. The frontend and backend sections had already completed. After the fix,
   only the e2e and runtime sections were re-run, immediately after, on AC power with the
   same binaries (19:30–19:35). Both runs are in `m3/results/m3b-timed.log`.
   `m3/bench/frames.py` was added for item 18.
7. **Benchmarks** use the M3A build as the baseline for the M2 scalar workloads (§15). The
   aggregate workloads compare against official only, because M3A cannot compile them.

## 23. Architecture and maintainability assessment

- **Code size** (non-blank lines of Rust, `src/` only):

  | Crate | M2 (`af4fe1b`) | M3 |
  |---|---:|---:|
  | vili | 6,103 | 12,332 |
  | oir | 1,317 | 2,108 |
  | codegen_native | 2,527 | 3,375 |
  | codegen_cranelift | 383 | 532 |
  | difftest | 4,208 | 6,222 |

  Frontend growth is concentrated where the language grew:
  - the checker modules;
  - lowering (`lower.rs`, now about 2,450 lines, the largest file);
  - `abi.rs`;
  - `types/`.
- **Boundaries held:**
  - aggregates never reach the backends;
  - ABI decisions live in one module;
  - layout is pure and memoized;
  - OIR stays backend-neutral (no machine registers or ABI classes).
- **Technical debt** [R]:
  - **`lower.rs`** should be split (aggregates, calls/ABI, control flow) before M4 adds
    runtime calls.
  - **Lowering cannot fail**, so a frontend gap would become an internal panic rather than
    a diagnostic. The size check (defect 8) shows the pattern; M4 should make lowering
    return errors.
  - **Spans** are offsets into concatenated package text; incremental compilation will want
    file-relative spans.
  - **String-literal symbol names** are order-based (`main.$strN`).
  - **Native Baseline mode** produces 2.6× Fast mode's code on aggregates. It is a
    reference mode, but it now dominates test time.

## 24. Incremental compilation readiness

Design only; **nothing is implemented** and no incremental claim is made. See
[docs/INCREMENTAL-READINESS.md](../../docs/INCREMENTAL-READINESS.md), which extends the M3A
design to M3B:
- **Keys.** Only content hashes and (package, name) pairs may be persistent keys. Arena ids,
  `TypeId`, `Sym` and spans are transient.
- **Artifacts covered:**
  - source files and packages;
  - symbols;
  - types;
  - signatures;
  - ABI lowering;
  - bodies;
  - global data;
  - layouts;
  - machine code;
  - relocations.
- **Invalidation table** for changes to:
  - procedure bodies and signatures;
  - constants;
  - layouts;
  - imported declarations;
  - files;
  - settings;
  - target ABI;
  - stage versions.

  A layout change propagates through by-value containment to signatures (ABI lowering),
  bodies (OIR offsets) and statics.
- **Dependency edges.** `check::resolve_sym` and the checker's side tables (`idents`,
  `calls`, `selections`) are where the edges are known.
- **Gaps found** while writing the design:
  - string-literal data symbols are named by first occurrence;
  - spans move across files.

## 25. Recommendations for M4

[R], in order:
1. **Switch the default backend to native** before M4.
   - Native passes every M3 suite on the same footing as Cranelift. Native-only builds
     already default to it, and there is no fallback.
   - Trade-off, measured: A3 builds 4.6× faster end to end (202 vs 920 ms), but its code
     runs 6–39% slower than Cranelift's on the aggregate programs (§16). It is still faster
     than official `-o:none` on 4 of 5.
2. **Fix the M3B frontend regression first** (§15): +21.7% instructions on scalar code,
   mostly allocation in call lowering. The target is to return to M3A's S5 frontend cost
   (835M instructions) with unchanged output, measured by `m3/bench/frontend.py`.
3. **Compile `base:runtime` unmodified** (the M4 objective). The prerequisites the M3B work
   exposed:
   - `import` and multi-package resolution, including collections (`base:`, `core:`);
   - `when` and build-tag file selection, replacing today's refusal of suffixed files;
   - `#config`/`#defined`;
   - initialization order with non-constant global initializers;
   - `@(init)`/`@(fini)`;
   - procedure values and indirect calls (the runtime's allocators, `context` procedures);
   - `any` and type info;
   - `cstring` variables;
   - rune iteration;
   - basic polymorphism.
4. **Replace the placeholder `context`** with the runtime's real context, then test the
   Odin-convention context pointer end to end (today only the ABI position is verified).
5. **Make lowering fallible** and split `lower.rs` (§23).
6. **Runtime error messages:** bounds-check and assertion failures through the runtime's
   procedures, so output matches official before the trap.
7. **Extend `difftest sem`** with each new feature, and add an `-export-semantics`
   comparison for checker results once packages exist.
8. **Native code quality** for aggregates (§16–18), measured, not assumed:
   - stack-slot reuse between non-overlapping lifetimes (frames today are as large as
     official `-o:none`'s, 48% larger than Cranelift's);
   - copy elision for aggregate temporaries;
   - pass-through of large arguments without temporaries.

   First, profile RA2 (39% behind Cranelift) to confirm where the time goes.

## 26. Decisions requiring your approval

1. **Default backend → native** (recommended; §25.1): about 4.6× faster builds on
   aggregate code, against 6–39% slower generated code than Cranelift there. **Approved
   and done** after review.
2. **2 GiB type limit**: keep refusing larger types (32-bit OIR sizes), or widen OIR sizes
   and offsets to 64 bits in M4. [R]: keep the limit until a real program needs more.
3. **Recursive-type divergence**: keep rejecting `T :: []T`-style declarations that
   upstream accepts irregularly, or reproduce upstream's exact behaviour. [R]: keep
   rejecting and revisit with the runtime work.
4. **Report the official deviations upstream?** F1 and F2 are C-ABI violations in official
   dev-2026-12. Reporting them would be an outward-facing action, and nothing has been
   sent.
5. **M4 scope** as in §25.2, and approval to begin M4.
6. **Commits**: the M3 work is uncommitted. Approve a commit (or a series) when you have
   reviewed it.

## 27. Reproduction commands and raw evidence

| What | Command | Evidence |
|---|---|---|
| Full verification | `VERIFY_OUT=m3/results/m3-verification bash m3/verify.sh` | `m3/results/m3-verification/`, `m3/results/m3-verification.log` |
| Corpus | `target/release/difftest corpus` | `tests/odin/{run,abi,reject,unsupported,package}` |
| Layout probes | `difftest layout 300 2026` | `m3/results/layout-300-2026.txt`; reproducers in `work/difftest/layout/` |
| Semantic programs | `difftest sem 300 2026` | `m3/results/sem-300-2026.txt`; programs in `work/difftest/sem/` |
| ABI matrix | `difftest abi 400 77` | `m3/results/abi-400-77.txt` |
| OIR memory | `difftest oirmem 200 7` | verification log |
| ABI probes | commands in `m3/abi-probes/small-agg-stack/RESULT.md`; `odin build cc_probe.odin -file -o:none -build-mode:llvm-ir` (header of `cc_probe-signatures.txt`) | `m3/abi-probes/` (`a16*`, `cc_probe*`, `small-agg-stack/`) |
| Size-overflow probes | `m3/robustness-probes/size-overflow/RESULT.txt` | — |
| Benchmarks | `bash m3/bench/m3b_timed.sh` (AC power) | `m3/results/m3b-timed/`, `m3/results/frontend/{m3a-build-2,m3b-build}`, `m3/results/m3b-bench/`, `m3/results/m3b-timed.log` |
| Frame statistics | `python3 -I m3/bench/frames.py LABEL=EXE ...` | `m3/results/m3b-frames.md` |

**Toolchain:**
- rustc 1.100.1 (`20ddd0171`);
- Apple clang 21.0.0 (clang-2100.4.1.1);
- `ld` ld-27106.1;
- official Odin dev-2026-12 (`709b1cf`);
- hyperfine 2.0.0;
- `llvm-mc` 22.1.8 (test-only).

**Machine:** MacBook Air M2 (8 GB), macOS 27.2.1 (26B131).
