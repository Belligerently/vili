# M2 progress: M1 correctness review and original native backend

Authorized 2026-12-13 ("M1 Review, M2 Authorization and Gate B"). Stops at Gate B.
Recovery point before M2 changes: `work/checkpoints/m1-baseline-2026-12-13.tar.gz` (sources, tests, docs, M1 results) and `work/checkpoints/odinc-m1-release` (M1 binary). No git commit has been made; a local commit of the M1 baseline is recommended and awaits approval.

## Stage A — M1 review (§6)

### 6.1 Exact float constants — fixed (compatibility-first)

**Upstream behaviour, verified in `src/check_expr.cpp` and `src/big_rat.cpp`:**
- An exact rational is rounded once, directly to the target format (`big_rat_to_float(.., 23, 127)` for f32). This covers literals with `.` and folded float arithmetic.
- An integer constant given type `f32` goes through f64 first (`check_update_float_precision`), so it is rounded twice.

**M1 behaviour:** every f32 constant went rational → f64 → f32. That is wrong for rationals in rare halfway cases; for example 1 + 2^-24 + 2^-60 became 1.0 instead of 1 + 2^-23.

**Fix:**
- New `Rat::to_f32`, which shares one correctly rounded `round_binary` routine with `to_f64`.
- The checker now follows upstream's three paths exactly.
- Overflow is an error only for exact sources, as upstream.

**Evidence:**
- `m2/tools/fp_constants.py` checks 139 boundary constants against an independent exact-rational model (Python `fractions`): below, at and above halfway; subnormals; underflow; max finite; overflow; both signs; arithmetic results.
- All three implementations agree with the model: official, odinc build and odinc interp.
- The tool reports where the pinned compiler's integer→f32 double rounding differs from correct rounding: `x: f32 = 2^60+2^36+1` gives 2^60 rather than 2^60+2^37. odinc reproduces the official result.
- Regression tests: `tests/odin/run/200_f32_const_rounding.odin`, `201_f64_const_rounding.odin`, reject tests 032–036, and unit tests `exact_f32_rounding`.

### 6.2 bignum / rational review — two compatibility gaps fixed, one performance fix

**Independent reference:** `m2/tools/bignum_ref.py`. It generates random constant expressions covering:
- huge literals, including hex literals;
- `+ - * / % %%` and unary minus;
- shifts up to 129;
- `& | ~ &~` on negative values;
- rational float expressions.

It compares the official compiler and odinc against Python `int`/`Fraction`: 150 programs, 8,998 value checks, 0 mismatches after the fixes.

**Gaps found and fixed:**
1. **Integer literals were capped at 128 bits.** The checker rejected them as a syntax error; upstream accepts any size. `ExprKind::Int` now holds a `BigInt`, via `BigInt::parse_radix`.
2. **Bitwise operators on constants wider than 127 bits were `unsupported`.** They are now implemented with infinite two's-complement semantics (`BigInt::bitwise`), matching libtommath upstream.

**Performance and limits:**
- **Division algorithm.** The bit-serial long division made literals near the exponent limit take 1.3–1.8 s. It is replaced by Knuth Algorithm D. The old routine is kept as a test oracle, with 20k randomized cases that also check `q*b + r == a`.
- **Exponent limit.** The decimal exponent limit was 20000 and treated as `unsupported`. It is now ±65536, rejected as a syntax error as upstream (`BIG_RAT_MAX_DECIMAL_EXP`).
- **Component size.** Folded rationals whose components exceed 65536 bits degrade to f64, as upstream.
- **Diagnostics.** Huge values print abbreviated (`~ 1e65535`).
- **Worst case now:** 0.16–0.18 s.

### 6.3 Stacks — measured, bounded, reduced

**Reserved vs resident.** Thread stacks are reserved virtual memory, and only touched pages become resident. Resident cost is therefore set by recursion depth, not by the reservation.

**What recurses:**
- **Frontend:** the parser, checker (several walks), lowering, constant folding, and the AST's recursive `Drop`. These are bounded by the parser's limits: `MAX_NESTING` 1000 and `MAX_EXPR_HEIGHT` 4000.
- **Interpreter:** one native frame per OIR call, bounded by `MAX_DEPTH` 20000.

**Uncontrolled recursion found:** an `else if` chain nested in the AST without counting against the nesting limit. A 20,000-link chain compiled using 175 MiB RSS (release) and 404 MiB (debug), and longer chains could overflow the stack.

**Fix:** each `else if` link now counts as a nesting level, and longer chains are `unsupported`.

**Measured requirements:**
- `crates/odinc/tests/limits.rs` runs 14 worst cases at and just past every limit on exactly `odinc::FRONTEND_STACK`. These include deepest statement nesting combined with the tallest expression.
- Probing with `ODINC_STACK_PROBE_MIB` showed the frontend needs 48–56 MiB unoptimized and 4–8 MiB optimized.
- The interpreter test `deepest_recursion_fits_the_stack` needs 32–48 MiB unoptimized at `MAX_DEPTH`.

**Changes:**
- `FRONTEND_STACK` reduced from 256 MiB to 128 MiB.
- `INTERP_STACK` reduced from 1 GiB to 128 MiB.
- Both constants are shared by the driver, the fuzzer and the tests.
- Exceeding the interpreter's depth limit is now an explicit interpreter limitation (`Stop::Error`), never a fake program trap. `TrapKind::StackOverflow` was removed.

**Iterative traversal** is not needed at these limits. Converting all passes would be a broad frontend rewrite, which is out of scope.

**Backend memory blow-up (temporary backend, not the frontend):** 995 nested `for` loops take Cranelift 6.0 s and 898 MB RSS; the frontend uses 9 MB on the same input. This is recorded as a Cranelift pathology, and the input is kept for native-backend comparison.

### 6.4 OIR verifier — audit, new invariants, negative tests

**New invariants:**
- symbol names are unique across functions, externs, globals **and data**, and are non-empty and NUL-free;
- extern signatures get the same extension checks as functions;
- global initialisers are truncated to their width;
- `F32` constants are exactly representable as f32, so backends never round a second time;
- the entry block has no predecessors.

**Verified-only backends:** `oir::verify::Verified` is a read-only wrapper that only `verify()` constructs. The Cranelift backend, the interpreter and the driver now take `&Verified`, so unverified OIR cannot reach a backend.

**Negative tests:** `crates/oir/tests/verify_negative.rs` has 57 single-fault mutations of a valid module, covering:
- invalid or cross-block value references;
- type mismatches;
- invalid locals and globals;
- bad signatures;
- wrong call argument counts and types, including unpromoted varargs;
- missing or entry branch targets;
- bad conditions and returns;
- empty functions;
- duplicate or invalid symbols.

Each mutation must produce its intended error as the first error reported.

### 6.5 Cranelift variadic workaround — validated against independent C

**ABI review:** Apple arm64 passes all variadic arguments on the stack in 8-byte slots after the named arguments, and named stack arguments are packed by natural alignment. The workaround models this by padding x0–x7 and v0–v7, then placing varargs in stack slots. It stays inside `codegen_cranelift`, and the native backend will implement the real convention directly.

**Evidence:** the new randomized ABI matrix (below) includes 2 variadic C callees per program. They read up to 14 promoted varargs with `va_arg` after 0–10 fixed arguments of every class. The C is compiled by clang at `-O0` and `-O2`. Result: 400/400 programs pass.

### 6.6 Language contract

Changes to `docs/M1-SUBSET.md`:
- New sections: float constant rounding (including the documented upstream double-rounding case), arbitrary-precision integer literals, and two's-complement bitwise constants.
- New small feature: `0h` hexadecimal float literals (f32 and f64 bit patterns; quiet values only; f16 patterns and signalling NaNs are `unsupported`). Upstream defines this syntax, and it is the only exact way to write ±inf, NaN and -0.0. Test: `tests/odin/run/202_hex_float_literals.odin`.

### 6.7 Re-run

| Check | Result |
|---|---|
| corpus (run, abi, reject, unsupported) | 136/136 |
| gen, seed 99 | 300/300 |
| fuzz, seed 2026 | 100k inputs, 0 failures |
| ABI matrix | 400/400 |
| `cargo test --workspace` | passes with and without Cranelift |
| `cargo clippy --workspace --all-targets -D warnings` | passes in both configurations |
| `cargo fmt --check` | passes |

## Findings about the official compiler

**F1 (ABI): narrow unsigned returns are not zero-extended.** An official `@(export) proc "c"` procedure returning a `u8`/`u16` constant with its top bit set does not zero-extend the return register. For example, `return 255` as `u8` compiles to `mov w0, #-1`.

clang callers rely on the callee extending narrow returns on Apple arm64. A C caller compiled at `-O2` compares the full `w0` (`cmp w0, #0xff`) and sees the wrong value.

Status:
- Found by the ABI matrix: 30 of 400 programs, only with `-O2` C callers.
- odinc (Cranelift) zero-extends (`uxtb`) and passes.
- The matrix records exactly these checks as a known official deviation and still requires odinc to pass every check.
- Decision for Gate B: keep odinc ABI-correct here, not bug-compatible.

## Infrastructure added

- **Driver:**
  - `--backend NAME` explicit selection; an unavailable backend is an error, never a fallback.
  - `--backends` lists the compiled-in backends.
  - The backend name is recorded in `--timings` JSON.
- **Driver fix:** the temporary object `<exe>.o` could overwrite a `foreign import`ed object of the same name. It now switches to `<exe>.odinc.o`.
- **difftest:**
  - Runs every compiled-in backend (or the backends in `DIFFTEST_BACKENDS`) and names the backend in failures.
  - New `difftest abi N SEED`: the randomized C↔Odin ABI matrix with an embedded-literal oracle, bit-exact float checks, inline-asm callee-saved register checks, variadics, and C↔Odin recursion. Reproducers are kept in `work/difftest/abi/<seed>/`.
- **Generator (`difftest gen`) expanded for M2 (§10):**
  - break/continue in nested and labelled loops;
  - many values live across calls;
  - high register pressure (more than 30 simultaneously live scalars);
  - large frames;
  - 10–20-parameter procedures, with float and narrow parameters on the stack;
  - narrow-width arithmetic chains;
  - run-time exceptional float values (inf, −inf, NaN, −0);
  - mixed f32/f64 conversions.

### Frontend issues found by the expanded generator (fixed)

1. **Newline after an `if` body.** odinc treated a newline after an `if` body followed by a `{` block as a continuation, giving "Expected ';', got '{'". Upstream only continues an `if` across a newline for `else` (`parse_if_stmt`).
   - Fixed in `parser.rs`.
   - Regression test: `tests/odin/run/094_block_after_if.odin`.
2. **Float division by a constant zero.** odinc rejected `x / 0.0` with a run-time float `x` as "Division by zero not allowed". Upstream reports this only when the dividend is constant or the type is an integer (`check_binary_expr`).
   - Fixed in `check.rs`.
   - Regression test: `tests/odin/run/095_float_div_by_const_zero.odin`.
3. **Generator bug: constant ÷ folded constant zero.** The generator could emit an all-constant float division whose divisor folds to zero, e.g. `f64(3.0e-5) - f64(3.0e-5)`. Odin rejects this at compile time, and odinc reproduces the official error exactly. Constant-only dividends of a division are now made run-time (`progen.rs`).

## Stage B — instruction encoder

`crates/codegen_native/src/enc.rs` is an original A64 encoder, described in `docs/NATIVE-BACKEND.md` §3. It covers the forms the backend needs:
- integer arithmetic and logical, including bitmask immediates;
- multiply and divide, variable shifts, bitfield moves;
- conditional select;
- wide moves;
- loads and stores (scaled, unscaled, pairs with pre/post-index);
- branches, `adrp`;
- floating-point arithmetic, conversions, compares, immediates and moves.

**Operand checking.** Invalid operands are `EncError`s, never wrong words.

**Policy choice.** Two architecturally CONSTRAINED UNPREDICTABLE pair forms are rejected:
- `ldp` with identical destinations;
- a GP writeback pair whose base is also a transfer register.

llvm-mc accepts the second with a warning.

**Unit tests** (`cargo test -p codegen_native`):
- 35 hand-checked encodings;
- invalid-operand rejection;
- a round trip of every 64-bit (5,334) and 32-bit (1,302) logical immediate through an independent `DecodeBitMasks`;
- every float imm8.

**Differential validation** (`difftest enc N SEED`):
- Random instructions of every form, biased to boundary values: 0, maxima, alignment edges, SP/ZR, every condition, every shift.
- Each is assembled by llvm-mc (`-show-encoding`) and by the clang integrated assembler (bytes read back with `otool -t`). Both must match our bytes.
- Negative cases must be rejected by our encoder and by llvm-mc.
- Results are in the Gate B report.

## Stages C and D — native code generation for the whole M1 subset

`codegen_native` compiles every OIR construct (`docs/NATIVE-BACKEND.md` §2) to a Mach-O object. odinc selects it with `--backend native` (fast) or `--backend native-baseline`.

**Feature layout:**
- `odinc` features are `cranelift` and `native`; the default is both.
- `--no-default-features --features native` builds an odinc that contains no Cranelift, LLVM or regalloc2 code. Verified with `cargo tree`; see the Gate B report.
- Selecting an unavailable backend is an error that lists the available ones. There is never a fallback.

**Native-specific issues found during bring-up.** Each was caught by the corpus, gen, abi or oir tests before the final runs:
- the FP pair writeback-overlap check;
- the precedence of a cast in a scaled offset;
- AShr-by-constant must use `sbfm` (found by the planted-bug check below).

## Stage E — register assignment

Two strategies, described in `docs/NATIVE-BACKEND.md` §5:
- `Baseline`: every value and local in a stack slot.
- `Fast`: a block-local linear scan with callee-saved registers for values that cross calls, plus:
  - register homes for loop-weighted hot locals;
  - get-aliasing;
  - coalescing into local homes and ABI registers;
  - compare+branch fusion;
  - immediate folding.

Neither uses graph colouring, global liveness or regalloc2. Compile-time and code-quality trade-offs between the two are measured in the Gate B report.

## Stage F — verification infrastructure added in M2

- **`difftest oir N SEED`:** random OIR modules generated without the frontend. Each is run by the OIR interpreter and compiled by every backend; every executable's output must equal the interpreter's. The generator covers:
  - shift amounts of any type;
  - every cast pair;
  - every ABI extension, including none;
  - up to 14 parameters plus context;
  - bounded nested loops with early exits;
  - values live across calls;
  - C variadic calls mixing i32/i64/f64.

  Failures are minimized by statement deletion and expression simplification. Each compile is done twice and the objects must be byte-identical.
- **Planted-bug check:** AShr by a constant was made to emit `ubfm` instead of `sbfm`. The tester found it in 3 of 60 modules and minimized a 1,029-line module to a 63-line reproducer (`ashr.i16 0xffff, i8 0x85`). The change was then reverted.
- **`difftest unwind`:** libunwind's `unw_step` through native frames recovers x19–x28 and d8–d15 exactly, and every callee-saved register is preserved. The Cranelift backend emits no unwind information (an M1 configuration); the test reports this as a known limitation of that backend.
- **`difftest fuzz`:** every accepted mutated input must now also compile without error under native, native-baseline and Cranelift.
- **`crates/codegen_native/tests/object.rs`:** deterministic, valid arm64 Mach-O output with compact unwind, in both modes, without external tools.
- **`difftest bench` / `bench-check`:** see Stage G.

## Stage G — benchmarks

The method and all results are in `m2/report/M2-GateB-report.md` §16–20. Raw data is in `m2/results/`.

**Backend-only comparison on identical verified OIR** (`difftest bench`). Workloads:
- 7 generated shapes (small, large, branch, arith, float, call, pressure) at ~10k, 100k and 1M instructions, each validated against the interpreter first;
- S3–S5 lowered by the frontend;
- the run corpus.

**End-to-end builds:** S3–S5.

**Generated-code runtime:** 7 workloads whose iteration count comes from a C helper at run time.

**Retry rule.** High-variance cells were re-run under the M0 rule (at most twice, every attempt kept, pooled median reported).

**Headline:**

| Measure | Result |
|---|---|
| Native vs Cranelift, code generation | 8.3–21.9× faster (geometric mean 12.9×) |
| CPU instructions | 10–20× fewer |
| Bytes allocated | 6–15× fewer |
| Generated-code speed | Equal to Cranelift (0.60 vs 0.62 of official `-o:none`, geometric mean) |
| Weaknesses | Spills under high pressure; frame size; peak memory from holding all machine code until object writing |

## Stage H — Gate B

The report is `m2/report/M2-GateB-report.md`. M2 stops here pending review. The final verification run (`bash m2/verify.sh`) is logged in `m2/results/verification/`.
