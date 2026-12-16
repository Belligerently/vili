# Vili

An independent Odin compiler written in Rust, designed for fast compilation, low memory consumption and original native code generation.

> **Status: experimental, pre-alpha.** Vili compiles only a subset of the Odin language: one package (a file or a directory) using scalars, pointers, arrays, slices, strings, structs, unions, enums, distinct types and bit_sets, without the Odin runtime. It cannot build real Odin programs or the Odin standard library. Do not use it for anything that matters.

Vili is an independent implementation of the [Odin programming language](https://odin-lang.org). It is not a fork of Odin, not a new language, and not affiliated with or endorsed by the Odin project. The official Odin compiler is the reference for Vili's behaviour.

## Motivation

The official Odin compiler already has a fast, multithreaded frontend, and spends most of a debug build inside LLVM. Vili aims to show that an original backend, written specifically for Odin, can make debug builds much faster and lighter than an LLVM-based pipeline while staying compatible with existing Odin code. Later goals are incremental compilation and low peak memory. Every design decision is gated on measurements: see the milestone reports below.

## Status

| Area | State |
|---|---|
| Language | The M1 scalar subset ([docs/M1-SUBSET.md](docs/M1-SUBSET.md)) plus, since M3B: pointers, fixed arrays, slices, strings, structs (`#packed`, `#align`, `#raw_union`), tagged unions and type switches, enums, distinct types, bit_sets, procedure groups, multiple and named results, aggregate parameters and results, `defer`, and one package made of several files. Calls to C through `foreign import`. Details: [docs/M3B-PROGRESS.md](docs/M3B-PROGRESS.md). |
| Not yet supported | `import` and other packages, the runtime-backed features (`context` contents, maps, dynamic arrays, `any`, type information), polymorphism, procedure values, `when`, `using`, `base:runtime`, `core:` libraries and debug info, among much else. Anything outside the subset is rejected with an `unsupported` error rather than compiled. |
| Runtime | *Subset mode*: Vili emits a C `main` directly. The real `base:runtime` is not compiled yet (planned for M4). |
| Code generation | Original AArch64 backend (`native`), plus the temporary Cranelift backend kept for differential testing. Both use one shared Apple arm64 calling-convention component ([docs/ABI.md](docs/ABI.md)). |
| Incremental compilation | Not implemented (planned for M7). |
| Platform | macOS on Apple Silicon (arm64) only. |

## Architecture

```
Odin source ─► lexer ─► parser ─► semantic analysis ─► OIR ─► verifier
                                                                 │
           ┌─────────────────────────────────────────────────────┤
           ▼                              ▼                      ▼
   native backend (original)     Cranelift (temporary)    OIR interpreter
           │                              │               (test oracle)
           ▼                              ▼
       Mach-O object  ──────────►  Apple linker (via clang)  ──►  executable
```

| Crate | Role |
|---|---|
| [`crates/vili`](crates/vili) | Lexer, parser, semantic analysis, lowering to OIR, and the `vili` command-line driver |
| [`crates/oir`](crates/oir) | OIR, a small backend-neutral intermediate representation, with a verifier, an interpreter and a text printer |
| [`crates/codegen_native`](crates/codegen_native) | The original AArch64 backend: instruction selection, register allocation and machine-code encoding, all written for Vili. It writes Mach-O objects with the [`object`](https://crates.io/crates/object) crate. It uses no LLVM, no Cranelift and no external assembler. |
| [`crates/codegen_cranelift`](crates/codegen_cranelift) | A temporary backend built on Cranelift, kept as an independent second code generator for differential testing and comparison. It can be compiled out. |
| [`crates/difftest`](crates/difftest) | Differential testing, fuzzing, encoder validation and benchmarking harness |

Vili still needs Apple's toolchain to produce an executable: `vili build` links the object with `clang`, which runs Apple `ld` and ad-hoc signs the result.

The design of the native backend is described in [docs/NATIVE-BACKEND.md](docs/NATIVE-BACKEND.md).

## Building

Requirements:
- A Mac with Apple Silicon.
- Rust 1.97 or newer.
- Xcode Command Line Tools (`clang` and `ld`).

```sh
cargo build --release
./target/release/vili --version
```

This builds Vili with both backends. A native-only build has no Cranelift or LLVM code in its dependency graph:

```sh
cargo build --release -p vili --no-default-features --features native
```

To install the `vili` executable into `~/.cargo/bin`:

```sh
cargo install --path crates/vili
```

## Usage

```sh
vili build hello.odin -o hello                    # compile and link an executable (native backend)
vili build mypkg/ -o app                          # a directory: one package of several .odin files
vili check hello.odin                             # parse and type-check only
vili interp hello.odin                            # run in the OIR interpreter
vili --backends                                   # list the compiled-in code generators
vili --help
```

`--backend` selects the code generator explicitly. A backend that is not compiled in is an error, never a silent fallback.

`native` is the default backend (since the M3 review). Pass `--backend cranelift` to use the temporary Cranelift backend in a build that includes it. A build without the native backend defaults to `cranelift`.

A program inside the subset, for example:

```odin
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

fib :: proc(n: i32) -> i32 {
	if n < 2 { return n }
	return fib(n - 1) + fib(n - 2)
}

main :: proc() {
	printf("fib(30) = %d\n", fib(30))
}
```

## Testing

Unit and integration tests:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p vili -p oir -p codegen_native --no-default-features --features vili/native   # native-only
cargo test -p vili -p oir --no-default-features                                            # frontend and interpreter only
```

Correctness rests on differential testing against the official compiler. The harness compares the official compiler, the OIR interpreter and every Vili backend on the test corpus, on randomly generated programs, on a randomized C↔Odin calling-convention matrix, and on random OIR. It also checks every instruction encoding against `llvm-mc` and `clang`. This needs:
- the official Odin release `dev-2026-12` (commit `709b1cf`). Put it in `third_party/odin-release/` as described in [m0/README.md](m0/README.md), or point the `ODIN` environment variable at it;
- Homebrew `llvm@22` (`llvm-mc`, test-only).

```sh
cargo build --release
./target/release/difftest corpus          # tests/odin: run, abi, reject, unsupported and package programs
./target/release/difftest gen 2100 2026   # 2,100 generated scalar programs
./target/release/difftest sem 300 2026    # 300 generated programs over the M3B features
./target/release/difftest layout 300 2026 # type-layout probes (sizes, alignments, offsets)
bash m3/verify.sh                         # the full M3 verification suite (about an hour)
```

See [tests/README.md](tests/README.md) and [m2/README.md](m2/README.md).

## Performance

These are M2 measurements on one MacBook Air (M2, 8 GB), from [the M2 Gate B report](m2/report/M2-GateB-report.md). They cover only the scalar subset Vili supports today.

| Measurement | Result |
|---|---|
| Backend compile speed, native vs Cranelift, on identical verified OIR | 12.9× faster (geometric mean over 25 workloads; range 8.3–21.9×) |
| End-to-end `vili build` of S5, a generated 5,500-procedure program | 2.10× faster with the native backend than with Vili's Cranelift backend (201.8 vs 423.7 ms) |
| Memory allocated by the backend | 6–15× less in total than Cranelift. Peak memory is *not* consistently lower: it ranges from 0.45× to 2.1× of Cranelift's. |
| Generated-code speed | About the same as Cranelift on seven scalar runtime workloads (geometric-mean time 0.60 vs 0.62 of the official compiler's `-o:none`) |
| Native backend size | About 2,639 lines of Rust, with no `unsafe` code |

These results do **not** show that Vili is faster than the official Odin compiler. The official compiler compiles its runtime, generates debug information, supports the whole language and runs LLVM. Vili does none of that yet, so end-to-end comparisons against it are not equal work.

Method, raw data and reproduction commands: [m2/report/M2-GateB-report.md](m2/report/M2-GateB-report.md) (§16–20) and [m2/README.md](m2/README.md). The reference compiler's own profile on this machine is in [m0/report/](m0/report).

## Compatibility and limitations

- Only the language subset described above is supported. Unsupported constructs are rejected, never miscompiled knowingly.
- Types larger than 2 GiB are refused (OIR sizes are 32-bit).
- Diagnostics aim for the same position and category as the official compiler, not identical wording.
- Behaviour is checked against one pinned official release, `dev-2026-12` (`709b1cf`).
- No debug information (DWARF). The native backend emits compact unwind information only.
- Only Apple Silicon macOS is supported, and Apple's linker is required.
- Vili deliberately differs from the official compiler where the official compiler has a bug. Examples: it zero-extends narrow unsigned results of exported `proc "c"` procedures, and passes small aggregates to C in 8-byte stack slots, as the C ABI requires (see [docs/ABI.md](docs/ABI.md)).

## Roadmap

See [ROADMAP.md](ROADMAP.md). M0–M4 are complete; M5 (standard library compatibility) is in progress. It is followed by M5.5 (stabilization and a final audit) and, only with explicit approval, a first public alpha. Later milestones cover native backend parity, incremental compilation, broader language coverage, optimized builds and more platforms. No release dates are planned.

## Project history and documents

| Document | Contents |
|---|---|
| [m0/report/](m0/report) | M0: benchmarks of the official compiler on this machine |
| [m1/report/M1-report.md](m1/report/M1-report.md) | M1: the minimal end-to-end compiler |
| [m2/report/M2-GateB-report.md](m2/report/M2-GateB-report.md) | M2: the original native backend and the Gate B assessment |
| [m3/report/M3A-report.md](m3/report/M3A-report.md) | M3A: frontend architecture and backend efficiency (behavior-preserving) |
| [m3/report/M3-report.md](m3/report/M3-report.md) | M3 (M3A and M3B): type system, memory operations and the shared ABI |
| [docs/](docs) | Language subset, native backend design, provenance, progress logs |

Milestones M0–M2 were completed before the project was named Vili. Their reports, progress logs and raw data use the earlier working name, `odinc`, for the compiler binary and crate. They are kept unchanged as historical records.

## Development with AI assistance

Vili is developed with extensive AI assistance: most of the code, tests and documentation were written by Anthropic's Claude through Claude Code, directed and reviewed by the project's maintainer. Because of this, the project relies on independent checks rather than on review alone: differential testing against the official compiler, randomized and fuzz testing, validation of every instruction encoding against two assemblers, and recorded, reproducible measurements.

## License

**No license has been chosen yet.** Until one is, the code is not open source, and no permission to use, copy, modify or distribute it is granted. Third-party components keep their own licenses. Upstream Odin (zlib) informed the reimplemented behaviour but is not included in this repository. See [docs/PROVENANCE.md](docs/PROVENANCE.md).

## Contributing and security

See [CONTRIBUTING.md](CONTRIBUTING.md) and [SECURITY.md](SECURITY.md).
