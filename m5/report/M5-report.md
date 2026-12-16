# M5 report: standard library compatibility and alpha feature completion

Vili, an independent Odin compiler in Rust, for Apple Silicon macOS. Brief:
[`m5/BRIEF.md`](../BRIEF.md). Detailed notes behind this report:
[`m5/report/WORKLOG.md`](WORKLOG.md). Review of on-demand checking:
[`m5/report/ON-DEMAND-CHECKING.md`](ON-DEMAND-CHECKING.md). Post-M5 audit:
[`m5/report/M5-AUDIT.md`](M5-AUDIT.md). M5.5 backlog:
[`m5/report/M5.5-BACKLOG.md`](M5.5-BACKLOG.md).

**Reference.** Official Odin dev-2026-12 (`709b1cf`), using the official macOS arm64 release
binary. The upstream source is `third_party/odin` at the same commit, with **no local
changes**. Measurements were taken on this Mac (M2, 8 GB, macOS 27.2.1) on 2026-12-15 and
2026-12-16.

**Labels:**
- **[V]** verified or measured here.
- **[E]** engineering estimate.
- **[R]** recommendation.
- **[Q]** unresolved question.

**Commits.** None of the M5 work has been committed or pushed. M4 is commit `9340265`,
local only.

## 1. Summary

**Vili compiles and runs the unmodified official `core:fmt` hello world** [V]:
- `core:fmt`, `base:runtime` and 29 further `core:` packages are loaded from the pinned
  upstream tree.
- Vili checks them on demand and compiles them with its own native backend.
- It links with Apple's `ld` against libSystem only.
- stdout, stderr and the exit status match official `-o:none`.

**Practical programs** [V]:
- **10 of 12** new practical programs (`m5/programs/p01`–`p12`) give output identical to
  official on the native backend and on Cranelift. They cover formatting, Unicode,
  containers, generics, file I/O, packages, callbacks, error handling, builders and number
  parsing.
- The other two stop with an explicit `[unsupported]` diagnostic at the exact upstream
  source position:
  - `p05_reflection`: `#soa`;
  - `p07_memory`: atomics.

**Real-world programs** [V]:
- Of the upstream `tests/issues` programs and `examples/demo` that official itself builds
  as programs: 12 give identical results, 10 are refused as unsupported, and 0 are
  miscompiled.
- Of 39 programs from the real-world corpus (compile only): 34 are refused as unsupported
  and 1 hits a Vili parser defect.

**What M5 did not achieve, stated plainly** [V]:
- **Library support is "what is reached", not "whole packages".**
  - Tested programs work because Vili checks library code on demand. It checks only the
    declarations a program reaches.
  - A full check of each of the 272 `core:` package directories passes for 55 of them.
    139 stop at an explicit `[unsupported]` diagnostic.
  - **62 hit a wrong rejection: Vili reports an error where official accepts the code**
    (§4.3). These are rejections, not miscompiles. But a program that calls the
    affected procedures cannot be built today. This is the largest compatibility gap for
    an alpha.
- **The parser accepts 3,229 of 3,347 upstream `.odin` files (96.5%)**, not all of them
  (§6.4).
- **No AC-powered timed benchmarks were taken for M5.**
  - The Mac ran on battery for the whole of M5's measurement window.
  - Instruction counts, peak memory and code size were measured (§8); wall-clock and
    generated-code timings for M5 were not.
  - The outstanding **M4** timed benchmarks *were* completed on AC power (§2).

**Acceptance criteria (brief §9)**

| Criterion | Status | Evidence |
|---|---|---|
| Compiles and executes `core:fmt` hello world from unmodified upstream sources | **Met** [V] | `m5/programs/hello`; upstream tree clean; §3 |
| Representative stdlib programs execute correctly | **Met, for the programs tested** [V] | 10/12 practical programs identical to official on 2 backends; 2 explicitly unsupported (§5) |
| Runtime and stdlib are compiled with the native backend | **Met** [V] | Default backend is native; native-only build reproduces hello, p03, p11, p12 and RS2 (§7.3) |
| Native-only compiler remains independent of LLVM and Cranelift | **Met** [V] | `--no-default-features --features native`: no LLVM/Cranelift crate; `otool -L` shows libSystem only (§7.3) |
| Existing regression tests pass | **Met** [V] | Corpus 307/0; gen, sem, abi, layout, oir, unwind, enc, fuzz all pass; `cargo test` 58/0 (§7) |
| New functionality has meaningful differential coverage | **Met** [V] | 28 new runtime tests, 2 runtime-package, 1 ABI, 12 reject, 5 unsupported, 1 Rust integration test; each compared with official (§7.1) |
| Limitations are documented | **Met** | §10, WORKLOG "Deviations" |
| The audit is completed | See [`M5-AUDIT.md`](M5-AUDIT.md) | 30-minute limit, recorded start and end times |

**Found by the post-M5 audit (not fixed; M5.5).** The audit verified two silent wrong-code
defects that the suites above did not catch:
- A-01: `case any` in a type switch binds a wrong value, which makes `fmt.println([]any{1})`
  crash.
- A-02: partially overlapping aggregate copies through pointers are wrong on the native
  backend.

It also found two compiler crash or hang cases (A-03, A-04). See
[`M5-AUDIT.md`](M5-AUDIT.md).

**Not claimed.** Vili is not compatible with "the standard library" as a whole (§4.3).
Vili is not generally faster than official Odin: the two compilers do unequal work
(§8.1).

## 2. Preserving and closing M4

**Preserved** [V]:
- M0–M4 source checkpoints (git `986ecf1`, `af4fe1b`, `29e5467`, `9340265`).
- Frozen compiler binaries (`work/m3-commit-bin`, `work/m4-bin`).
- Benchmark scripts and raw measurements (`m4/results/m4-bench/raw`).
- Corpora, seeds and regression tests.
- The upstream ABI defect reproducers F1 and F2.
- Provenance documents.

No M0–M4 report was rewritten. The one correction to an M4 claim is in §3.2.

**M4 timed benchmarks.** These ran on AC power on 2026-12-15 from 20:22 to 20:30, using the
M4 binary. The script is `m4/bench/m4_timed.sh` and the log is
`work/m5/m4-timed.log`. Results are in `m4/results/m4-bench/summary.json`, with the raw data
in `raw/`. All are medians of hyperfine runs with CV ≤ 2.1% [V].

*Compilation (`build`, runtime mode; wall ms / peak RSS MiB / instructions M):*

| Workload | official `-o:none` | official `-o:minimal` | Vili native | Vili native-baseline | Vili Cranelift |
|---|---|---|---|---|---|
| R0 empty `main` | 87.5 / 152 / 888 | 87.2 / 153 / 852 | 40.1 / 40 / 97 | 39.9 / 40 / 100 | 45.9 / 40 / 170 |
| R1 `print_string` hello | 87.7 / 152 / 888 | 87.1 / 153 / 854 | 40.0 / 40 / 97 | 40.2 / 40 / 100 | 45.9 / 40 / 170 |
| S3 scalar, ~1k lines | 92.5 / 154 / 1,032 | 91.0 / 155 / 979 | 41.0 / 40 / 110 | 40.9 / 40 / 114 | 49.0 / 40 / 217 |
| S4 scalar, ~10k lines | 185.0 / 174 / 2,338 | 172.7 / 176 / 2,112 | 47.7 / 41 / 226 | 48.7 / 41 / 244 | 74.0 / 41 / 637 |
| S5 scalar, ~100k lines | 1,129.2 / 396 / 15,571 | 1,017.9 / 410 / 13,597 | 125.2 / 81 / 1,409 | 136.6 / 83 / 1,562 | 332.1 / 84 / 4,851 |
| A1 aggregates, ~1k lines | 103.8 / 157 / 1,167 | 100.2 / 158 / 1,100 | 41.5 / 40 / 127 | 41.6 / 41 / 132 | 55.5 / 40 / 301 |
| A2 aggregates, ~10k lines | 284.0 / 191 / 3,447 | 256.1 / 193 / 3,059 | 60.2 / 41 / 380 | 61.9 / 42 / 407 | 142.5 / 41 / 1,466 |
| A3 aggregates, ~100k lines | 2,136.1 / 542 / 26,473 | 1,857.8 / 549 / 22,627 | 267.7 / 145 / 3,149 | 286.2 / 151 / 3,396 | 1,029.8 / 156 / 13,288 |

*Generated code (run time ms):*

| Program | official `-o:none` | official `-o:minimal` | Vili native | Vili native-baseline | Vili Cranelift |
|---|---|---|---|---|---|
| RA1 matmul | 420 | 688 | **1,456** | 8,766 | 825 |
| RA2 particles | 281 | 71 | 201 | 934 | 142 |
| RA3 strings | 497 | 267 | 292 | 1,950 | 188 |
| RA4 sort | 311 | 298 | **407** | 2,450 | 258 |
| RA5 big structs | 215 | 193 | **283** | 851 | 196 |
| RM1 map | 198 | 122 | **252** | 1,336 | 219 |
| RM2 dynamic array | 315 | 248 | 196 | 961 | 116 |
| RM3 strings / `any` | 19 | 10 | **22** | 112 | 16 |

**Interpretation.**
- Vili native was slower than official `-o:none` on 5 of 8 programs (bold).
- RA1 is 3.5× slower. Vili's native backend has no optimizer, and §8.3 gives the specific
  cause. The same program in M3's subset mode ran in 171 ms.
- Compilation is not equal work, so these numbers do not show general superiority (§8.1).

## 3. Compatibility prerequisites (brief §4)

### 3.1 Procedure-type identity [V]

As upstream does:
- Two procedure types that differ only in parameter names are **identical** for
  assignment and comparison.
- They keep **distinct typeids and canonical names**, because the names are part of them.

Procedure values can be compared with `==`/`!=`. `<` is refused with the official message.

Test: `runtime/025_proc_type_identity` (it prints the typeids; output identical to
official). Related: D-1, D-8 and D-9 in the WORKLOG, and feature 61 (offset-zero `using`
subtypes in procedure parameters).

### 3.2 128-bit integers and the C ABI. Corrects the M4 report [V]

**The M4 claim was wrong.** M4 §7 stated that Apple's C ABI passes a 128-bit integer in an
"aligned register pair", which "can differ" from Vili when the pair would start in an odd
register.

**What the M5 test found.** M5 added an independent clang interoperability test,
`tests/odin/abi/abi_i128.{odin,c}`, covering both call directions. It shows that **Darwin
arm64 does no even-register rounding**. A 128-bit integer or 16-byte-aligned struct:
- starts in the next free register, even an odd one;
- goes entirely on the stack when only x7 is left (it is never split);
- is returned in x0/x1.

Vili's existing handling already follows this (the alignment-16 rule in `docs/ABI.md`), so
no change to the classification was needed. The test passes on all three backends.

Also new in M5:
- 128-bit division, remainder (`%`, `%%`) and float conversions now call the runtime's
  compiler-rt procedures (`runtime/028_int128_division`).
- 128-bit `count_*`, `byte_swap`, `reverse_bits` and `abs`.
- Typed `#c_vararg` arguments.

Still refused with an explicit diagnostic:
- i128 → f32/f16 conversions;
- 128-bit endian-specific arithmetic.

### 3.3 Semantic inaccuracies found and fixed

M5 found **8 wrong-behaviour bugs (MC-1 to MC-8)** and **2 internal errors (ICE-1, ICE-2)**.
The WORKLOG lists MC-1 and MC-2 as defects of earlier milestones; the rest were found in
code paths M5 first exercised. **Three of them silently produced wrong output, and only a
stdlib program exposed them:**

| ID | What was wrong | Found by |
|---|---|---|
| MC-1 (pre-M5) | `bool(256)` was false: conversion truncated instead of `!= 0` | `core:fmt` hello |
| MC-6 | Default values of named results ignored, so `strings.contains` always failed for ≥2-byte needles | p11 |
| MC-7 | Storing a nil-valued variant into a `#shared_nil` union kept its tag, so every `core:os` call reported an error | p06 |

All 10 are fixed, each with a regression test compared against official. The full table,
with causes and tests, is in the WORKLOG. Earlier milestones' corpora never reached these
paths. **This is evidence that the corpus under-samples real library code, which feeds the
audit (M5-AUDIT, finding A-03).**

Ten semantic divergences (D-1 to D-10) were also aligned with upstream. All were wrong
rejections or wrong names; none was wrong code.

### 3.4 On-demand library checking

Reviewed in [`ON-DEMAND-CHECKING.md`](ON-DEMAND-CHECKING.md), including its correction of
2026-12-16. **Summary:**
- Vili checks user packages completely and library packages (`base:`, `core:`, `vendor:`,
  other than the initial package) only where they are reached.
- That is the main reason it does far less work than official on stdlib programs.
- The document proposes how complete checking could be offered without losing that: a
  `--check-all` / `vili check` mode now, and cached, per-package checked interfaces with
  M7.

§4.3's survey is the first measurement of what complete checking would currently reject.

## 4. Supported standard library packages and functionality

### 4.1 Verified by execution [V]

The hello world, the 10 passing practical programs and the 3 stdlib benchmarks
(RS1–RS3) load these **31 packages**, compile what they reach, and match official output:

`base:runtime`, `core:bufio`, `bytes`, `c`, `c/libc`, `container/queue`, `fmt`, `io`,
`math`, `math/bits`, `math/rand`, `mem`, `os`, `reflect`, `simd`, `slice`, `strconv`,
`strconv/decimal`, `strings`, `sync`, `sys/darwin`, `sys/kqueue`, `sys/posix`, `sys/unix`,
`sys/valgrind`, `time`, `time/datetime`, `unicode`, `unicode/utf16`, `unicode/utf8`.

**Procedures the programs call directly** (each reaches much more internally):

| Package | Procedures |
|---|---|
| `fmt` | `println`, `printf`, `eprintln`, `sbprintf`, `bprintf`, `tprintf`, with custom-type, struct, enum, union, map, slice, pointer and float formatting |
| `strings` | builders; `split`, `split_lines`, `fields`, `join`, `repeat`, `replace_all`, `trim_*`, `to_upper`, `to_lower`, `contains`, `index`, `count`, `has_prefix`, `compare`, `equal_fold`, `reverse` |
| `strconv` | `parse_int`, `parse_i64`, `parse_f64`, `itoa`, `write_int`, `write_float` |
| `slice` | `sort`, `sort_by`, `contains`, `linear_search`, `map_keys` |
| `os` | `open`, `close`, `read_entire_file`, `write_entire_file`, `write_string`, `stat`, `exists`, `remove`, `file_info_delete` |
| `math` | `sqrt`, `sin`, `cos`, `exp`, `ln`, `pow`, `floor`, `ceil`, `round`, `trunc`, `min`, `max`, `abs`, `is_nan`, `is_inf`, `nan_f64`, `inf_f64` |
| `unicode`, `utf8` | `is_letter`, `is_digit`, `is_upper`, `is_space`; `decode_rune_in_string`, `encode_rune`, `rune_count_in_string`, `rune_size`, `string_to_runes`, `valid_string` |
| Language features exercised | dynamic arrays, maps, the context and allocators (`context.allocator`, `temp_allocator`) |

### 4.2 Known to be refused (explicit diagnostics) [V]

| Package or feature | Why |
|---|---|
| `core:reflect` `struct_fields_zipped` and `core:encoding/json` `unmarshal` | `#soa` |
| `core:sync` and everything built on it | atomics |
| `core:mem` virtual and arena code | `intrinsics.ptr_offset`, `mem_zero_volatile` |
| `core:math` `f16` procedures | LLVM `f16` intrinsics |
| `core:hash` NEON paths | target intrinsics |
| `core:io` `alloca` paths | `alloca` |

### 4.3 Full-check survey of every `core:` package directory [V]

**Method** (`m5/results/realworld/core_package_check.tsv`):
- `vili check DIR --runtime` on each of the 272 directories under `core/` (tests and
  examples excluded), compared with official `odin check DIR -no-entry-point`.
- The checked directory is the initial package, so all of its declarations are checked.
  Its imports are checked on demand.

| Vili | Official accepts | Official fails | Meaning |
|---|---|---|---|
| ok | 55 | 0 | Whole package checks |
| `[unsupported]` | 133 | 6 | A feature Vili lacks, explicitly refused |
| error | **62** | 16 | **62 wrong rejections**; 16 platform tools official also rejects |

**Wrong rejections, grouped by first diagnostic** (several are one defect each):

| Cause | Directories |
|---|---|
| Import name equal to a package-level declaration name (`compress :: proc{...}` beside `import "core:compress"`) | 8 |
| Constant pointer conversions such as `NULL :: rawptr(uintptr(0))` | 5 |
| `#subtype` fields | 4 |
| Type switch used as an expression context | 3 |
| Parameter shadowing a type (`'year' is not a type`) | 2 |
| `ODIN_ROOT` missing | 2 |
| Procedure-group overload with mixed untyped and typed constants | 2 |
| Taking the address of a type-asserted union field | 2+2+1+1 |
| Iterating over `^string` and `string16` | 2 |
| Cyclic-reference false positives (`Thread_Proc`, `Array`) | 2 |
| `b32 → bool` assignment | 2 |
| Comparisons such as `uint(x) >= len(s)` | 1 |
| About 20 single cases | the rest |

**Packages affected include:**
- `core:strings`, `core:bytes`, `core:c`, `core:time`, `core:thread`, `core:testing`;
- `core:unicode/utf16`, `core:archive/*`, `core:compress/*`;
- `core:crypto/*`, `core:encoding/*`, `core:text/*`.

**What this means:**
- The practical programs succeed only because they do not reach these declarations.
- A real program reaching one gets a positioned error (never wrong code).
- This is the top compatibility item for M5.5 (backlog B-01).
- **Explicit-unsupported top causes:**
  - `intrinsics.mem_zero_volatile` (31 directories);
  - `#soa` and other M1-subset types (28);
  - endian-based enums (11);
  - `#align` above 16 (10);
  - SIMD in `"c"` signatures (8);
  - Objective-C (6).

## 5. New language features

The 62 numbered additions are listed in the WORKLOG, in order, each with its upstream
reference. Grouped:

- **Polymorphism:**
  - polymorphic records (`Maybe(T)`, `struct($N: int)`), with upstream instance names
    (`Fixed($N=3)`);
  - `where` clauses;
  - polymorphic procedures nested in bodies;
  - inference from implicit selectors, untyped compounds, `..$T` and `proc(T) -> $U`;
  - procedure groups with named arguments, spreads and variadic members, ranked as
    upstream.
- **Types:**
  - enumerated arrays and `#sparse`;
  - `bit_set`s up to 128 bits;
  - all boolean sizes;
  - endian-specific integer and float arithmetic;
  - `string16`/`cstring16`;
  - f16, complex and quaternion conversions;
  - `#all_or_none`;
  - `#shared_nil` semantics;
  - scalar-to-array and `#simd` broadcast constants.
- **Statements and expressions:**
  - iterator `for a, b in next(&it)`;
  - `#reverse for`;
  - `for init; x in y`;
  - `&&=`/`||=`;
  - ranged array-literal elements;
  - `x.?`;
  - multi-result calls as arguments;
  - `unreachable()`;
  - deferred attributes (`@(deferred_in/out/in_out/none)`);
  - named-result defaults;
  - `when` constants;
  - block constants before statements.
- **Intrinsics:**
  - about 30 `type_is_*` predicates;
  - `constant_log2`, `type_is_superset_of`, `reverse_bits`;
  - 128-bit bit operations;
  - LLVM scalar math intrinsics mapped to the equal libm functions;
  - every other `llvm.*` declaration refused explicitly.
- **Programs and packages:**
  - any initial package name, with unique package names;
  - the import name taken from the path;
  - `foreign _` blocks;
  - foreign declarations of locally exported symbols;
  - recursive type aliases;
  - typed `#c_vararg`;
  - `ODIN_BUILD_PROJECT_NAME`.

**Feature freeze.** No further features are planned before the alpha, except where M5.5
needs one to fix a release-blocking compatibility issue (ROADMAP).

## 6. Real-world Odin program compatibility

**Method.**
- The script is `m5/scripts/classify_programs.sh`.
- Each program is built unmodified with official `-o:none` and with Vili, then run.
- stdout, stderr and the exit status are compared.
- If official itself cannot build a target as a program, the target is `n/a`.
- Results are in `m5/results/realworld/`.

### 6.1 Upstream `tests/issues` (227 directories) and `examples/demo` [V]

| Category | Count | Detail |
|---|---|---|
| Compile and execute correctly | **12** | 5043, 5097, 5097-2, 5265, 7037, 7167, 7429, 7596, 7689, 7798, test_paths_debug, test_paths_tempfiles |
| Compile but behave incorrectly | **0** | |
| Rejected: unsupported feature | **10** | `#soa` (2113, 7188); `#load` (8177, test_paths_deps); `#location` (7564, test_paths_prefix_map); procedure values of a polymorphic procedure (7482); Objective-C class methods; u128be `==` (wasm_union_i128); `examples/demo`: two-variable interval loops (demo.odin 1563:10) |
| Blocked by compiler defects | **0** remaining | 6 found and fixed in step 7 (features 52–59) |
| n/a | 206 | Mostly `odin test` packages with no `main`. Vili has no test runner, so these cannot be run by either compiler as programs. |

### 6.2 Corpus repositories (compile-only: GUI and server applications) [V]

| Repository | Programs | Result |
|---|---|---|
| karl2d | 33 | 28 unsupported: fixed-capacity dynamic arrays `[dynamic; N]T`; 1 `#exists`; 1 `#load`; **1 Vili parser defect**: `foreign import lib { LIB_PATH }` with an identifier list (`vendor:box2d`) |
| odin-http | 6 | 4 unsupported: results with inferred types in `core:nbio`; 2 n/a |

### 6.3 Blocked by external factors [V]

| Program | Blocker |
|---|---|
| ols | Needs `-collection:src=...`; Vili has no collection flag |
| markdown-preview (Odin part) | Built with `-build-mode:static -no-entry-point`; Vili has no build modes. A check also stops at a `#subtype` field in `core:sync/chan`. |

### 6.4 Parser coverage over the pinned tree [V]

`difftest parse-files` over `base`, `core`, `vendor`, `examples` and `tests`
(`m5/results/parser/upstream_tree.txt`): **3,229 files parse, 118 fail.**

| Failure | Files |
|---|---|
| Foreign-import identifier lists | 36 |
| `#subtype` and `#soa_split` field directives, and other `#`-fields | 26 |
| `asm` procedures | 24 |
| Results with inferred types | 5 |
| Intentionally invalid test inputs | 4 |
| Other | the rest |

The original roadmap's goal ("the parser accepts every `.odin` file") is **not met**. It is
not an M5 brief §9 criterion.

## 7. Correctness and verification

All runs used `target/release` after the last change, unless stated otherwise. The outputs
are saved in `m5/results/suites/`; the runs before the step-7 fixes are kept in
`before-step7-fixes/`.

### 7.1 Differential results [V]

| Suite | Result | Notes |
|---|---|---|
| `difftest corpus` | **307 passed, 0 failed** | run 134, abi 6, reject 87, unsupported 14, runtime 52, runtime_package 2, package 12 |
| gen (generated programs) | 150 / 0 | |
| sem (`-export-semantics` name resolution) | 300 / 0 | |
| abi (generated C↔Odin matrix) | 400 / 0 | In 51 programs only official failed its own checks: upstream defects F1/F2 |
| layout probes | 300 programs / 0 | 27,105 probes |
| oir (backend vs interpreter) | 300 / 0 | 181,006 instructions |
| unwind | passed | 3 backends |
| enc (encoder vs disassembler) | 1,916 instructions, 0 failures | |
| fuzz | 5,000 + 3,000 inputs, 0 failures | |
| `cargo test` | 58 passed, 0 failed | |
| `clippy -D warnings`, `fmt` | clean | |

Each corpus program is compared against official on stdout, stderr and exit code, on
native, native-baseline and Cranelift.

### 7.2 New tests added in M5

| Kind | Tests |
|---|---|
| Runtime | `runtime/025`–`052` (28) |
| Runtime package | `runtime_package/001`–`002` |
| ABI | `abi/abi_i128` |
| Reject | 12 × `reject/m5_*` |
| Unsupported | 5 × `unsupported/028`–`032` |
| Rust integration | `crates/vili/tests/init_package.rs` |

**Test changes:**
- `unsupported/016_enumerated_array` was removed because the feature is now supported and
  covered by `runtime/033`.
- One unit test's example input was corrected (WORKLOG "Test corrections").
- No test was weakened.

### 7.3 Native-only dependency verification [V]

Re-run on the final code at 15:08 (`m5/results/suites/native_only.txt`):

```
cargo build --release -p vili --no-default-features --features native --target-dir target/native-only
deps: cfg-if codegen_native crc32fast equivalent foldhash hashbrown indexmap memchr object oir vili
otool -L: /usr/lib/libSystem.B.dylib only
hello, p03_containers, p11_strings_builder, p12_parse_numbers, RS2_fmt_builder: identical to official -o:none
--backend cranelift: refused ("not available in this build")
```

The M5 work changed no backend crate: the sources of `codegen_native`, `oir` and
`codegen_cranelift` are unchanged since commit `9340265`.

### 7.4 Oracle limits [V]

- Programs are compared on their observable output only. A difference that does not reach
  stdout, stderr or the exit status goes undetected.
- The practical programs and benchmarks were written in M5. Upstream programs are covered
  only where official builds them as programs.
- Vili has no `odin test` equivalent, so upstream's `tests/core` suite (85 directories with
  `.odin` files) is not run.
- Diagnostics are compared by position and category only, not wording.

## 8. Runtime- and stdlib-inclusive benchmarks

**Script:** `python3 -I m5/bench/m5_bench.py counts`. Results are in
`m5/results/m5-bench/summary.json`, with every run in `raw/`.

**Conditions:**
- Every executable is checked against official output before anything is measured.
- Measured on **battery power** (the environment record says so). Instruction counts and
  peak memory are largely independent of power state [E]. Wall times are not, so none are
  reported for M5.
- **e2e and runtime timings not measured:** `m5_bench.py e2e runtime` needs AC power.

### 8.1 Compilation work (instructions retired, millions; median of runs) [V]

| Workload | Lines | official `-o:none` | official `-o:minimal` | Vili native | Vili native-baseline | Vili Cranelift |
|---|---|---|---|---|---|---|
| H1 `core:fmt` hello | 7 | 5,161 | 4,369 | 691 | 717 | 1,339 |
| p01 formatting | 28 | 5,328 | 4,507 | 709 | 737 | 1,410 |
| p02 Unicode | 29 | 5,329 | 4,504 | 708 | 735 | 1,397 |
| p03 containers | 44 | 6,764 | 5,787 | 876 | 923 | 2,067 |
| p04 generics | 44 | 5,240 | 4,426 | 696 | 722 | 1,354 |
| p06 file I/O | 31 | 5,496 | 4,632 | 711 | 739 | 1,413 |
| p08 packages | 11 | 5,193 | 4,392 | 696 | 722 | 1,344 |
| p09 callbacks | 31 | 5,997 | 5,072 | 778 | 813 | 1,677 |
| p10 errors | 42 | 5,301 | 4,483 | 703 | 729 | 1,373 |
| p11 builders | 31 | 5,489 | 4,635 | 724 | 751 | 1,440 |
| p12 number parsing | 26 | 5,408 | 4,589 | 717 | 745 | 1,430 |

**Peak memory:**
- Official: 292–323 MiB.
- Vili native: 41–46 MiB.
- Vili Cranelift: 45–52 MiB.

**Where Vili's time goes, hello world, native (instructions M):**

| Phase | Instructions (M) |
|---|---|
| Startup | 18 |
| **Parse** (31 packages, 246 files, 2.8 MB) | **409** |
| Check | 109 |
| Lower | 73 |
| Verify | 7 |
| Codegen | 71 |
| Write | 1 |
| Link driver | 1 (ld itself is external, about 31 ms) |

Parsing is 59% of Vili's own work on stdlib programs [V]. This is the clearest frontend
optimization target (M5.5 backlog).

**Unequal work, so this is not a general speed claim.**
- Official checks **every declaration and procedure body** of every imported package and
  runs LLVM.
- Vili checks library code **on demand**, implements a subset of the language, and does not
  optimize.
- These numbers show what each compiler spends to build these programs. They do not show
  that Vili would remain this much cheaper with complete checking.

### 8.2 Code size (executable / `__text`, KB) [V]

| Workload | official `-o:none` | official `-o:minimal` | Vili native | Vili native-baseline | Vili Cranelift |
|---|---|---|---|---|---|
| H1 | 485 / 314 | 419 / 240 | 523 / 359 | 1,117 / 945 | 457 / 293 |
| p03 | 689 / 459 | 573 / 351 | 849 / 670 | 1,956 / 1,759 | 700 / 523 |
| p09 | 589 / 385 | 490 / 293 | 677 / 502 | 1,502 / 1,322 | 578 / 401 |
| p11 | 542 / 344 | 459 / 260 | 593 / 399 | 1,237 / 1,048 | 510 / 326 |

Vili native `__text` is 1.14–1.46× official `-o:none` on these programs. The full table is
in `summary.json`.

### 8.3 Generated-code cause found [V]

M4's RA1 matmul runs **1.51 s** with the runtime and **0.29 s** in subset mode, on the same
current build (single runs, battery).

The cause is in the disassembly of `main.matmul`:
- Runtime mode calls `runtime.bounds_check_error_with_context` **unconditionally for every
  index**, after spilling its arguments to the stack. The procedure is 213 instructions.
- Subset mode does an inline compare and branch (84 instructions).
- Official `-o:none`'s `main::matmul` is 92 instructions and contains **no calls**. How the
  official compiler avoids the checks in this loop was not determined [Q].

Recorded as backlog B-05. Not fixed in M5: it is a performance issue only.

## 9. Architectural changes

No architectural rewrite was made. The backends and OIR are unchanged since M4. The
frontend and lowering changed by +3,783 / −486 lines in existing files, plus four new
files (675 lines) [V]:

| File | Purpose |
|---|---|
| `check/poly_record.rs` | Polymorphic record templates and instances, with upstream identity and naming |
| `lower/numconv.rs` | f16 / endian / complex / quaternion conversions through the runtime's own helpers |
| `floatbits.rs` | Bit-exact float format conversions for constants (NaN payloads kept) |
| `tests/init_package.rs` | Integration test of the initial-package rule |

**Structural changes inside existing modules:**
- **Library classification.** It now matches the documented rule: the initial package is
  never a library package.
- **Package-level resolution.** It can re-resolve an alias in progress, and it defers
  file-scope `when` blocks whose condition depends on a later decision. A failed
  resolution leaves the symbol pending instead of poisoning it.
- **Foreign declarations.** One extern per link name; a locally defined link name calls
  the local procedure.

## 10. Remaining limitations and blockers

All of these are refused with a positioned `[unsupported]` diagnostic unless stated
otherwise.

| Area | Limitation |
|---|---|
| Wrong rejections (an error where official accepts) | **62 `core:` package directories** (§4.3); `foreign import` identifier lists (36 files); `#subtype` fields. Rejections, never miscompiles. |
| Language features | `bit_field`; struct, array and `cstring` map keys; `#config` always takes its default (no `-define`); `#soa`; atomics and `cpu_relax` (M6 LSE); inline `asm`; `#load`, `#location`, `#exists`; `[dynamic; N]T`; results with inferred types; procedure values of polymorphic procedures; two-variable interval loops; Objective-C; matrices; most SIMD intrinsics; `#align` above 16; f16, complex and quaternion arithmetic; arithmetic on endian-specific f16 and 128-bit types; `mem_zero_volatile`, `ptr_offset`, `alloca` |
| CLI | No `-collection`, `-define`, build modes, `test` command, `-debug` (DWARF), or optimization levels |
| Semantic checking | Library code is checked on demand: errors in unreached library code are not reported (ON-DEMAND-CHECKING.md) |
| Platforms | Apple Silicon macOS only |
| Debugging | No DWARF; lldb shows symbols only (and live debugging needs Developer Mode, which stays off) |
| Performance | Unconditional bounds-check calls in runtime mode (§8.3); native code 1.1–1.5× larger than `-o:none`; parsing dominates compile work |
| Benchmarks | No AC-powered M5 timings |

The full deviation list is in the WORKLOG "Deviations" section.

## 11. Audit and M5.5 backlog

- The comprehensive post-M5 audit, time-boxed to 30 minutes of wall-clock time:
  [`M5-AUDIT.md`](M5-AUDIT.md).
- The prioritized backlog, which incorporates the brief §11 items and earlier open issues:
  [`M5.5-BACKLOG.md`](M5.5-BACKLOG.md).

## 12. Recommended alpha release criteria [R]

A first public alpha (`v0.1.0-alpha.1`) should require all of the following:

1. **No known miscompiles.** Every verified wrong-code defect is fixed, with a regression
   test. **Two are open:** the audit found A-01 (`case any` type switches; printing `[]any`
   crashes) and A-02 (partially overlapping aggregate copies on the native backend).
2. **The full differential suite passes on the release build**, as in §7.1, plus the
   native-only check.
3. **Stdlib compatibility as measured, not claimed.**
   - The §4.3 survey is re-run.
   - Every wrong rejection in the packages a typical program uses (`strings`, `bytes`,
     `os`, `time`, `c`, `fmt`, `strconv`, `slice`, `unicode/*`, `math`, `mem`) is fixed or
     documented, with a target of 0 in those packages.
   - The results table is published with the release.
4. **`-collection` and `-define`.** Without them, most real projects (for example ols)
   cannot be built [E].
5. **A test runner** (`vili test`, or documented equivalent), so upstream's own test
   packages and users' tests can run.
6. **Honest documentation.**
   - Every claim in the README is backed by a saved measurement and states unequal work
     where it applies.
   - Unsupported features are listed.
   - "Experimental, pre-alpha, not the official compiler" stays prominent.
7. **AC-powered benchmarks** for the published numbers, re-run on the release binary.
8. **Licence chosen and provenance reviewed** (upstream zlib notices; vendor licences;
   attribution for ported algorithms).
9. **Installation.** A documented build-from-source path, and the binary's dependencies
   checked (libSystem only).
10. **The M5.5 final audit** recommends "ready" or "ready with documented non-blocking
    limitations".

## 13. Decisions requiring your approval

| # | Decision | Notes |
|---|---|---|
| 1 | Accept M5 with the limitations above, and authorize M5.5 | M5.5 is not started |
| 2 | Commit the M5 work locally (nothing is committed) | One commit, not pushed, as for M3/M4 |
| 3 | Alpha scope: whether the §4.3 wrong rejections, `-collection`/`-define` and a test runner are alpha-blocking (recommended §12) or deferred | Feature freeze: these would be exceptions only if alpha-blocking |
| 4 | Whether complete library checking (`--check-all`) is needed for the alpha | ON-DEMAND-CHECKING.md options |
| 5 | Run the M5 timed benchmarks (`m5_bench.py e2e runtime`) when on AC power | About 30 min; or accept counts only |
| 6 | Submit the upstream F1/F2 ABI reproducers | Still open from M4 |
| 7 | Licence | Needed before any publication |
| 8 | GitHub Actions billing | CI stays manual-trigger until confirmed |

## 14. Reproduction and evidence

| What | Command or location |
|---|---|
| Build | `cargo build --release` (`target/release/vili`, `target/release/difftest`) |
| Hello world | `target/release/vili build --runtime m5/programs/hello -o hello && ./hello` |
| Practical programs | `bash m5/scripts/compare_programs.sh m5/programs/hello m5/programs/p*` → `m5/results/suites/programs.txt` (22 SAME lines; p05/p07 unsupported) |
| Corpus | `target/release/difftest corpus` → `m5/results/suites/corpus.txt` |
| Other suites | `difftest gen 150`, `sem`, `abi`, `layout`, `oir`, `unwind`, `enc`, `fuzz` → `m5/results/suites/*.txt` |
| Rust tests | `cargo test --release` → `cargo_test.txt` |
| Native-only | command in §7.3 → `native_only.txt` |
| Real-world classification | `bash m5/scripts/classify_programs.sh` → `m5/results/realworld/{issues,corpus_compile}.tsv` |
| Full-check survey | `bash m5/scripts/core_check_survey.sh` → `m5/results/realworld/core_package_check.tsv` |
| Parser coverage | `target/release/difftest parse-files $(find third_party/odin/{base,core,vendor,examples,tests} -name '*.odin')` → `m5/results/parser/upstream_tree.txt` |
| M5 benchmarks | `python3 -I m5/bench/m5_bench.py counts` (and `e2e runtime` on AC) → `m5/results/m5-bench/` |
| M4 timed benchmarks | `m4/bench/m4_timed.sh` → `m4/results/m4-bench/`, log `work/m5/m4-timed.log` |
| Working notes | `m5/report/WORKLOG.md`; on-demand review `ON-DEMAND-CHECKING.md` |
| Upstream unchanged | `git -C third_party/odin status --porcelain` (empty) at `709b1cf` |
