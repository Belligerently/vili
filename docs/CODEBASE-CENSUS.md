# Codebase census

This document measures what the lines in this repository are. It was added in M7.5
because a figure of about **1.3 million lines** had been used to describe Vili's size.
The figure is accurate as a count of lines, but it is misleading as a measure of how much
compiler code there is.

Every number here comes from [`scripts/census.py`](../scripts/census.py), a Python
script that uses only the standard library. Its machine-readable output is kept in
[`m7.5/results/census/`](../m7.5/results/census/). This census is a measurement of files
and lines. It is not a review of the code and says nothing about its quality or
correctness.

## The 1.3 million figure

At the M7 commit (`56e6739`), the repository tracked **5,511 files** holding **1,312,925
physical lines** (35.2 MB). Rounded, that is the 1.3 million figure. No Vili document
makes the claim; it matches what a plain line count of every tracked file gives, for
example `git ls-files | xargs wc -l`.

Most of those lines are not code:

- **Raw benchmark results: 1,173,073 lines (89.3%)**, in 4,144 files. Nearly all are
  pretty-printed JSON written by hyperfine and the timing scripts of M0–M6.5, kept as
  evidence for the published measurements. The largest single file is
  `m3/results/m3b-frames.json` (3.9 MB).
- Raw verification logs: 27,165 lines (2.1%).
- Odin regression programs and C ABI fixtures: 27,038 lines (2.1%).
- **The compiler itself (Rust source, excluding tests): 52,596 physical lines, or 45,262
  source lines of code (SLOC)**. That is 4.0% of the physical lines.

A better description at M7 is therefore: **about 45,000 lines of Rust compiler code
(SLOC)**, of which about 37,000 are in the production pipeline and about 8,000 are
development tools (the OIR interpreter, the Cranelift backend and the differential-testing
generators and harness). Alongside that are about 27,000 lines of Odin test programs, about
3,000 lines of Rust tests, and about 1.2 million lines of recorded benchmark and
verification data.

Most of the code, tests and documentation were written by Anthropic's Claude through
Claude Code (see the README, "How Vili is developed"). These counts measure how much there
is. They do not measure who wrote it or how carefully it has been reviewed.

## What is counted

| Tree | Commit | What |
|---|---|---|
| alpha.2 | `961dd3e` (tag `v0.1.0-alpha.2`) | every tracked file at the tag |
| M7 | `56e6739` | every tracked file at the M7 commit |
| M7.5 | the release commit of `v0.1.0-alpha.3` | every tracked file (see "M7.5" below) |
| Untracked | the working tree at `d960501` | files that are not tracked: upstream checkouts, build output and local scratch files |

A revision is read from Git objects (`git ls-tree`, `git cat-file --batch`), so whatever
the working tree holds does not affect it. Symbolic links and submodules are not followed.
A file containing a NUL byte in its first 8 KiB is binary: it is counted as a file and in
bytes, but not in lines.

### Line kinds

- **Physical**: every line of a text file. A final line without a newline counts.
- **Blank**: a line holding only whitespace.
- **Comment**: a line holding only comment text, in a language with comments (Rust, Odin,
  C, Python, shell, TOML, YAML). Block comments are followed across lines. A line holding
  both code and a comment counts as code.
- **Code (SLOC)**: the remaining lines of a language with code.

Prose and data formats (Markdown, JSON, TSV, CSV, plain text, logs) have no source lines
of code; their lines count as physical only. For example, the 22 code lines shown for raw
benchmark results are a few shell and Python helper files kept next to the data.

Rust `#[cfg(test)]` modules inside source files count as "Rust unit tests (in source
files)". The script finds where each module starts and ends by counting braces, and
removes those lines from the compiler source. That is why that category shows 0 files:
its lines live in files counted elsewhere.

## Categories

The categories are mutually exclusive: each file, or each in-file unit-test module,
belongs to exactly one. The script checks that the categories add up to the totals, and
that the language breakdown does too. Percentages are of each tree's physical lines.

| Category | alpha.2 files | alpha.2 physical | % | alpha.2 code | M7 files | M7 physical | % | M7 code |
|---|--:|--:|--:|--:|--:|--:|--:|--:|
| Raw benchmark results | 4,133 | 1,170,145 | 90.9% | 22 | 4,144 | 1,173,073 | 89.3% | 22 |
| Rust compiler source | 76 | 44,784 | 3.5% | 38,647 | 83 | 52,596 | 4.0% | 45,262 |
| Raw verification logs | 319 | 22,194 | 1.7% | 0 | 336 | 27,165 | 2.1% | 0 |
| Odin regression programs and C ABI fixtures | 499 | 22,626 | 1.8% | 20,055 | 704 | 27,038 | 2.1% | 23,435 |
| Milestone research reports | 27 | 8,227 | 0.6% | 0 | 31 | 10,048 | 0.8% | 0 |
| Benchmark and measurement scripts | 63 | 6,911 | 0.5% | 5,577 | 71 | 7,418 | 0.6% | 5,978 |
| Architecture and development documentation | 14 | 3,110 | 0.2% | 0 | 16 | 3,713 | 0.3% | 0 |
| Milestone briefs and READMEs | 11 | 1,862 | 0.1% | 0 | 14 | 2,671 | 0.2% | 0 |
| Project documentation (README, RESEARCH, ...) | 5 | 531 | 0.0% | 0 | 8 | 2,025 | 0.2% | 0 |
| Rust integration tests | 9 | 1,975 | 0.2% | 1,672 | 9 | 1,999 | 0.2% | 1,692 |
| Rust unit tests (in source files) | 0 | 1,273 | 0.1% | 1,149 | 0 | 1,298 | 0.1% | 1,171 |
| Benchmark workloads | 37 | 1,120 | 0.1% | 935 | 37 | 1,120 | 0.1% | 935 |
| Configuration and manifests | 10 | 630 | 0.0% | 112 | 10 | 630 | 0.0% | 112 |
| Other experimental evidence | 25 | 478 | 0.0% | 255 | 25 | 478 | 0.0% | 255 |
| Release notes | 4 | 335 | 0.0% | 0 | 4 | 415 | 0.0% | 0 |
| CI workflows | 7 | 258 | 0.0% | 218 | 8 | 400 | 0.0% | 329 |
| Release and packaging | 3 | 354 | 0.0% | 274 | 3 | 354 | 0.0% | 274 |
| Verification and developer scripts | 0 | 0 | 0.0% | 0 | 6 | 265 | 0.0% | 173 |
| Licence and notices | 2 | 219 | 0.0% | 0 | 2 | 219 | 0.0% | 0 |
| **Total** | **5,244** | **1,287,032** | 100% | **68,916** | **5,511** | **1,312,925** | 100% | **79,638** |

The categories are decided by path, as `scripts/census.py` lists them: for example,
`crates/*/src` is Rust compiler source, `crates/*/tests` is Rust integration tests,
`tests/odin` holds the Odin programs, `m*/results/<benchmark directories>` holds raw
benchmark results, and other `m*/results` files are raw verification logs.

## Languages

Languages are decided by file extension, or by name for a few files such as `LICENSE`
and `Cargo.lock`. Other extensions are shown as they are, and a file with no extension as
"No extension". "Text" covers `.txt` files (expected outputs and captured logs) and the
licence and notice files. "body" is the extension of the M3 runtime benchmark programs
(`m3/bench/runtime/*.odin.body`), which a script completes with a generated header. They
are Odin but are not counted as Odin, because the language comes from the extension.

| Language | alpha.2 files | alpha.2 physical | alpha.2 code | M7 files | M7 physical | M7 code |
|---|--:|--:|--:|--:|--:|--:|
| JSON | 3,493 | 1,141,349 | 0 | 3,510 | 1,147,283 | 0 |
| Rust | 85 | 48,032 | 41,468 | 92 | 55,893 | 48,125 |
| Text | 647 | 37,877 | 0 | 653 | 37,921 | 0 |
| Odin | 525 | 23,266 | 20,607 | 722 | 27,701 | 24,010 |
| Markdown | 71 | 14,924 | 0 | 89 | 19,962 | 0 |
| TSV | 19 | 5,774 | 0 | 25 | 7,515 | 0 |
| Log | 275 | 6,552 | 0 | 275 | 6,552 | 0 |
| Python | 37 | 6,171 | 5,314 | 39 | 6,513 | 5,606 |
| Shell | 41 | 789 | 572 | 50 | 1,145 | 831 |
| C | 20 | 641 | 519 | 20 | 641 | 519 |
| Lockfile | 1 | 445 | 0 | 1 | 445 | 0 |
| YAML | 6 | 247 | 218 | 7 | 389 | 329 |
| body | 8 | 351 | 0 | 8 | 351 | 0 |
| jsonl | 1 | 156 | 0 | 1 | 156 | 0 |
| TOML | 7 | 141 | 112 | 7 | 141 | 112 |
| Assembly | 2 | 106 | 106 | 2 | 106 | 106 |
| ll | 3 | 92 | 0 | 3 | 92 | 0 |
| CSV | 1 | 75 | 0 | 1 | 75 | 0 |
| Config | 2 | 44 | 0 | 2 | 44 | 0 |
| No extension | 0 | 0 | 0 | 1 | 0 | 0 |
| Symbolic link | 0 | 0 | 0 | 1 | 0 | 0 |
| bin | 0 | 0 | 0 | 2 | 0 | 0 |

## Components of the compiler source

The Rust compiler source is divided into the parts the source tree actually has. Each
`.rs` file under `crates/*/src` maps to exactly one component, and the mapping is listed
in `scripts/census.py`. Production components make up the compiler pipeline that
`vili build` runs. Development components are tools used to test and measure it: the OIR
interpreter (a reference used by the difference tests), the optional Cranelift backend, and
the difference-test harness, generators, fuzzers and benchmark drivers.

Code lines (SLOC). Unit-test modules are not included.

| Component | Kind | alpha.2 code | M7 code | M7 physical | M7 files |
|---|---|--:|--:|--:|--:|
| Semantic checker (other) | production | 8,353 | 10,460 | 12,421 | 18 |
| Frontend lowering to OIR | production | 5,837 | 7,731 | 8,885 | 17 |
| Native AArch64 code generation (instruction selection and register allocation, one pass) | production | 2,675 | 2,823 | 3,238 | 1 |
| Parser | production | 2,602 | 2,610 | 2,855 | 1 |
| Built-in procedures and intrinsics (checking) | production | 1,134 | 2,069 | 2,289 | 2 |
| Type system and layout | production | 1,715 | 1,893 | 2,282 | 4 |
| Polymorphism (procedures and records) | production | 1,100 | 1,158 | 1,386 | 2 |
| Command line, build driver and system interface | production | 899 | 1,010 | 1,227 | 4 |
| OIR optimizer | production | 971 | 985 | 1,148 | 1 |
| Compile-time evaluation (constants) | production | 796 | 806 | 934 | 3 |
| OIR representation and builder | production | 652 | 752 | 984 | 1 |
| Runtime type information | production | 677 | 733 | 830 | 2 |
| Lexer | production | 725 | 728 | 807 | 1 |
| Native AArch64 instruction encoding | production | 615 | 658 | 807 | 1 |
| Syntax tree | production | 654 | 656 | 872 | 1 |
| OIR verifier | production | 548 | 611 | 651 | 1 |
| Package loading and build tags | production | 409 | 411 | 530 | 1 |
| C and Odin calling conventions (ABI) | production | 274 | 276 | 378 | 1 |
| OIR printer | production | 217 | 239 | 262 | 1 |
| Source files, positions and interning | production | 225 | 225 | 283 | 2 |
| Mach-O object writing | production | 206 | 206 | 231 | 1 |
| Native backend driver | production | 56 | 56 | 88 | 1 |
| Differential testing: program generators and fuzzers | development | 4,282 | 5,016 | 5,608 | 9 |
| Differential testing: benchmark drivers | development | 988 | 988 | 1,117 | 2 |
| Differential testing: harness | development | 795 | 816 | 927 | 2 |
| OIR interpreter (development reference) | development | 724 | 778 | 914 | 2 |
| Cranelift backend (optional, development) | development | 518 | 568 | 642 | 1 |
| **All production components** | | **31,340** | **37,096** | | |
| **All development components** | | **7,307** | **8,166** | | |


Native code generation is one file, `crates/codegen_native/src/func.rs`, because
instruction selection and register allocation run together in a single pass. The census
reports them as one component and does not try to split them.

## M7.5

Measured at `524561b`, the documentation commit of M7.5; its code is the code of the
`v0.1.0-alpha.3` release. Data: [`m7.5/results/census/m7.5.json`](../m7.5/results/census/m7.5.json).

| | alpha.2 | M7 | M7.5 |
|---|--:|--:|--:|
| Tracked files | 5,244 | 5,511 | 5,805 |
| Physical lines, all files | 1,287,032 | 1,312,925 | 1,406,569 |
| of which raw benchmark results | 90.9% | 89.3% | 87.9% |
| **Rust compiler source, code lines** | **38,647** | **45,262** | **49,945** |
| production pipeline | 31,340 | 37,096 | 41,359 |
| development tools | 7,307 | 8,166 | 8,586 |

At M7.5, then, Vili is **about 50,000 lines of Rust compiler code**:
- about 41,000 in the production pipeline;
- about 8,600 in development tools.

Next to it are about 3,200 lines of Rust tests and 25,600 code lines of Odin test programs. The repository as a whole has 1.4 million lines, most of them recorded measurements.

The per-component table, with M7.5's column, is in the M7.5 report, section "Codebase census". M7.5's largest additions were in lowering (+1,624 code lines) and intrinsic checking (+742).

## Untracked and ignored files

`scripts/census.py --untracked` counts files that are present on the development machine
but not tracked by Git. At `d960501` it found **257,945 files, 73.4 million physical lines
and 32.7 GB**:

| Category | Files | Physical lines | Code lines |
|---|--:|--:|--:|
| Local scratch files (`work/`: benchmark copies, difference-test cases, old build directories) | 146,521 | 68,397,573 | 16,254,979 |
| Upstream Odin and third-party projects (`third_party/`: the pinned Odin source and release, and the corpus projects) | 9,052 | 4,003,597 | 2,663,457 |
| Benchmark workloads (generated, `m0/workloads/synthetic`) | 629 | 1,040,142 | 966,593 |
| Build output (`target/`; lines not counted) | 101,676 | 0 | 0 |
| Other (new files not yet committed) | 67 | 2,670 | 1,935 |

None of this is Vili. The upstream compiler and libraries under `third_party/odin` alone
come to 2.0 million physical lines. A line count taken in a working copy rather than of the
repository therefore gives a much larger number than either figure above.

## Reproducing

From a clean checkout (Python 3 standard library and Git only):

```sh
python3 -I scripts/census.py --rev v0.1.0-alpha.2 --json alpha2.json
python3 -I scripts/census.py --rev 56e6739 --json m7.json
python3 -I scripts/census.py --rev v0.1.0-alpha.3 --json alpha3.json
python3 -I scripts/census.py --worktree --json worktree.json    # tracked files as on disk
python3 -I scripts/census.py --untracked --json untracked.json  # needs the files present
python3 -I scripts/census.py --rev HEAD --files files.csv       # one row per file
```

Each run prints the category table and checks that the categories and languages
reconcile with the totals; it fails if they do not. The JSON holds the totals, the
categories, the languages, the components and, for the untracked mode, a per-directory
breakdown.

## Limitations

- The comment detection is lexical and simple. It handles line comments, nested block
  comments (Rust, Odin) and `#` comments, but not comment markers inside string literals.
  Code counts may therefore be off by a small number of lines in files containing such
  strings. Tools such as `tokei` or `cloc` are not installed on the development machine and
  were not used, so the counts have not been cross-checked against them.
- Categories and components are assigned by path. A file in the wrong place is counted in
  the wrong place. The script fails on any `.rs` file under `crates/*/src` that has no
  component, so new source files must be added to its table.
- Unit-test modules are found by brace matching from `#[cfg(test)]`, so a brace inside a
  string or character literal in such a module could move its end.
- The untracked count depends on the machine it runs on. The figures above describe the
  development machine at `d960501`, not any clean checkout.
- Lines are not effort. A line of generated benchmark JSON and a line of register-allocator
  code count the same here, which is why the categories are reported separately.
