# Vili

An independent Odin compiler written in Rust, featuring an original native code generation backend.

> **Status: alpha.** Vili compiles a subset of [Odin](https://odin-lang.org) for Apple Silicon macOS. That subset includes the unmodified official `base:runtime` and programs that use `core:fmt`, `core:strings`, `core:os`, `core:mem`, `core:strconv` and other standard packages. Many language and library features are still missing; each one is refused with an explicit `[unsupported]` error rather than compiled incorrectly. Vili is **not production-ready and not fully compatible with Odin**. Read [docs/release/KNOWN-LIMITATIONS.md](docs/release/KNOWN-LIMITATIONS.md) before relying on it.

Vili is an independent implementation of the Odin programming language. It is not a fork of Odin and not a new language. It is **not affiliated with or endorsed by the Odin project**. The official Odin compiler, release `dev-2026-12` (commit `709b1cf`), is the reference for Vili's behaviour.

## Why

The official Odin compiler has a fast, multithreaded frontend, but most of a debug build is spent inside LLVM. Vili tests whether an original code generator, written specifically for Odin, can make debug builds faster and lighter while staying compatible with existing Odin code. Later goals are incremental compilation and lower peak memory. Design decisions are gated on recorded measurements (see [Documentation](#documentation)).

## Status

| Area | State |
|---|---|
| Language | Most of the core language: structs, unions, enums, bit_sets, arrays, slices, dynamic arrays, maps, strings, `any`, type information and reflection, procedure groups, parametric polymorphism with `where` clauses, polymorphic structs and unions, `using` struct fields, `defer`, `or_return`/`or_else`, `when`, `#config`/`-define`, enumerated arrays, 128-bit integers, endian-specific types, thread-local storage, and C interop through `foreign import`. |
| Not yet supported | Atomics (so `core:sync`, `core:thread` and `core:crypto`), `[dynamic; N]T` (so `core:nbio` and networking), dynamic literals, `bit_field`, `#soa`, matrices, most SIMD, Objective-C, inline `asm`, `#load` and `#exists`, procedures as constant polymorphic parameters, and others. Each is refused with an `[unsupported]` diagnostic. |
| Runtime and libraries | The official `base:runtime` and `core:` packages of Odin `dev-2026-12`, compiled unmodified. Measured results: [docs/release/COMPATIBILITY.md](docs/release/COMPATIBILITY.md). |
| Code generation | An original AArch64 backend: Vili's own instruction selection, register allocation and machine-code encoding, with no LLVM, no Cranelift and no external assembler. A Cranelift backend is kept in development builds for differential testing only; release builds are native-only. |
| Debug information, optimization | No debug information yet. One code quality level: block-local cleanup and register allocation, no inlining or global optimization. Generated code runs 0.23–0.93× as long as official `-o:none` code on the 12 benchmark programs, and 0.55–1.19× as long as official `-o:minimal` code (slower only on the map-heavy RS1); Apple Clang `-O1` is faster on 7 of the 9 paired C/Odin kernels. |
| Incremental compilation | Not implemented (planned), and compilation is single-threaded. |
| Platform | macOS 11 or later on Apple Silicon (arm64) only. Linking uses Apple's Command Line Tools (`clang`, `ld`). |

## Installing

The latest alpha, `v0.1.0-alpha.2`, is available as a prebuilt archive for Apple Silicon macOS from the [releases page](https://github.com/Belligerently/vili/releases). It contains the native-only `vili` executable and the Odin `base` and `core` libraries it compiles against. Installation and requirements: [docs/release/INSTALL.md](docs/release/INSTALL.md).

## Building from source

Requirements:
- A Mac with Apple Silicon.
- Rust 1.97 or newer.
- The Xcode Command Line Tools (`xcode-select --install`), for `clang` and `ld`.
- The Odin `dev-2026-12` library sources (`base/` and `core/`).

```sh
git clone https://github.com/Belligerently/vili.git
cd vili
git clone --depth 1 --branch dev-2026-12 https://github.com/odin-lang/Odin.git third_party/odin
cargo build --release
./target/release/vili version
```

A development build finds the Odin libraries in `third_party/odin`. Otherwise, set `ODIN_ROOT` to an Odin `dev-2026-12` tree.

The default build includes both backends. A native-only build has no Cranelift or LLVM code in its dependency graph:

```sh
cargo build --release -p vili --no-default-features --features native
```

`release/build.sh` builds the release archive. It builds the compiler twice and checks that the two builds are identical, then stages the executable with the Odin libraries, licences, notices and checksums. It publishes nothing.

## Usage

```odin
// hello.odin
package main

import "core:fmt"

main :: proc() {
	fmt.println("Hellope!")
}
```

```sh
vili run hello.odin                 # build and run
vili build hello.odin -out:hello    # compile and link an executable
vili build mypkg/                   # a directory: one package of several .odin files
vili check mypkg/                   # parse and type-check only
vili test mypkg/                    # run the package's @(test) procedures
vili build app/ -collection:libs=./libs -define:DEBUG=true
vili --help
```

Vili accepts most of the official compiler's option spellings (`-out:`, `-define:`, `-collection:`, `-file`, `-no-entry-point`, …). Options that Vili cannot honour are either refused or accepted with a warning that they have no effect; `vili --help` lists which. In builds with several code generators, `--backend` selects one. Asking for a backend that is not compiled in is an error; Vili never falls back to another backend silently.

## Testing

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p vili -p oir -p codegen_native --no-default-features --features vili/native   # native-only
cargo test -p vili -p oir --no-default-features                                            # frontend and interpreter only
```

Correctness rests on differential testing against the official compiler. The `difftest` harness compares the official compiler, the OIR interpreter and every Vili backend on:
- the test corpus (`tests/odin`);
- randomly generated programs;
- a randomized C↔Odin calling-convention matrix;
- random OIR.

It also checks every instruction encoding against `llvm-mc` and `clang`. The differential suites need the official Odin `dev-2026-12` release binary, and the encoder check needs `llvm-mc` (Homebrew `llvm@22`). [m0/README.md](m0/README.md) describes the expected layout.

```sh
cargo build --release
./target/release/difftest corpus          # tests/odin: run, runtime, abi, reject, unsupported and package programs
./target/release/difftest gen 2100 2026   # generated programs
./target/release/difftest sem 300 2026    # generated programs over aggregates, pointers and calls
bash m3/verify.sh                         # the full verification suite (about 15 minutes)
```

See [tests/README.md](tests/README.md).

## Performance

All measurements were made on one MacBook Air (M2, 8 GB, macOS 27.2) on AC power, with the official compiler `dev-2026-12` as the baseline, for v0.1.0-alpha.2. Three standard-library programs (sorting with a map, a `fmt` string builder, `strconv`):

| | Official `-o:none` | Official `-o:minimal` | Vili |
|---|---:|---:|---:|
| Whole build, wall time (compile and link) | 234–245 ms | 208–220 ms | 91–98 ms |
| Compiler instructions retired (link excluded) | 5.3–5.8 billion | 4.5–5.0 billion | 0.64–0.70 billion |
| Compiler peak memory | 293–309 MiB | 292–307 MiB | 41–42 MiB |
| Run time of the generated code | 1× | 0.62–0.69× | 0.34–0.83× |

On generated programs of 104k and 208k lines, a whole Vili build took 254 and 508 ms (official `-o:none`: 4.1 and 8.4 s), with 145 and 273 MiB of peak memory (official: 593 and 1,039 MiB).

**These results do not show that Vili is generally faster than the official compiler.**
- **Unequal work.** Vili supports less of the language, checks library code only as far as a program reaches it, generates no debug information and has no optimizing mode.
- **Few programs.** The workloads are small or generated; most of the small programs' compile time is spent on library code.
- **Generated code.** It beats official `-o:none` on these programs, but official `-o:minimal` is faster on one of the three above, and Apple Clang `-O1` on 7 of 9 paired C/Odin kernels. Part of the improvement since alpha.1 comes from honouring the libraries' own `#no_bounds_check`, as official Odin does.

Method, workloads, raw data and the comparison with Apple Clang: [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

## Compatibility and limitations

- Constructs that Vili does not implement are rejected with an `[unsupported]` diagnostic. None is knowingly miscompiled.
- Behaviour is checked against one pinned official release, `dev-2026-12` (`709b1cf`).
- Diagnostics aim for the same position and category as the official compiler, not identical wording. Vili stops at the first error.
- There is no debug information (DWARF) and no optimizing mode (`-o:speed` and `-o:size` are accepted with a warning). The native backend emits compact unwind information only.
- Only Apple Silicon macOS is supported, and Apple's linker is required.
- Where the official compiler has a calling-convention bug, Vili follows the C ABI instead. Two examples: it zero-extends narrow unsigned results of exported `proc "c"` procedures, and it passes small aggregates to C in 8-byte stack slots ([docs/ABI.md](docs/ABI.md)).
- Full lists: [docs/release/COMPATIBILITY.md](docs/release/COMPATIBILITY.md) and [docs/release/KNOWN-LIMITATIONS.md](docs/release/KNOWN-LIMITATIONS.md).

## Documentation

| Document | Contents |
|---|---|
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | How the compiler is organized: pipeline, crates, testing oracles |
| [docs/NATIVE-BACKEND.md](docs/NATIVE-BACKEND.md), [docs/ABI.md](docs/ABI.md), [docs/OIR-MEMORY.md](docs/OIR-MEMORY.md) | The native backend, the calling conventions and the IR's memory model |
| [docs/release/](docs/release) | Release notes, installation, compatibility matrix and known limitations |
| [docs/BENCHMARKS.md](docs/BENCHMARKS.md) | Benchmark methodology and current results |
| [docs/PROVENANCE.md](docs/PROVENANCE.md) | Where every piece of the repository comes from, and its licence |
| [ROADMAP.md](ROADMAP.md) | Milestones, completed and planned |
| [docs/README.md](docs/README.md) | Index of all documents, current and historical |

The `m0/` to `m6.5/` directories hold the **historical record** of each milestone: its brief, reports, scripts and raw measurements, as recorded at the time. Their numbers describe the compiler at that milestone. The documents above describe the current state. The most recent milestone report is [m6.5/report/M6.5-report.md](m6.5/report/M6.5-report.md); changes per release are in [CHANGELOG.md](CHANGELOG.md). Milestones M0–M2 predate the name Vili and use the working name `odinc`.

## Roadmap

See [ROADMAP.md](ROADMAP.md). Milestones M0–M6.5 are complete, and two alphas have been released (`v0.1.0-alpha.1`, `v0.1.0-alpha.2`). Planned next:
- incremental compilation;
- broader language coverage;
- optimized builds;
- more platforms.

No release dates are planned.

## Contributing and reporting bugs

Bug reports, especially **miscompilations** (an executable built by Vili that behaves differently from the official compiler's build), and contributions are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md). Report security problems privately, as described in [SECURITY.md](SECURITY.md).

## Development with AI assistance

Vili is developed with extensive AI assistance. Most of the code, tests and documentation were written by Anthropic's Claude through Claude Code, directed and reviewed by the project's maintainer. For that reason, the project relies on independent checks rather than on review alone:
- differential testing against the official compiler;
- randomized and fuzz testing;
- validation of every instruction encoding against two assemblers;
- recorded, reproducible measurements.

## License

Vili is licensed under the [Apache License, Version 2.0](LICENSE). Copyright 2026 Belligerently and the Vili contributors; see [NOTICE](NOTICE).

Third-party components keep their own licences:
- **Odin libraries.** Release archives include upstream Odin's `base` and `core` libraries, unmodified, under their own licences (zlib, and the licence files inside them).
- **Rust crates** used by Vili keep their licences.
- **The official compiler's source** is not included. Vili reimplements, in Rust, behaviour studied in that source, which is under the zlib licence.

Details, including what programs built by Vili contain: [docs/PROVENANCE.md](docs/PROVENANCE.md).
