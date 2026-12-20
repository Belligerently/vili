# Vili

An independent Odin compiler written in Rust, featuring an original native code generation backend.

> **Status: alpha.** Vili compiles a subset of [Odin](https://odin-lang.org) for Apple Silicon macOS. That subset includes the unmodified official `base:runtime` and much of `core:`. In milestone M7 (not yet released), two of four pinned real-world projects, [ols](https://github.com/DanielGavin/ols) and [odin-http](https://github.com/laytan/odin-http)'s minimal server, built unmodified and passed functional checks against the official compiler's builds. Language and library features are still missing, among them Objective-C interop, matrices, much of SIMD and inline assembly; each one is refused with an explicit `[unsupported]` error rather than compiled incorrectly. Vili is **not production-ready and not fully compatible with Odin**. Read [docs/release/KNOWN-LIMITATIONS.md](docs/release/KNOWN-LIMITATIONS.md) before relying on it.

**How Vili was built and what the evidence shows:** [RESEARCH.md](RESEARCH.md) is the research record and evidence index. To check the results yourself, see [VERIFYING.md](VERIFYING.md); to review the code, [REVIEW-GUIDE.md](REVIEW-GUIDE.md).

Vili is an independent implementation of the Odin programming language. It is not a fork of Odin and not a new language. It is **not affiliated with or endorsed by the Odin project**. The official Odin compiler, release `dev-2026-12` (commit `709b1cf`), is the reference for Vili's behaviour.

## Why

The official Odin compiler has a fast, multithreaded frontend, but most of a debug build is spent inside LLVM. Vili tests whether an original code generator, written specifically for Odin, can make debug builds faster and lighter while staying compatible with existing Odin code. Later goals are incremental compilation and lower peak memory. Design decisions are gated on recorded measurements (see [Documentation](#documentation)).

## Status

This table describes the development state at the end of M7. The latest release, `v0.1.0-alpha.2`, predates M7 and lacks the features marked M7; see [CHANGELOG.md](CHANGELOG.md).

| Area | State |
|---|---|
| Language | Most of the core language: structs, unions, enums, bit_sets, arrays, slices, dynamic arrays, maps, strings, `any`, type information and reflection, procedure groups, parametric polymorphism with `where` clauses, polymorphic structs and unions, `using` struct fields, `defer`, `or_return`/`or_else`, `when`, `#config`/`-define`, enumerated arrays, 128-bit integers, endian-specific types, thread-local storage, and C interop through `foreign import`. Added in M7: `[dynamic; N]T`, dynamic array and map literals, atomics, `bit_field`, `#align` up to 4096, most `#soa` forms, array arithmetic, `#load`/`#exists`/`#load_directory`/`#location`, complex and quaternion arithmetic, foreign variables, and others. |
| Not yet supported | Objective-C, matrices, comprehensive SIMD (38 `simd_*` intrinsics, `#simd` parameters of `"c"` procedures, NEON intrinsics), inline `asm` and `syscall`, `#soa` pointers, 16-byte atomics, static and shared library build modes, procedures as constant polymorphic parameters, and others. Each is refused with an `[unsupported]` diagnostic. |
| Runtime and libraries | The official `base:runtime` and `core:` packages of Odin `dev-2026-12`, compiled unmodified. A whole-package check passes for 202 of the 272 `core` directories (74 before M7), including `sync`, `thread`, `net`, `nbio` and `encoding/json`; 55 stop at a named unsupported feature. Measured results: [docs/release/COMPATIBILITY.md](docs/release/COMPATIBILITY.md). |
| Real-world projects (M7) | Built unmodified and checked against official's builds: ols (1081/1081 tests; identical LSP responses in a scripted session) and odin-http's `examples/minimal` (identical HTTP responses). markdown-preview's six test packages pass, but its app needs Objective-C. karl2d does not build (`matrix`, then Objective-C). |
| Code generation | An original AArch64 backend: Vili's own instruction selection, register allocation and machine-code encoding, with no LLVM, no Cranelift and no external assembler. A Cranelift backend is kept in development builds for differential testing only; release builds are native-only. |
| Debug information, optimization | No debug information yet. One code quality level: block-local cleanup and register allocation, no inlining or global optimization. At alpha.2, generated code ran 0.23–0.93× as long as official `-o:none` code on the 12 benchmark programs, and 0.55–1.19× as long as official `-o:minimal` code (slower only on the map-heavy RS1); Apple Clang `-O1` is faster on 7 of the 9 paired C/Odin kernels. M7 did not re-measure wall time; its generated code executes the same number of instructions as alpha.2's within 0.1%, and more instructions than official `-o:minimal` on 4 of the 12 programs. |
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
./target/release/difftest m7fuzz 400 2    # structure-aware generated programs (M7)
scripts/verify.sh quick                   # after scripts/fetch-official.sh: tests, corpus, stdlib smoke check
scripts/verify.sh full                    # everything, with fixed seeds (about 60-90 minutes)
```

See [tests/README.md](tests/README.md). [VERIFYING.md](VERIFYING.md) describes the whole workflow from a clean clone, including fetching and verifying the official compiler and building and testing the real-world projects (`scripts/project-check.sh`). Passing these checks shows agreement with the official compiler on the programs tested; it does not prove Vili correct.

## Performance

All measurements were made on one MacBook Air (M2, 8 GB, macOS 27.2) on AC power, with the official compiler `dev-2026-12` as the baseline.

**Real projects (M7, unreleased).** Whole builds, unmodified, no debug information:

| | Official `-o:none` | Official `-o:minimal` | Vili (M7) |
|---|---:|---:|---:|
| ols: build wall time | 1645 ms | 1632 ms | 445 ms |
| ols: compiler peak memory | 664 MiB | 686 MiB | 134 MiB |
| odin-http `examples/minimal`: build wall time | 495 ms | 435 ms | 184 ms |
| odin-http: compiler peak memory | 364 MiB | 365 MiB | 56 MiB |

The run time of these projects' generated code was not measured. On the alpha.2 benchmark programs, M7's compiler retires 0.6–1.2% more instructions than alpha.2's, and its generated code the same instructions within 0.1%.

**v0.1.0-alpha.2.** Three standard-library programs (sorting with a map, a `fmt` string builder, `strconv`):

| | Official `-o:none` | Official `-o:minimal` | Vili |
|---|---:|---:|---:|
| Whole build, wall time (compile and link) | 234–245 ms | 208–220 ms | 91–98 ms |
| Compiler instructions retired (link excluded) | 5.3–5.8 billion | 4.5–5.0 billion | 0.64–0.70 billion |
| Compiler peak memory | 293–309 MiB | 292–307 MiB | 41–42 MiB |
| Run time of the generated code | 1× | 0.62–0.69× | 0.34–0.83× |

On generated programs of 104k and 208k lines, a whole Vili build took 254 and 508 ms (official `-o:none`: 4.1 and 8.4 s), with 145 and 273 MiB of peak memory (official: 593 and 1,039 MiB).

**These results do not show that Vili is generally faster than the official compiler.**
- **Unequal work.** Vili supports less of the language, checks library code only as far as a program reaches it, generates no debug information and has no optimizing mode. The real-project builds above compare different amounts of work in the same way.
- **Few programs.** The workloads are small or generated; most of the small programs' compile time is spent on library code.
- **Generated code.** At alpha.2 it beat official `-o:none` on these programs in wall time, but official `-o:minimal` is faster on one of the three above, and Apple Clang `-O1` on 7 of 9 paired C/Odin kernels. In M7's instruction counts, Vili's code executes more instructions than official `-o:minimal` on 4 of 12 workloads (up to 1.82×, on RS1). Part of the improvement since alpha.1 comes from honouring the libraries' own `#no_bounds_check`, as official Odin does.

Method, workloads, raw data and the comparison with Apple Clang: [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

## Compatibility and limitations

- Constructs that Vili does not implement are rejected with an `[unsupported]` diagnostic. None is knowingly miscompiled. M7 found and fixed eight silent miscompilations, seven of them older than M7. Two of them were found after the final audit, by a sweep of upstream test packages. Neither the audit nor the test suites can show that none remain.
- Behaviour is checked against one pinned official release, `dev-2026-12` (`709b1cf`).
- Diagnostics aim for the same position and category as the official compiler, not identical wording. Vili stops at the first error.
- There is no debug information (DWARF) and no optimizing mode (`-o:speed` and `-o:size` are accepted with a warning). The native backend emits compact unwind information only.
- Only Apple Silicon macOS is supported, and Apple's linker is required.
- Where the official compiler has a calling-convention bug, Vili follows the C ABI instead. Two examples: it zero-extends narrow unsigned results of exported `proc "c"` procedures, and it passes small aggregates to C in 8-byte stack slots ([docs/ABI.md](docs/ABI.md)). M7 found further defects in the official compiler (for example a crash on `c_va_arg` of a struct, and a bit_set loop that does not terminate); KNOWN-LIMITATIONS.md lists them and what Vili does instead.
- Full lists: [docs/release/COMPATIBILITY.md](docs/release/COMPATIBILITY.md) and [docs/release/KNOWN-LIMITATIONS.md](docs/release/KNOWN-LIMITATIONS.md).

## Documentation

| Document | Contents |
|---|---|
| [RESEARCH.md](RESEARCH.md) | The research record: questions, methods, findings and the evidence for each claim |
| [VERIFYING.md](VERIFYING.md) | How to reproduce the results from a clean clone |
| [REVIEW-GUIDE.md](REVIEW-GUIDE.md) | A guide for compiler developers who want to review the code |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | How the compiler is organized: pipeline, crates, testing oracles |
| [docs/INVARIANTS.md](docs/INVARIANTS.md), [docs/DECISIONS.md](docs/DECISIONS.md) | The invariants the code relies on, and the architectural decisions with their recorded rationale |
| [docs/NATIVE-BACKEND.md](docs/NATIVE-BACKEND.md), [docs/ABI.md](docs/ABI.md), [docs/OIR-MEMORY.md](docs/OIR-MEMORY.md) | The native backend, the calling conventions and the IR's memory model |
| [docs/release/](docs/release) | Release notes, installation, compatibility matrix and known limitations |
| [docs/BENCHMARKS.md](docs/BENCHMARKS.md) | Benchmark methodology and current results |
| [docs/PROVENANCE.md](docs/PROVENANCE.md) | Where every piece of the repository comes from, and its licence |
| [ROADMAP.md](ROADMAP.md) | Milestones, completed and planned |
| [docs/README.md](docs/README.md) | Index of all documents, current and historical |

The `m0/` to `m7/` directories hold the **historical record** of each milestone: its brief, reports, scripts and raw measurements, as recorded at the time. Their numbers describe the compiler at that milestone. The documents above describe the current state. For M7, see [m7/report/WORKLOG.md](m7/report/WORKLOG.md), the final audit [m7/report/M7-AUDIT.md](m7/report/M7-AUDIT.md) and the results under [m7/results/](m7/results); the most recent full milestone report is [m6.5/report/M6.5-report.md](m6.5/report/M6.5-report.md). Changes per release, and a draft for the next one, are in [CHANGELOG.md](CHANGELOG.md). Milestones M0–M2 predate the name Vili and use the working name `odinc`.

## Roadmap

See [ROADMAP.md](ROADMAP.md). Milestones M0–M7 are complete, and two alphas have been released (`v0.1.0-alpha.1`, `v0.1.0-alpha.2`); M7 is not released yet. Planned next:
- incremental compilation;
- broader language coverage (Objective-C, matrices, comprehensive SIMD, inline assembly);
- optimized builds, including specialised map lowering;
- more platforms.

No release dates are planned.

## Contributing and reporting bugs

Bug reports, especially **miscompilations** (an executable built by Vili that behaves differently from the official compiler's build), and contributions are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md). Report security problems privately, as described in [SECURITY.md](SECURITY.md).

## Development with AI assistance

Vili is developed with substantial AI assistance: almost all of its code, tests and documentation were written by Anthropic's Claude, through Claude Code. The roles are:

| Activity | Who |
|---|---|
| Project direction, scope and milestone briefs | the maintainer |
| Architectural decisions (recorded in [docs/DECISIONS.md](docs/DECISIONS.md)) | proposed with AI research; decided and approved by the maintainer |
| Implementation, tests, documentation | Claude, working from the briefs |
| Correctness verification | automated: differential testing against the official compiler, random program generators and fuzzing, encoder validation against two assemblers |
| Technical review | time-limited audits run by Claude at the end of each milestone. **There has been no systematic line-by-line human review of the code, and no independent external review.** |

So correctness rests on the automated checks above and on reproducible evidence, not on review. [REVIEW-GUIDE.md](REVIEW-GUIDE.md) is written for experienced compiler developers who want to review or reproduce the work; independent review is welcome. [VERIFYING.md](VERIFYING.md) shows how to reproduce the results from a clean clone.

## License

Vili is licensed under the [Apache License, Version 2.0](LICENSE). Copyright 2026 Belligerently and the Vili contributors; see [NOTICE](NOTICE).

Third-party components keep their own licences:
- **Odin libraries.** Release archives include upstream Odin's `base` and `core` libraries, unmodified, under their own licences (zlib, and the licence files inside them).
- **Rust crates** used by Vili keep their licences.
- **The official compiler's source** is not included. Vili reimplements, in Rust, behaviour studied in that source, which is under the zlib licence.

Details, including what programs built by Vili contain: [docs/PROVENANCE.md](docs/PROVENANCE.md).
