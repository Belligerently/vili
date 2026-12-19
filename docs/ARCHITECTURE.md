# Vili architecture

This document describes how the compiler is organized today. Each milestone report in `m0/` to `m5.5/` records how it got here.

## Pipeline

```
 .odin files
     │  loader: packages, imports, collections, build tags and file suffixes
     ▼
  lexer ─► parser ─► AST (per file)
     │
     ▼
  checker: name resolution, constants, types and layout, polymorphism, when/#config
     │
     ▼
  lowering ─► OIR (backend-neutral IR) ─► OIR verifier
                                             │
               ┌─────────────────────────────┼────────────────────────────┐
               ▼                             ▼                            ▼
       native backend                Cranelift backend              OIR interpreter
   (original AArch64; default)   (development builds only)        (test oracle only)
               │                             │
               ▼                             ▼
          Mach-O object  ───►  clang (Apple ld, ad-hoc signing)  ───►  executable
```

Vili compiles the whole program in one process: the user's packages, the pinned upstream `base:runtime` and the `core` packages they import. It writes one object file and links it with `clang`. A program reaches only the declarations it uses. `vili check --check-all` checks every declaration of every imported package.

## Crates

| Crate | Lines | Role |
|---|---:|---|
| `crates/vili` | ~30,500 | Driver, frontend, checker, lowering, C ABI classification |
| `crates/oir` | ~3,500 | OIR: data structures, verifier, interpreter, text printer, the native backend's block-local cleanup (`opt.rs`, M6) |
| `crates/codegen_native` | ~4,100 | The original AArch64 backend and Mach-O writer |
| `crates/codegen_cranelift` | ~600 | A Cranelift backend, for differential testing only |
| `crates/difftest` | ~6,800 | Differential testing, program generators, fuzzing, encoder validation, benchmarks |

The release build is `vili` with only the `native` feature (`--no-default-features --features native`). Its dependency graph contains no Cranelift and no LLVM; CI checks this. `unsafe` is denied workspace-wide, and `codegen_native` forbids it.

## `crates/vili`

| Module | Responsibility |
|---|---|
| `main.rs` | The command-line driver: `build`, `run`, `check`, `test`, `version`; option parsing in Odin's spellings; linking through `clang` |
| `lib.rs` | The compilation entry points used by the driver and the tests; link arguments for `foreign import` |
| `loader.rs`, `source.rs` | Package loading: directories, `#+build` tags and `_os`/`_arch` suffixes, collections, `ODIN_ROOT`, and the generated `vili test` entry point; source files, spans and diagnostics in the official compiler's `path(line:col)` shape |
| `lexer.rs`, `parser.rs`, `ast.rs` | A hand-written lexer with Odin's semicolon insertion, and a recursive-descent parser producing an arena-allocated AST. The 100-level nesting limit matches upstream's. |
| `check/` | Semantic analysis. Declarations and scopes (`decl`, `scope`); expressions, statements, calls and argument matching (`expr`, `stmt`, `call`, `args`); conversions (`convert`); constant evaluation with big integers (`consteval`, `bignum.rs`); parametric polymorphism and polymorphic records (`poly`, `poly_record`); builtins and intrinsics; attributes and directives; `or_return`/`or_else` (`orexpr`); maps; type information (`typeinfo`); the global `when`-cycle search (`whencycle`) |
| `types/` | Interned types (`table`), size, alignment and field layout as upstream computes them (`layout`), and canonical type names (`canon`) |
| `lower.rs`, `lower/` | Lowering of checked code to OIR: calls with the Odin calling convention and `context` (`call`), operators and wide integers (`ops`, `wide`), unions, maps, type information tables, static data, bounds and conversion checks (`guard`, `numconv`), equality, SIMD and intrinsics |
| `abi.rs` | Apple arm64 C ABI classification: HFAs, small aggregates, extension of narrow integers. Shared by every backend. |
| `semantics.rs` | An export of name resolution, compared with the official compiler's `-export-semantics` (`difftest semantics`) |
| `host.rs` | The C-library host used by `vili interp` to run programs in the OIR interpreter |
| `sys.rs` | The few documented calls into the macOS C library (the only `unsafe` in the release binary) |

Unsupported features are detected in the checker and refused with a `[unsupported]` diagnostic that names the feature. They never reach lowering.

## OIR (`crates/oir`)

OIR is a small, typed, backend-neutral IR. A module is a deterministic list of functions, foreign functions, globals and read-only data. A function is a control-flow graph of basic blocks:
- mutable variables are typed *locals*;
- instruction results are single-assignment *values*, used only within their block.

Integers wrap, and memory operations are explicit. Aggregates live in memory, as stack slots and data. The `context` pointer and multiple results are explicit parameters. Lowering legalizes the language down to a few dozen instruction kinds, so every backend implements the same small set.

- **Verifier** (`verify.rs`): checks every module before it reaches a backend or the interpreter. It checks id ranges, that each value is defined once and used only later in its block, operand and result types, and call signatures. A failure is always a compiler bug.
- **Interpreter** (`interp.rs`): executes OIR directly. It is the oracle that every backend is compared against in the random-module tests. It cannot run programs that use `base:runtime`.
- **Printer** (`print.rs`): `vili build --emit-oir PATH|-`; `--emit-oir-opt PATH|-` prints the OIR after the cleanup below, as the native backend compiles it.
- **Cleanup** (`opt.rs`, M6): a block-local pass the native backend's default mode runs on a copy of each function before code generation: store-to-load forwarding on stack slots whose address never escapes, copy expansion, forwarding of locals within a block, constant folding with the interpreter's own evaluation functions, address folding and dead-code removal. It changes no control flow and moves no code. Its output must verify, and the interpreter must print the same before and after (`difftest oir`/`oirmem`).

Its memory model is described in [OIR-MEMORY.md](OIR-MEMORY.md).

## Native backend (`crates/codegen_native`)

The backend makes one forward pass per function, in the style of a baseline compiler. Instruction selection, register assignment and encoding happen together (`func.rs`). Frame and branch fixups follow, then the Mach-O object with relocations and compact unwind information (`macho.rs`). The instruction encoder (`enc.rs`) is Vili's own, and each instruction form is validated against `llvm-mc` and `clang`. The `object` crate is used only to serialize the Mach-O file.

The backend has two register modes:
- `native` (the default), which since M6 first runs the OIR cleanup (`oir::opt`);
- `native-baseline`, a simpler mode kept for comparison. It compiles the OIR unchanged and stays the unoptimized reference.

Since M6 the backend also relaxes out-of-range conditional branches, probes frames larger than 4 KiB, and treats calls that never return (failed bounds checks) as cold.

Details: [NATIVE-BACKEND.md](NATIVE-BACKEND.md). Calling conventions: [ABI.md](ABI.md).

There is no debug information and no global optimizer: no inlining, no cross-block value propagation, no loop optimizations.

## Testing oracles

Correctness is established by comparison rather than by review:

| Oracle | Compares | Harness |
|---|---|---|
| Official compiler | Output and exit status of programs built by both compilers | `difftest corpus`, `gen`, `sem`, `abi`, `layout` |
| OIR interpreter | The interpreter against every backend on random OIR | `difftest oir`, `oirmem`, `bench-check` |
| Assemblers | Every encoded instruction against `llvm-mc` and `clang` | `difftest enc` |
| Fuzzing | Mutated programs through the checker and every backend | `difftest fuzz`, `covfuzz` |
| Unwinding | Compact unwind entries against the system unwinder | `difftest unwind` |

`m3/verify.sh` runs all of them with fixed seeds, together with fmt, Clippy and the tests in every build configuration. The corpus is described in [../tests/README.md](../tests/README.md).
