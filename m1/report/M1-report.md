# M1 report: minimal end-to-end compiler (subset)

Date: 2026-12-13. Machine: MacBook Air M2, 8 GB, macOS 27.2.1, on AC power, no thermal warnings. Reference compiler: official Odin `dev-2026-12` (`709b1cf`), release binary. Toolchain: rustc 1.100.1, Apple clang 21.0.0, Cranelift 0.138.1.

Detailed records: [`docs/M1-PROGRESS.md`](../../docs/M1-PROGRESS.md) (features, decisions, limitations), [`docs/M1-SUBSET.md`](../../docs/M1-SUBSET.md) (language contract), [`docs/PROVENANCE.md`](../../docs/PROVENANCE.md) (licensing). Nothing has been committed or published.

## 1. Implementation summary

All eleven M1 items are implemented and working end to end on Apple Silicon macOS:

| # | Item | Status |
|---|---|---|
| 1 | Original Rust lexer | Done; upstream semicolon-insertion rules |
| 2 | Parser | Done; recursive descent; rejects out-of-subset syntax as `unsupported` |
| 3 | Minimal package and symbol resolution | Done; single package, order-independent declarations, cycle detection, foreign blocks |
| 4 | Semantic analysis and type checking | Done; exact big-integer/rational constants as upstream; diagnostics at upstream positions |
| 5 | Backend-neutral OIR | Done; no Cranelift types; deterministic text form |
| 6 | OIR verification and interpretation | Done; verifier runs before every backend; interpreter is a reference executor |
| 7 | Temporary Cranelift backend | Done; isolated in one crate, removable by feature flag |
| 8 | ARM64 Mach-O objects | Done (`cranelift-object`) |
| 9 | Linking through Apple's toolchain | Done (`clang` → Apple ld; ad-hoc signed) |
| 10 | Executable generation and execution | Done |
| 11 | Differential testing against official Odin | Done: corpus, random program generator, fuzzer |

Size: about 8,000 non-blank lines of Rust (odinc 5,700; oir 1,200; codegen_cranelift 350; difftest 900), 128 corpus programs, 4 C ABI pairs. Unsafe code exists only in `crates/odinc/src/sys.rs` (libc and resource accounting), with a written justification.

## 2. Repository architecture

```
Cargo.toml              workspace (edition 2024; unsafe_code = "deny"; Cranelift pinned =0.138.1)
crates/oir/             backend-neutral IR: types, printer, verifier, interpreter   (depends on nothing)
crates/codegen_cranelift/  temporary backend: OIR → Mach-O object                    (depends on oir)
crates/odinc/           frontend, lowering, interpreter host, driver binary         (oir; backend behind feature "cranelift")
crates/difftest/        differential harness, program generator, fuzzer            (drives odinc + official odin)
tests/odin/{run,reject,unsupported,abi}/   corpus (expected results never stored)
docs/                   subset contract, progress record, provenance
m1/bench/bench.py       benchmark driver; m1/results/ raw data and summary
```

Data flow: source → tokens → AST (dense `u32` expression ids) → check tables (types, constants, symbols, call targets, all indexed by id) → OIR module (functions refer to each other by symbol name only) → verifier → interpreter or Cranelift → object → clang/ld.

Boundaries chosen for later incremental compilation: the frontend's output for a package is one OIR module whose functions are independent apart from symbol references, so per-function or per-package caching (D9) can key on function content plus the signatures it references. No cache is implemented (as instructed).

## 3. Supported language features

Full list in `docs/M1-SUBSET.md`. In brief:

- **Program:** single file, `package main`, `main :: proc()`. Libc through `foreign import libc "system:System"`, and local C objects for ABI tests. `@(export)` and `@(link_name)` are supported.
- **Types:** all integers (`i8`…`u64`, `int`, `uint`, `uintptr`), `byte`, distinct `rune`, `bool`, `f32`, `f64`, `cstring` (foreign calls only), and aliases.
- **Declarations:** constants, globals, locals, multi-declarations, procedures with Odin or C convention, and recursion.
- **Statements:**
  - all assignment forms, including parallel assignment;
  - `if` (with init);
  - every `for` form, including `..<` and `..=` ranges;
  - `switch` (with ranges, multi-value cases, a default and `fallthrough`);
  - labelled `break`/`continue`, `return` and blocks.
- **Expressions:** every scalar operator (including `%%` and `&~`), both ternary forms, conversions, and calls with C varargs.
- **Semantics, matched to the official compiler at `-o:none`:**
  - wrapping arithmetic;
  - `MIN / -1`;
  - shifts at or beyond the type's bit width;
  - floored `%%`;
  - float→int saturation, including the f32-to-32-bit rule;
  - division-by-zero trap: exit 133, with buffered output lost;
  - left-to-right evaluation, with the right-hand side evaluated first in compound assignment;
  - upstream's range-loop structure;
  - exact untyped constants, so `0.1 + 0.2` folds exactly and `x: f64 = 1e310` is an error.

Everything else in Odin is refused with an `[unsupported]` diagnostic. It is never silently accepted.

## 4. Demonstration: native executable

```
$ odinc build tests/odin/run/070_recursion.odin -o recursion --timings t.json
$ file recursion
recursion: Mach-O 64-bit executable arm64
$ codesign -dv recursion          →  Signature=adhoc, flags=0x20002(adhoc,linker-signed)
$ otool -L recursion              →  /usr/lib/libSystem.B.dylib only
$ ./recursion
fib(0)=0
fib(5)=5
fib(10)=55
...                                 (20 lines; exit status 0)
```

The official build (`odin build … -file -o:none`), the odinc native executable and the odinc interpreter (`odinc interp`) produced byte-identical stdout and the same exit status. `odinc build … --emit-oir -` prints the verified OIR, for example:

```
func @main.fib(i32, ptr) -> i32 odin local {
  locals l0:i32 l1:ptr
b0:
  v0:i32 = local.get l0
  v1:i32 = iconst.i32 0x2
  v2:i8 = icmp.Slt.i32 v0, v1
  br v2, b1, b2
...
```

## 5. Differential testing results

The oracle is official Odin `dev-2026-12`; expected outputs are never stored, they are produced by running the official compiler.

| Suite | What is compared | Result |
|---|---|---|
| `run/` (79 programs) | stdout + exit status: official vs odinc native vs odinc interpreter | **79/79** |
| `abi/` (4 Odin↔C pairs) | official vs odinc native, with clang-built C objects. Covers scalars of every width (sign/zero extension), more than 8 integer/float arguments (stack passing), callbacks from C into exported Odin procedures, and varargs | **4/4** |
| `reject/` (31 invalid programs) | first error's line:col and category vs official `odin check` | **31/31** |
| `unsupported/` (14 valid programs) | official accepts; odinc refuses with `unsupported` | **14/14** |
| `difftest gen` (random programs) | three-way. Each program has 40 random statements over all 10 integer types and both float types: wrapping arithmetic, division and remainder with `MIN/-1`, shifts of 0–127, conversions, comparisons, short-circuit operators, ternaries, compound assignment, nested `if`/`for`/`switch`. Evaluation order is observed through a hashing side-effect procedure | **840/840** over 4 seeds |
| `difftest fuzz` | mutations of the corpus and generated programs through lexer → parser → checker → lowering → verifier. No panic is allowed, and every accepted program must verify | **920,000 inputs**. One bug found: an EOF semicolon span one byte past the source, which caused a panic in 4 inputs. Fixed with a regression test; **0 failures** in the 700,000 inputs run since |
| Unit tests (`cargo test`) | lexer, parser, exact arithmetic, interpreter conversions | 12/12 |
| `cargo clippy -D warnings`, `cargo fmt --check` | both feature configurations | clean |

Bugs found by differential testing during M1 and fixed (each now covered):
- values used across OIR blocks;
- integer literals wider than 128 bits (`1e300` is an untyped integer upstream);
- context typing of `1 << n`;
- newlines inside parentheses;
- the "Expected ';'" position;
- f32→i32 saturation width;
- exact rational constant folding;
- the EOF span panic.

## 6. Benchmark results (M1 subset; read the caveats first)

**Caveats.** These are *subset* workloads, and the two compilers are doing different amounts of work:
- The official compiler also compiles and links `base:runtime`: 11,099 lines for an 8-line hello, 28 files and 27 objects.
- odinc has no runtime, emits no debug information and does no optimisation.
- Both compilers build without `-debug`; the official compiler uses `-o:none`.

So **no superiority claim follows from these numbers.** They show where time goes in each pipeline and give a baseline for M2.

**Method:**
- Every workload first passed the three-way differential check.
- Wall times are hyperfine medians: 3 warm-up runs, then 10 measured runs (5 for 100k). CV was ≤ 1.5% except odinc hello build at 7.3%, which is link noise.
- odinc phase times are medians of 5 `--timings` runs. Official phase times come from its own `-export-timings`, grouped with the M0 classifier.
- Raw data is in `m1/results/raw/`, the summary in `m1/results/summary.json`, and the driver is `python3 -I m1/bench/bench.py`.

Workloads:

| ID | Workload | Lines |
|---|---|---|
| S1 | hello | 8 |
| S2 | `001_arith_i8` | 45 |
| S3–S5 | Synthetic subset programs: N procedures in a binary call tree (all reachable), loops, branches and switches over u64, with a printed checksum | 1.1k / 11.3k / 113k |

### Build and check wall time (median)

| Workload | official `build -o:none` | odinc `build` | official `check` | odinc `check` |
|---|---|---|---|---|
| S1 hello | 85.9 ms | 31.7 ms | 20.3 ms | 2.1 ms |
| S2 arith_i8 | 87.4 ms | 33.4 ms | 20.2 ms | 2.3 ms |
| S3 synth 1.1k | 91.8 ms | 35.9 ms | 20.2 ms | 3.5 ms |
| S4 synth 11k | 183.1 ms | 68.2 ms | 24.8 ms | 15.2 ms |
| S5 synth 113k | 1,123.5 ms | 384.6 ms | **79.5 ms** | **137.8 ms** |

### Phase breakdown (ms)

Official figures come from its own instrumented run, odinc's from the median of 5 runs.

| Workload | Official parse | Official check | Official LLVM (IR gen / opt / obj) | Official link | odinc startup | odinc parse | odinc check | odinc lower+verify | odinc Cranelift + obj | odinc link |
|---|---|---|---|---|---|---|---|---|---|---|
| S1 | 2.1 | 3.8 | 18.8 (1.3 / 1.1 / 9.4) | 46.0 | 3.0 | 0.02 | 0.04 | 0.01 | 0.29 | 30.7 |
| S4 | 4.1 | 5.7 | 109.4 (8.9 / 6.0 / 89.3) | 44.5 | 2.9 | 6.4 | 3.7 | 2.0 | 23.1 | 30.2 |
| S5 | 34.5 | 30.0 | 1,089.5 (85.9 / 58.8 / 939.8) | 51.3 | 3.2 | 64.7 | 37.9 | 21.6 | 232.6 | 32.4 |

### Memory, instructions and output size

| Workload | Peak RSS, build: official / odinc (incl. linker) | odinc process alone | Peak RSS, check: official / odinc | Instructions, compiler process: official / odinc | Executable size: official / odinc |
|---|---|---|---|---|---|
| S1 | 160 / 40 MB | 4.0 MB | 54 / 2.5 MB | 883 M / 23 M | 92 / 33 KB |
| S4 | 183 / 41 MB | 20 MB | 65 / 17 MB | 2.34 G / 0.57 G | 346 / 166 KB |
| S5 | 416 / 149 MB | 149 MB | 168 / 149 MB | 15.6 G / 5.5 G | 2.6 / 1.4 MB |

RSS comes from hyperfine and `/usr/bin/time -l`, and includes the clang/ld child. Instruction counts cover the compiler process only, not the linker child.

### Findings

1. **Backend cost.** Cranelift (`opt_level=none`, one thread) generated code for about 451k OIR instructions in 5,502 functions in 233 ms, about 515 ns per OIR instruction. LLVM's stages took 1,090 ms on the same source. Part of LLVM's time is the runtime (≈19 ms) and the code is not identical, so this is only a rough indication. This is the part M2 must measure properly.
2. **Linking dominates small builds.** For hello world, odinc's link step is 30.7 of its 31.7 ms (one object), and official Odin's is 46 ms (27 objects). Startup is 3 ms.
3. **odinc's frontend is slower and larger.** At 113k lines it is slower than the official frontend (parse+check 103 vs 64 ms; `check` wall time 138 vs 80 ms) and uses about 1.3 KB of memory per line. It is unoptimised and single-threaded. Speed was never an M1 goal, but this is the honest result, and it limits end-to-end gains on large inputs until it is fixed.
4. **Output determinism.** Object files and OIR are byte-identical across runs.

### Debugging without dsymutil (study)

- **odinc output today:** the executable has symbols (`main.fib`, …). lldb resolves `breakpoint set -n main.fib` from it without a process, and frame pointers are kept in all functions so backtraces are complete. There is no DWARF, so line breakpoints are not available yet.
- **The intended route works with Apple's toolchain.** I built `070_recursion` with the official compiler using `-debug -keep-temp-files`, then **deleted its `.dSYM`**. The executable still holds 27 OSO debug-map entries pointing at the retained `.o` files, and lldb resolved `prog.odin:10` to `main::fib + 32 at prog.odin:10:2` from those objects alone. So a future odinc that writes DWARF into its retained objects (via `gimli`) needs **no mandatory `dsymutil`**. That saves 14.5 ms on this program; M0 measured 31–527 ms per debug build. A `.dSYM` remains an opt-in for archiving or distribution.
- **Not verified:** live stepping and backtraces under lldb. Developer Mode is disabled on this Mac and launching a process under the debugger requires an administrator authorization (`DevToolsSecurity -enable`). Per your instructions I did not do that. The attempts left two waiting `debugserver` processes, which I terminated. You can enable it yourself if you want live debugging checked in M2.

## 7. Known limitations

Details are in `docs/M1-PROGRESS.md` §6.
- **Scope:** subset only, with a single file and package and no runtime (subset mode, D8).
- **Debugging:** no DWARF yet.
- **Diagnostics:** odinc stops at the first error.
- **Frontend:** unoptimised, single-threaded and memory-heavy (finding 3 above).
- **Constants:** f32 constants are rounded via f64. This could differ from direct rounding in rare halfway cases; none has been observed.
- **Semantics:** out-of-range float→int follows observed `-o:none` behaviour, not a language guarantee.
- **Backend:** Cranelift needs an Apple-specific padded-signature workaround for C varargs.
- **Interpreter:** it hosts only `printf`/`puts`/`putchar`/`exit`.
- **Nesting:** limited to 1,000 levels and expression height to 4,000 (reported as `unsupported`).
- **Fuzzing:** the fuzzer is not coverage-guided (cargo-fuzz is not installed).

## 8. Architecture and correctness review

**What holds up**
- **Backend neutrality is real, not aspirational.** `oir` has no dependencies. Cranelift is confined to one 350-line crate, and odinc builds and runs `check`/`interp` without it. The interpreter and the native code agree on every corpus and generated program, so the OIR semantics are pinned down by two independent executors as well as the official compiler.
- **Correctness evidence is layered.** It comes from:
  - hand-written semantics tests;
  - a random generator that targets the riskiest areas (widths, signedness, division edge cases, shifts, evaluation order);
  - ABI pairs against clang;
  - position-checked rejections;
  - fuzzing for crashes.
- **Nothing outside the subset is silently accepted.** The `unsupported` suite checks that, and the fuzzer found no input that the checker accepted but the verifier rejected.
- **Constant semantics match upstream exactly,** after the switch to big integers and rationals. Before that switch, folding with i128/f64 was a latent miscompilation risk.

**Weaknesses to address before or during later milestones**
1. **OIR's locals-plus-block-local-values design** deviates from the planned block-parameter SSA. It was the right choice for M1 (simple, verifiable, and a good fit for a single-pass backend). An optimising tier would need SSA construction, either in OIR or in the backend. That choice should be made explicitly at Gate B.
2. **The checker is one 1,700-line module with an enum type representation.** M3 (structs, slices, strings, procedure groups) will need interned `TypeId`s and a split into resolve/check/const-eval modules. Doing that split first is cheaper than growing the current file.
3. **Frontend data layout** (a boxed AST with side tables) explains the 1.3 KB/line memory and the slower parse. It is not urgent for M2, but it matters for the low-memory goal.
4. **Generator coverage.** The random generator does not yet produce floats in comparisons, loops with `break`/`continue`, or procedure calls with many parameters. The ABI matrix is small (4 hand-written pairs, not a randomized C↔Odin matrix). Both should grow with M2, because a new backend is most likely to break exactly these.
5. **Observed-behaviour semantics.** Float→int conversion and division traps are pinned to what `-o:none` does today. Upstream could change them without notice, and the differential suite would catch that only when re-run against a new pin.

## 9. Recommended M2 feasibility experiment

Run the approved bounded experiment (D11, 3–4 weeks) as follows.

**Scope.** Add a crate `codegen_native` that compiles the *M1 subset* from the same verified OIR to AArch64 Mach-O, with no Cranelift code. It contains:
- **Our own instruction encoder** for the instructions the subset needs: integer ALU, shifts, extensions, compares, conditional select, branches, loads/stores, calls, and float arithmetic and conversions. It is round-trip tested against `otool`/`llvm-objdump` disassembly on every encoding.
- **Single-pass instruction selection and register allocation** (TPDE/Liftoff style): OIR locals get stack homes; block-local values are allocated with a simple register cache, spilled at block ends.
- **Apple arm64 ABI** for scalars, including caller-side extension of narrow arguments and stack-passed variadics. Fixed frame records, so compact unwind applies.
- **Object writing** with the `object` crate directly (it is already in the dependency tree through Cranelift).

**Correctness gate (hard requirement).**
- Zero failures across the full `difftest corpus`, at least 2,000 `gen` programs and the ABI pairs, run with **native vs Cranelift vs interpreter vs official**.
- Before starting, extend the generator to cover the gaps in weakness 4 and add a randomized ABI matrix, so that the new backend is tested where it is most likely to be wrong.

**Measurements**, on the M1 corpus, S3–S5 and an OIR-scaled series of 10k / 100k / 1M OIR instructions (generated directly, so that frontend cost doesn't hide backend cost):
- backend time per OIR instruction, and end-to-end wall time, for native vs Cranelift, and vs official `-o:none`/`-o:minimal` where the comparison is meaningful;
- peak RSS of the backend;
- generated-code runtime, using checksum programs that do real work, against Cranelift and official `-o:none`;
- code size;
- lines of code written and engineering time spent.

**Decision input for Gate B.** Weigh these together; none is a hard threshold:
- the native backend's speed and memory relative to Cranelift (the M1 baseline above is about 515 ns per OIR instruction);
- its correctness record;
- its maintenance cost;
- how well its per-function design fits incremental compilation.

**Out of scope for M2:** DWARF, the language extensions planned for M3, and frontend performance work. Frontend performance should be scheduled separately; finding 3 shows it will matter for end-to-end results.
