# M1 progress record

Living document for milestone M1, the minimal end-to-end compiler. It records what is implemented and unsupported, the architectural decisions taken, and the known limitations. The language contract is in [`M1-SUBSET.md`](M1-SUBSET.md); licensing and derivations are in [`PROVENANCE.md`](PROVENANCE.md); the final report is [`m1/report/M1-report.md`](../m1/report/M1-report.md).

Status on 2026-12-13: **all M1 items implemented and passing.** Nothing is committed (no approval yet) and nothing is published.

## 1. Pipeline

```
source ─ lexer ─ parser ─ checker ─ lowering ─ OIR ─ verifier ─┬─ interpreter (oir::interp)
         odinc   odinc    odinc     odinc            oir        └─ codegen_cranelift ─ Mach-O .o ─ clang/ld ─ executable
```

| Stage | Where | Notes |
|---|---|---|
| Lexer | `crates/odinc/src/lexer.rs` | Hand-written; Odin semicolon insertion; all integer bases, floats, runes, strings, escapes |
| Parser | `crates/odinc/src/parser.rs`, `ast.rs` | Recursive descent with upstream's precedence table; every `ExprId` is a dense `u32` in parse order. Constructs outside the subset are parsed far enough to be rejected as `unsupported` |
| Resolution and checking | `crates/odinc/src/check.rs`, `types.rs`, `bignum.rs` | Universe and package scopes (order-independent, on-demand resolution with cycle detection), procedure scopes, labels; untyped constants with exact big integers and rationals; first-error diagnostics with upstream positions and categories |
| Lowering | `crates/odinc/src/lower.rs` | AST + check tables → OIR; owns evaluation order, short-circuiting, range loops, switch, conversions, C vararg promotion |
| OIR | `crates/oir/src/lib.rs`, `print.rs` | Backend-neutral IR (no Cranelift types); deterministic text form (`--emit-oir`) |
| Verifier | `crates/oir/src/verify.rs` | Runs on every module before any backend or the interpreter |
| Interpreter | `crates/oir/src/interp.rs` + `crates/odinc/src/host.rs` | Reference semantics; foreign calls go to a host that uses the real libc stdout buffer |
| Backend | `crates/codegen_cranelift/src/lib.rs` | Temporary (D2a); AppleAarch64 calling convention, `opt_level=none`, frame pointers preserved |
| Link | `crates/odinc/src/main.rs` | `clang -arch arm64 obj [foreign objects] -o exe`; Apple ld ad-hoc signs |
| Driver | `crates/odinc/src/main.rs` | `odinc check \| interp \| build FILE [-o EXE] [--emit-oir PATH\|-] [--timings PATH] [--keep-obj]` |
| Differential testing | `crates/difftest/` | `corpus`, `gen N SEED`, `fuzz N SEED` (see §4) |

## 2. Implemented

Everything listed in `M1-SUBSET.md`, in summary:

- Single-file `package main`; constants, globals, locals, procedures (Odin and C conventions), recursion, `foreign import` of `system:System` and of local `.o`/`.a` files, `@(export)`, `@(link_name)`.
- Types: all fixed-width and pointer-width integers, distinct `rune`, `bool`, `f32`, `f64`; `cstring` for foreign calls; type aliases.
- Statements: assignment and all compound forms, parallel assignment, `if`/`else` with init, all `for` forms including `a..<b`/`a..=b`, `switch` with ranges, multi-value cases, default and `fallthrough`, labelled `break`/`continue`, `return`, blocks, labelled `if`/blocks.
- Expressions: all arithmetic, bitwise, comparison and logical operators; ternaries in both syntaxes; conversions (`T(x)`, `cast(T)x`); calls including C varargs.
- Untyped constants as upstream: exact integers and rationals, rounded once; context typing of untyped non-constant shifts.
- Runtime semantics verified against the official compiler: wrapping arithmetic, `MIN / -1`, shifts beyond the width, floored `%%`, float→int saturation, division-by-zero trap (exit 133, stdout lost), left-to-right evaluation.
- Per-phase timing JSON (`--timings`): process start→`main`, read, parse, check, lower, verify, codegen, write_object, link; ns and instructions retired per phase; peak RSS of odinc and of the linker child.

## 3. Unsupported (rejected with `[unsupported]`, never miscompiled)

Everything else in Odin. Notably: multiple packages and imports of `core:`/`base:`, the runtime and `context`, `string` values, pointers, arrays, slices, structs, unions, enums, maps, `distinct`, procedure values and groups, multiple results, `defer`, `using`, `when`, attributes other than `export`/`link_name`, `#` directives other than `#c_vararg`, parapoly, 128-bit integers, `f16`, complex and quaternion types, string literals passed as C varargs. Each `tests/odin/unsupported/` program checks that one representative is refused while the official compiler accepts it.

## 4. Verification status

| Check | Result |
|---|---|
| `cargo test` (workspace) | 12 unit tests pass (lexer, parser, bignum, interpreter) |
| `cargo clippy --workspace --all-targets -D warnings` (with and without the `cranelift` feature) | clean |
| `cargo fmt --check` | clean (`rustfmt.toml`: width 160) |
| `difftest corpus`: 79 run programs (official vs native vs interpreter) | 79/79 |
| 4 C ABI pairs (official vs native, linked with clang-built C objects) | 4/4 |
| 31 reject programs (first error line:col and category vs official) | 31/31 |
| 14 unsupported programs (official accepts, odinc refuses) | 14/14 |
| `difftest gen` (random arithmetic/control-flow programs, three-way) | 840 programs over 4 seeds (40 statements each), all agree |
| `difftest fuzz` (mutation fuzzing of lexer, parser, checker, lowering, verifier) | 920,000 inputs over 5 seeds; one bug found (EOF semicolon span, 4 crashing inputs) and fixed with a regression test; 0 failures in the 700,000 inputs run since |
| Determinism | `.o` and OIR byte-identical across runs; executables identical for the same output path |
| Cranelift removability | `cargo build -p odinc --no-default-features` builds; `check` and `interp` work |

## 5. Architectural decisions taken in M1

1. **OIR is a CFG of blocks with block-local SSA values and typed function locals** (`local.get`/`local.set`); there are no block parameters or phis. Values never cross blocks. This deviates from the plan's "SSA with block parameters": it made lowering short and obviously correct, the interpreter trivial, and it suits a single-pass native backend (locals = stack-slot or register homes). Cranelift's `Variable` machinery builds SSA from the locals. Revisit if M2 or later optimisation needs block parameters; the verifier enforces the current invariant.
2. **The Odin calling convention is explicit in OIR**: every Odin procedure takes a trailing `ptr` context parameter (null in subset mode), matching upstream's ABI shape so subset mode will not leak into code generation later.
3. **Subset mode** (D8): a C `main` calls `main.main(null)` and returns 0. No runtime is linked.
4. **Symbols**: `main.NAME` for Odin procedures and globals; foreign and exported procedures keep their own name; string data is `main.$strN`. Declarations are emitted in source order, so output is deterministic.
5. **Dependency boundaries**: `oir` depends on nothing; `codegen_cranelift` depends only on `oir`; `odinc` uses the backend through one function behind the default `cranelift` feature; `difftest` drives the binaries and uses the libraries only for in-process fuzzing. Functions refer to one another only by symbol, so per-function and per-package caching can be added later without changing OIR.
6. **Exact constants** (`bignum.rs`, own code): untyped integer and float constants follow upstream's big-integer and rational semantics instead of i128/f64, so constant folding cannot silently differ from the official compiler.
7. **The interpreter uses the real libc stdout** through `host.rs`, so buffering and trap behaviour (output lost on SIGTRAP) match native executables exactly.
8. **Unsafe code** is denied workspace-wide and allowed in exactly one module, `crates/odinc/src/sys.rs`, with a written justification: libc calls for `printf`-family formatting, stdout, `exit`, `raise(SIGTRAP)`, `getrusage`/`proc_pid_rusage` and Mach time.
9. **Stack-depth policy**: the parser bounds nesting (1,000 statements or unary operators, expression height 4,000) and reports deeper input as `unsupported`; the driver and fuzzer run the frontend on 256 MiB threads, the interpreter on a 1 GiB thread (deep recursion in test programs).
10. **Variadic C calls through Cranelift** (no native vararg support): the callee is called through a padded signature that fills x0–x7 and v0–v7 with dummies so every variadic argument goes to the stack in 8-byte slots, as Apple's arm64 ABI requires. This is Apple-specific and confined to the temporary backend.
11. **In-house fuzzer** instead of cargo-fuzz (not installed; installing nightly tooling was not approved): stable Rust, deterministic seeds, mutation of corpus and generated programs, `catch_unwind` per input, reproducers written to `work/difftest/fuzz/`. It is not coverage-guided.

## 6. Known limitations

- **Subset only**: see §3. Single file, single package, no runtime.
- **No debug information.** odinc emits symbols but no DWARF, so lldb can break on functions but not on lines. The debugging study (report §6) shows the intended route: DWARF in retained objects plus the linker's debug map, no `dsymutil`. Live debugging could not be exercised because Developer Mode is disabled and enabling it needs administrator rights.
- **Frontend performance is unoptimised and single-threaded.** On a 113k-line file odinc's parse+check (103 ms) is slower than the official compiler's (64 ms, which also processes the runtime), and its peak memory is about 1.3 KB per source line (149 MB). The AST is a boxed tree with side tables keyed by `ExprId`; types are a small enum, not interned.
- **One diagnostic per run.** odinc stops at the first error; the official compiler reports up to 36.
- **f32 constants** are rounded via f64 (exact → f64 → f32). This can differ from direct rounding in rare halfway cases; none has been observed.
- **Float→int conversion of out-of-range values** reproduces what the official `-o:none` build does (saturation then truncation). LLVM regards it as poison, so it is observed behaviour, not a language guarantee, and may differ at other optimisation levels.
- **Interpreter host** implements `printf`, `puts`, `putchar` and `exit` only; ABI tests that call user C objects run native-only.
- **Benchmarks are subset workloads** (see the report): equal source input is not equal work, since the official compiler always compiles and links `base:runtime`.
