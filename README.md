# Vili

An independent Odin compiler written in Rust, designed for fast compilation, low memory consumption and original native code generation.

> **Status: alpha (0.1.0-alpha.1 release candidate, not yet published).** Vili compiles a growing subset of Odin for Apple Silicon macOS, including the unmodified official `base:runtime` and programs that use `core:fmt`, `core:strings`, `core:os`, `core:mem`, `core:strconv` and other standard packages. Many language and library features are still missing, and they are refused with an explicit `unsupported` error rather than miscompiled. See [docs/release/KNOWN-LIMITATIONS.md](docs/release/KNOWN-LIMITATIONS.md) before relying on it.

Vili is an independent implementation of the [Odin programming language](https://odin-lang.org). It is not a fork of Odin, not a new language, and not affiliated with or endorsed by the Odin project. The official Odin compiler is the reference for Vili's behaviour.

## Motivation

The official Odin compiler already has a fast, multithreaded frontend, and spends most of a debug build inside LLVM. Vili aims to show that an original backend, written specifically for Odin, can make debug builds much faster and lighter than an LLVM-based pipeline while staying compatible with existing Odin code. Later goals are incremental compilation and low peak memory. Every design decision is gated on measurements: see the milestone reports below.

## Status

| Area | State |
|---|---|
| Language | Most of the core language: structs, unions, enums, bit_sets, arrays, slices, dynamic arrays, maps, strings, `any`, type information and reflection, procedure groups, parametric polymorphism with `where` clauses, polymorphic structs and unions, `using` struct fields, `defer`, `or_return`/`or_else`, `when`, `#config`/`-define`, enumerated arrays, 128-bit integers, endian-specific types, thread-local storage and C interop through `foreign import`. |
| Not yet supported | Atomics (so `core:sync`, `core:thread` and `core:crypto`), `[dynamic; N]T` (so `core:nbio` and networking), `bit_field`, `#soa`, matrices, most SIMD, Objective-C, inline `asm`, `#load` and `#exists`, procedures as constant polymorphic parameters, and others: [docs/release/KNOWN-LIMITATIONS.md](docs/release/KNOWN-LIMITATIONS.md). Each is refused with an `unsupported` diagnostic. |
| Runtime and libraries | The official `base:runtime` and `core:` packages of Odin `dev-2026-12`, compiled unmodified. Compatibility results: [docs/release/COMPATIBILITY.md](docs/release/COMPATIBILITY.md). |
| Code generation | An original AArch64 backend (`native`): no LLVM, no Cranelift, no external assembler. The temporary Cranelift backend is kept in development builds for differential testing; the release binary is native-only. |
| Debug information, optimization | Neither yet. Generated code is unoptimized, like the official compiler's `-o:none`, but slower: 1.05–1.63× its run time on the M5.5 benchmark programs. |
| Incremental compilation | Not implemented (planned for M7). |
| Platform | macOS on Apple Silicon (arm64) only. Linking uses Apple's Command Line Tools (`clang`, `ld`). |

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

## Installing

Release archives contain the native-only `vili` executable and the Odin `base` and `core` libraries it compiles against. Installation, requirements (including Apple's Command Line Tools) and a first program: [docs/release/INSTALL.md](docs/release/INSTALL.md).

## Building from source

Requirements:
- A Mac with Apple Silicon.
- Rust 1.97 or newer.
- Xcode Command Line Tools (`clang` and `ld`).
- The Odin `dev-2026-12` sources (`base/` and `core/`), pointed to by `ODIN_ROOT`. A development build also finds them in `third_party/odin`, if that pinned checkout exists (see [m0/README.md](m0/README.md)).

```sh
cargo build --release
./target/release/vili --version
```

This builds Vili with both backends. The release configuration is native-only, with no Cranelift or LLVM code in its dependency graph:

```sh
cargo build --release -p vili --no-default-features --features native
```

`release/build.sh` builds the release archive: twice, checking that the builds are identical, then staged with the Odin libraries, notices and checksums. It publishes nothing.

## Usage

```sh
vili run hello.odin                               # build and run
vili build hello.odin -out:hello                  # compile and link an executable
vili build mypkg/                                 # a directory: one package of several .odin files
vili check mypkg/                                 # parse and type-check only
vili test mypkg/                                  # run the package's @(test) procedures
vili build app/ -collection:libs=./libs -define:DEBUG=true
vili --help
```

Most of the official compiler's option spellings are accepted (`-out:`, `-define:`, `-collection:`, `-file`, `-no-entry-point`, ...). Options that Vili cannot honour either warn that they have no effect or are refused: `vili --help` lists which. `--backend` selects the code generator in builds that include several. A backend that is not compiled in is an error, never a silent fallback.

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
./target/release/difftest corpus          # tests/odin: run, runtime, abi, reject, unsupported and package programs
./target/release/difftest gen 2100 2026   # 2,100 generated scalar programs
./target/release/difftest sem 300 2026    # 300 generated programs over the M3B features
./target/release/difftest layout 300 2026 # type-layout probes (sizes, alignments, offsets)
bash m3/verify.sh                         # the full M3 verification suite (about an hour)
```

See [tests/README.md](tests/README.md) and [m2/README.md](m2/README.md).

## Performance

Current measurements, from the M5.5 release benchmarks on one MacBook Air (M2, 8 GB), are in [m5.5/report/M5.5-report.md](m5.5/report/M5.5-report.md). The earlier backend measurements are in [the M2 Gate B report](m2/report/M2-GateB-report.md) and [the M4](m4/report/M4-report.md) and [M5](m5/report/M5-report.md) reports.

These results do **not** show that Vili is generally faster than the official Odin compiler. Vili supports less of the language, generates no debug information and does not optimize, so the two compilers do not do equal work. Every number comes with its workload, configuration and raw data.

## Compatibility and limitations

- Constructs outside what Vili implements are rejected with an `unsupported` diagnostic. They are never miscompiled knowingly.
- Behaviour is checked against one pinned official release, `dev-2026-12` (`709b1cf`).
- Diagnostics aim for the same position and category as the official compiler, not identical wording. Vili stops at the first error.
- No debug information (DWARF) and no optimizer. The native backend emits compact unwind information only.
- Only Apple Silicon macOS is supported, and Apple's linker is required.
- Vili deliberately differs from the official compiler where the official compiler has a bug. Examples: it zero-extends narrow unsigned results of exported `proc "c"` procedures, and passes small aggregates to C in 8-byte stack slots, as the C ABI requires (see [docs/ABI.md](docs/ABI.md)).
- The full list: [docs/release/KNOWN-LIMITATIONS.md](docs/release/KNOWN-LIMITATIONS.md).

## Roadmap

See [ROADMAP.md](ROADMAP.md). M0–M5 are complete. M5.5 (stabilization, release preparation and a final audit) has prepared a local release candidate, which is published only with explicit approval. Later milestones cover native backend parity, incremental compilation, broader language coverage, optimized builds and more platforms. No release dates are planned.

## Project history and documents

| Document | Contents |
|---|---|
| [m0/report/](m0/report) | M0: benchmarks of the official compiler on this machine |
| [m1/report/M1-report.md](m1/report/M1-report.md) | M1: the minimal end-to-end compiler |
| [m2/report/M2-GateB-report.md](m2/report/M2-GateB-report.md) | M2: the original native backend and the Gate B assessment |
| [m3/report/M3A-report.md](m3/report/M3A-report.md) | M3A: frontend architecture and backend efficiency (behavior-preserving) |
| [m3/report/M3-report.md](m3/report/M3-report.md) | M3 (M3A and M3B): type system, memory operations and the shared ABI |
| [m4/report/M4-report.md](m4/report/M4-report.md) | M4: the unmodified official `base:runtime` |
| [m5/report/M5-report.md](m5/report/M5-report.md) | M5: standard library compatibility and the pre-alpha audit |
| [m5.5/report/M5.5-report.md](m5.5/report/M5.5-report.md) | M5.5: stabilization, release preparation and the final audit |
| [docs/release/](docs/release) | Release notes, installation, compatibility matrix and known limitations |
| [docs/](docs) | Language subset, native backend design, provenance, progress logs |

Milestones M0–M2 were completed before the project was named Vili. Their reports, progress logs and raw data use the earlier working name, `odinc`, for the compiler binary and crate. They are kept unchanged as historical records.

## Development with AI assistance

Vili is developed with extensive AI assistance: most of the code, tests and documentation were written by Anthropic's Claude through Claude Code, directed and reviewed by the project's maintainer. Because of this, the project relies on independent checks rather than on review alone: differential testing against the official compiler, randomized and fuzz testing, validation of every instruction encoding against two assemblers, and recorded, reproducible measurements.

## License

**No license has been chosen yet.** Until one is, no permission to use, copy, modify or distribute Vili's code is granted. Third-party components keep their own licenses. Upstream Odin (zlib) informed the reimplemented behaviour; its source is not included in this repository. Release archives include upstream's unmodified `base` and `core` libraries under their own licences. See [docs/PROVENANCE.md](docs/PROVENANCE.md).

## Contributing and security

See [CONTRIBUTING.md](CONTRIBUTING.md) and [SECURITY.md](SECURITY.md).
