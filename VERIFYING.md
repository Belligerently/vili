# Verifying Vili from a clean clone

This page is for anyone who wants to check Vili's results independently. Every command runs from the root of a fresh clone. Nothing needs root privileges, and nothing changes system settings.

Vili is alpha software. Passing these checks shows agreement with the official compiler on the programs tested; it does not prove Vili correct.

## Requirements

| Item | Needed for | Notes |
|---|---|---|
| A Mac with Apple Silicon, macOS 11 or later | everything | Vili targets `darwin_arm64` only |
| 8 GB of memory | everything | the development machine has 8 GB; suites run 4 jobs at a time |
| About 6 GB of free disk | everything | Rust build directories (~3 GB), Odin sources and release (~1 GB), test outputs |
| Rust, stable (tested with 1.100) | building | `rustup` with the default profile |
| Apple Command Line Tools (`clang`, `ld`) | linking, the ABI suite | `xcode-select --install` |
| `git`, `curl`, `shasum` | fetching | preinstalled on macOS |
| Network access to github.com | fetching only | the verification itself runs offline |
| `llvm-mc` (Homebrew `llvm@22`) | optional: the encoder check of the full profile | skipped with a message when absent |

Nothing else is assumed about the machine. Paths with spaces work.

## 1. Build Vili

```bash
cargo build --release --locked
```

This builds `target/release/vili` (with the native, Cranelift and baseline back ends) and `target/release/difftest`. It takes about 3 minutes on an Apple M2 from scratch.

## 2. Fetch and verify the official compiler

```bash
scripts/fetch-official.sh
```

This fetches two things into `third_party/` (ignored by git), then checks them:

- **Upstream Odin source**, tag `dev-2026-12`. The script checks that it is at commit `709b1cf510c95f4890976aae2f57e06e2efde230` and unmodified. Vili compiles its `base:` and `core:` libraries.
- **The official release binary** `odin-macos-arm64-dev-2026-12.tar.gz`. The script checks its SHA-256 (`bb143e9c…7ec1fe`) and `odin version`. This binary is the oracle of every differential test.

Expected output ends with `official compiler: odin version dev-2026-12…709b1cf…`.

## 3. Verification profiles

```bash
scripts/verify.sh quick
scripts/verify.sh full
```

Each step prints `ok` or `FAILED` and the last line of its log. Logs go to `work/verify-quick/` or `work/verify-full/`. The script exits non-zero if any step failed. Every random generator uses a fixed seed, so a failure reproduces with the command shown.

### Quick profile

| Step | What it checks |
|---|---|
| `build_release`, `fmt`, `test_default` | the build, formatting, Rust unit and integration tests |
| `corpus` | the regression corpus (`tests/odin/`, about 740 programs): every Vili back end against the official compiler, compared on stdout, stderr and exit status; and, for rejected programs, the error position and category |
| `stdlib_smoke` | `vili check` of 38 standard-library packages ([scripts/stdlib-smoke.txt](scripts/stdlib-smoke.txt)) |

Expected: every step `ok`. The `corpus` line ends `== TOTAL: N passed, 0 failed`.

### Full profile

The quick profile, plus:

| Step | What it checks |
|---|---|
| `clippy_default`, `native_only`, `tree_native_only`, `frontend_only` | lints and tests in the three build configurations; the native-only build contains no LLVM or Cranelift |
| `corpus_share_homes`, `corpus_far_branches` | the corpus with two native back-end options forced on everywhere: shared value homes, and the far-branch layout that branch relaxation otherwise uses only for large functions |
| `gen`, `sem`, `layout`, `abi` | random programs: scalar semantics, M3B semantics, type layouts, the C calling convention |
| `oir`, `oirmem`, `unwind` | random OIR programs across the back ends and the interpreter; unwind tables |
| `fuzz` | robustness: mutated programs must never crash any phase |
| `m7fuzz_valid`, `m7fuzz_invalid` | M7's structure-aware programs (below) |
| `enc` | 30,000 random instruction encodings against `llvm-mc` (skipped without it) |
| `stdlib_survey` | every standard-library package, with both compilers |

## 4. Differential fuzzing

```bash
./target/release/difftest m7fuzz 400 2             # valid programs
./target/release/difftest m7fuzz 400 4 --invalid   # each with one error
```

The generator (`crates/difftest/src/m7gen.rs`) builds programs from independent snippets. The snippets cover:

- polymorphism, aggregates and aliasing;
- control flow and conversions;
- dynamic arrays and maps, and atomics;
- foreign calls and compile-time constants;
- register pressure;
- `bit_field`, `#soa` arrays and array arithmetic;
- (M7.5) `#simd` vectors through their operators and the `simd_*` intrinsics, bit_sets
  wider than 64 bits, `#soa` pointers and `for &v in`, `[dynamic; N]`, and elements of
  constant aggregates.

The checks:

- **Valid programs.** Every Vili back end must reproduce the official build's output.
- **Invalid programs.** Both compilers must reject the program, at the same line and column.

A failing program is minimized by deleting snippets, and both versions are kept in `work/difftest/m7fuzz/`.

Agreement between Vili's own back ends is never counted: they share the front end and the lowering.

## 5. Real-world projects

```bash
scripts/fetch-corpus.sh                       # the four projects, at their pinned commits
scripts/project-check.sh odin-http            # about 1 minute
scripts/project-check.sh markdown-preview     # about 3 minutes
scripts/project-check.sh ols                  # about 5 minutes
bash m7.5/scripts/odin_http_examples.sh       # odin-http's complete, readme and routing examples
```

The projects are used unmodified. What each check does, and the recorded results: [m7.5/results/projects/](m7.5/results/projects/README.md) (M7's: [m7/results/projects/](m7/results/projects/README.md)).

## 6. Upstream tests

```bash
bash m7.5/scripts/realworld.sh OUT.tsv m5.5/results/realworld/targets.tsv
python3 -I m7.5/scripts/realworld_compare.py m7.5/results/realworld/realworld-m75-run3.tsv OUT.tsv M7.5 mine
```

The first command builds and runs 375 targets from upstream's `examples/`, `tests/core`, `tests/internal` and `tests/issues`, and from the four projects, with both compilers, and classifies each (the script's header defines the categories). At M7.5 a run took between 28 and 65 minutes. It needs `scripts/fetch-corpus.sh` first, and leaves the upstream and project checkouts unmodified. The second compares a run with the recorded one. The fourth project, karl2d, does not build: it needs `matrix` types and Objective-C.

## 7. Benchmarks

Benchmarks are on [docs/BENCHMARKS.md](docs/BENCHMARKS.md). Each benchmark there gives:

- the command and the workload;
- the compiler revisions;
- the raw data.

Timings depend on the machine and its state (power source, temperature, background load). Expect different absolute numbers, and compare ratios measured in the same session.

## Approximate times (Apple M2, 8 GB)

These were measured at M7.5 (2026-12-20) on AC power. The repository was a fresh export: the files Git would publish, in a directory whose path contains a space. Dependencies came from local mirrors (`ODIN_GIT_URL`, `ODIN_RELEASE_TARBALL`, `CORPUS_MIRROR`), and Cargo ran offline. Another long job shared the machine, so these are upper bounds.

| Command | Time |
|---|---|
| `scripts/fetch-official.sh` (from local mirrors) | 6 s |
| `scripts/fetch-corpus.sh` (from local mirrors) | 4 s |
| `cargo build --release --locked` (clean, Cargo's registry already downloaded) | 1 min 57 s |
| `scripts/verify.sh quick` (after the build) | about 3 min: its steps took 2 min 58 s within the full run (M7, measured alone: 2 min 44 s) |
| `scripts/verify.sh full` | 26 min 20 s. The longest steps are random program generation (8 min), the random OIR modules (4 min 20 s), the corpus (2 min 34 s) and its two forced layouts (2 min 32 s). |
| `scripts/project-check.sh odin-http` / `markdown-preview` / `ols` | 1 s / 14 s / 28 s (M7.5, final candidate) |

Downloads over the network take longer, and the official release is about 60 MB.

## Known limitations of this workflow

- **Platform.** Only Apple Silicon macOS is supported, so these checks cannot run elsewhere.
- **One oracle.** Every check compares Vili with the official compiler `dev-2026-12`. Where the official compiler itself is wrong, a matching Vili is also wrong. M7 recorded several such official defects; see [docs/release/KNOWN-LIMITATIONS.md](docs/release/KNOWN-LIMITATIONS.md).
- **Timing-dependent behaviour.** The tests do not exercise multi-threaded behaviour beyond what odin-http's concurrent requests and the atomics snippets (single-threaded) cover.
- **Scope of the comparison.** Programs are compared on what they print and their exit status, not on their memory contents.
- **Debug information** is not verified.
