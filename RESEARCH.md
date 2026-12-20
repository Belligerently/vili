# Vili: research record and evidence index

> This document covers milestones M0 to M7.5. Every link is relative to the repository root.
>
> No external literature was consulted while preparing this document. Section 10 lists only
> sources that the repository or the original research plan records as consulted. The
> document was written with AI assistance from the repository's own records (section 12).

This document is the central narrative and evidence index for Vili, an independent Odin
compiler written in Rust for Apple Silicon macOS. It does not replace the milestone reports:
those remain the record of what was measured and decided at each step, and they are kept as
written. This document summarizes them, links each significant claim to the file that
supports it, and records where later milestones corrected or superseded earlier findings.

## How to read this document

- **"Official"** means the official Odin compiler, release `dev-2026-12`, commit `709b1cf`
  (the official macOS arm64 release binary, which bundles LLVM 20.1.8), unless stated
  otherwise ([M0 report, header](m0/report/M0-report.md); [M0 DEVIATIONS #1](m0/report/DEVIATIONS.md)).
- **One machine.** Every measurement in M0–M7.5 was taken on one fanless MacBook Air (Apple M2,
  4 performance and 4 efficiency cores, 8 GB, macOS 27.2.1)
  ([M0 report, header](m0/report/M0-report.md); [M6.5 report §1](m6.5/report/M6.5-report.md)).
- **Numbers are copied from the reports.** Where a figure appears here, the linked report is
  its source; the report in turn names its raw data.
- **Unequal work.** Most comparisons between Vili and the official compiler compare compilers
  doing different amounts of work (section 9.1). The reports say so each time; so does this
  document.
- **Report labels.** Many reports mark statements **[V]** (verified or measured), **[E]**
  (engineering estimate), **[R]** (recommendation) and **[Q]** (open question). Where this
  document repeats an estimate it says so.
- **Passing tests are not proof of correctness.** The test suites, generators and audits
  described here find defects; they do not establish that none remain. Several audits found
  miscompiles that every suite had passed (section 7.9).

### Commit hashes and the history rewrite

The milestones M0–M2 were developed before the repository had history; the first commit is
a checkpoint of the state reviewed at Gate B (`f770b53`, commit message). Before the
repository was made public, the evidence files were sanitized of machine paths and the
history was rewritten: commit `040e5fb` states that "all evidence in this history was
sanitized" with `release/sanitize_evidence.py`
([`release/sanitize_evidence.py`](release/sanitize_evidence.py);
[PRIVACY-REVIEW.md P-1](m5.5/report/PRIVACY-REVIEW.md)). As a result, reports written before
the rewrite cite commit hashes that do not exist in the public history (`986ecf1`, `af4fe1b`,
`29e5467`, `9340265`, and the build string `934026588b21`). This document cites only commits
present in `git log`. The correspondence below is inferred from commit messages and report
dates; it is not recorded explicitly anywhere.

| Public commit | Commit message (abridged) | Pre-rewrite hash cited in reports (inferred) |
|---|---|---|
| `f770b53` | Checkpoint: M0–M2 work as reviewed at Gate B | `986ecf1` ([M5 report §2](m5/report/M5-report.md)) |
| `2b5927f` | Rename the project to Vili and prepare the repository | `af4fe1b` ([M3A report](m3/report/M3A-report.md), header) |
| `4fa9eed` | M3: frontend foundation, type system, memory operations and ABI | `29e5467` ([M4 report](m4/report/M4-report.md), header) |
| `7560f05` | M4: compile the unmodified official base:runtime with the native backend | `9340265` ([M5 report](m5/report/M5-report.md), header) |
| `3013c25` | M5: standard library compatibility and alpha feature completion | — |
| `28bc713` | M5.5: alpha stabilization, release preparation and final hardening | — |
| `b48acea` | License Vili under the Apache License 2.0 | — |
| `040e5fb` | Prepare the repository for public visibility (evidence sanitized) | — |
| `477d10e` | Document the v0.1.0-alpha.1 release — **tag `v0.1.0-alpha.1`** | — |
| `2d66810` | M6: native backend optimization and comparative performance | — |
| `7105db2` | M6.5: compile latency, code generation follow-up, v0.1.0-alpha.2 | — |
| `961dd3e` | Correct the -o:minimal comparison in README and release notes — **tag `v0.1.0-alpha.2`** | — |

---

## Research evidence table

| Research question | Method | Finding | Supporting evidence | Limitations |
|---|---|---|---|---|
| Where does the official compiler spend a debug build on macOS? | Odin's own phase timings, `/usr/bin/time -l`, hyperfine, 8 workloads (M0) | LLVM is 51–81% of `-o:none -debug` builds; 76–86% of LLVM time is machine-code and object generation; parse+check 6–19% | [M0 report §3](m0/report/M0-report.md); [`m0/results/summary.csv`](m0/results/summary.csv); [`m0/report/tables.md`](m0/report/tables.md) | One machine; warm cache; throttling on long runs (DEVIATIONS #12); bundled LLVM 20.1.8, not 22 |
| How much could any faster backend gain end to end? | Amdahl bound from M0 phase shares | About 2× for small programs, 3–4× for large ones with a 10× faster backend | [M0 report §4](m0/report/M0-report.md) | Assumes frontend and link exactly as fast as official's |
| Is linking a bottleneck worth an own linker? | Captured `ld` and `dsymutil` commands timed alone (M0) | `ld` 36–130 ms (2–14%); `dsymutil` up to 527 ms; own linker not justified | [M0 report §5](m0/report/M0-report.md); [`m0/results/raw/link/`](m0/results/raw/link) | Not re-measured on incremental rebuilds (planned for M7) |
| Does the official compiler rebuild incrementally? | Edit/rebuild scenarios with retired instructions (M0) | No; every edit costs a full build; `-internal-cached` hits only exact no-ops without `-debug` | [M0 report §6](m0/report/M0-report.md); [`m0/results/raw/edits/`](m0/results/raw/edits) | Three workloads |
| Can an original single-pass AArch64 backend be correct on a scalar subset? | Differential corpus, 2,100 generated programs, ABI matrix, random OIR, encoder vs two assemblers, fuzzing (M2) | 0 known miscompilations on the subset at Gate B | [M2 report §12–15](m2/report/M2-GateB-report.md); [`m2/results/verification/`](m2/results/verification) | Scalar subset only; generators cover what they generate |
| Is it faster than Cranelift on identical input? | In-process backend timing on identical verified OIR, 25 workloads (M2) | Geometric mean 12.9× faster (range 8.3–21.9×); 10–20× fewer CPU instructions | [M2 report §16.1, §17](m2/report/M2-GateB-report.md); [`m2/results/tables.md`](m2/results/tables.md) | Backend only; short cells have 9–19% CV |
| Does the faster backend produce worse code? | Seven checksum runtime workloads (M2) | Geometric mean 0.60 of official `-o:none` time vs Cranelift 0.62 | [M2 report §19](m2/report/M2-GateB-report.md) | Scalar programs; later milestones found aggregate code slower (M3B, M4, M5.5) |
| Do arena/interned frontend data structures reduce work without changing behaviour? | Before/after instruction counts plus byte-level equivalence tool (M3A) | Frontend −52% instructions on S5; 0 output differences | [M3A report §1, §5, §11](m3/report/M3A-report.md); [`m3/tools/equiv.py`](m3/tools/equiv.py) | Counts measured on battery; timing at gate on AC |
| Does Vili's C ABI match clang, and does official's? | Randomized C↔Odin matrix, C at -O0/-O1/-O2/-Os, plus LLVM IR probes (M2, M3B) | Vili passes 400/400; official deviates from the C ABI in two documented ways (F1, F2) | [M3 report §11](m3/report/M3-report.md); [`docs/ABI.md`](docs/ABI.md); [`m3/abi-probes/small-agg-stack/RESULT.md`](m3/abi-probes/small-agg-stack/RESULT.md); [`m4/upstream-reproducers/`](m4/upstream-reproducers) | Not reported upstream (as of M5.5) |
| Does Vili lay out types as official does? | 300 generated programs, 27,105 size/align/offset probes (M3B onward) | All agree | [M3 report §10](m3/report/M3-report.md); [`m3/results/layout-300-2026.txt`](m3/results/layout-300-2026.txt) | Random type shapes; darwin_arm64 only |
| Can the unmodified `base:runtime` be compiled, and at what equal-work cost? | Compile the same programs with the same runtime; instruction counts and RSS (M4) | Yes; 8.5–11.1× fewer instructions and 3.7–4.8× less peak RSS than official `-o:none` | [M4 report §6.1](m4/report/M4-report.md); [`m4/results/m4-bench/counts.md`](m4/results/m4-bench/counts.md) | Vili checks reached declarations only; official uses several threads |
| Does name resolution agree with official? | `vili check --export-uses` vs `odin check -export-semantics:json` (M4) | 37,820 of 37,833 occurrences identical; the 13 others are one documented case | [M4 report §5.3](m4/report/M4-report.md); [`m4/results/semantics/`](m4/results/semantics) | 1,196 occurrences only official exports |
| How much of `core:` can Vili check? | Whole-package check of all 272 `core` directories against official (M5, M5.5) | M5: 55 ok, 62 wrong rejections; after M5.5: 74 ok, 0 wrong rejections, 176 stop at a named unsupported feature | [M5 report §4.3](m5/report/M5-report.md); [STDLIB-SURVEY.md](m5.5/report/STDLIB-SURVEY.md); [`m5.5/results/stdlib/`](m5.5/results/stdlib) | Checking only, not execution |
| Does Vili behave like official on existing code? | 375 targets: 4 pinned projects, upstream examples, `tests/core`, `tests/internal`, `tests/issues` (M5.5) | 75 agree, 0 wrong outputs, 5 wrong rejections, 181 stop at unsupported features; no real project builds completely | [M5.5 complete report §7](m5.5/report/M5.5-COMPLETE-REPORT.md); [REALWORLD.md](m5.5/report/REALWORLD.md); [`m5.5/results/realworld/`](m5.5/results/realworld) | Real projects mostly blocked; observable output only |
| Is the hand-written corpus a sufficient oracle? | Comparing where defects were found (M5, M5.5, M6, M6.5) | No: several silent wrong-code defects were found only by stdlib programs, real-world runs or audits | [M5-AUDIT A-17](m5/report/M5-AUDIT.md); [M5 report §3.3](m5/report/M5-report.md); [M6-AUDIT](m6/report/M6-AUDIT.md); [M6.5-AUDIT](m6.5/report/M6.5-AUDIT.md) | Qualitative; no coverage measurement of the corpus |
| Does coverage guidance improve fuzzing here? | Stable-Rust SanitizerCoverage fuzzer, guided vs unguided, 200,000 inputs × 2 (M5.5) | No; guidance reached fewer new edges; unguided runs found 2 defects | [RELEASE-BACKLOG.md R-44](m5.5/report/RELEASE-BACKLOG.md); [`m5.5/results/fuzz/covfuzz-200k.txt`](m5.5/results/fuzz/covfuzz-200k.txt) | Mutators limit reach; two runs |
| Can block-local cleanup and register changes make generated code competitive with `-o:none`? | Before/after runtime, static code statistics, clang comparison (M6, M6.5) | M6.5: 0.23–0.93× of official `-o:none` time on 12 workloads; clang `-O1`/`-O2` faster on 7 of 9 kernels | [M6 report §6–8](m6/report/M6-report.md); [M6.5 report §6](m6.5/report/M6.5-report.md); [`m6.5/results/bench/tables.md`](m6.5/results/bench/tables.md) | Small kernels; part of the stdlib gain is `#no_bounds_check`, not codegen |
| What did M6 cost in compile time, and was it recovered? | Phase instruction counts, three compilers (M6.5) | M6 codegen phase +53–78% instructions (initially understated); M6.5 total compile 3.7–6.6% below alpha.1, codegen phase still +30–45% | [M6 report correction note](m6/report/M6-report.md); [M6.5 report §2, §5](m6.5/report/M6.5-report.md) | Frontend savings mask backend cost |
| How does compile cost scale to large programs? | Generated programs up to 208k lines, Vili vs official vs clang (M6, M6.5) | Linear; 208k lines in 508 ms / 273 MiB vs official `-o:none` 8,422 ms / 1,039 MiB | [M6.5 report §7–8](m6.5/report/M6.5-report.md); [`m6.5/results/bench/large.json`](m6.5/results/bench/large.json) | Simple generated code; unequal work; clang on one translation unit |
| Can Vili build unmodified real-world projects? | Fix the first blocker in Vili (never in the project), rebuild, repeat; then functional checks against official (M7) | 2 of 4 build and pass: ols (1081/1081 tests, identical LSP responses in 3/3 sessions), odin-http (HTTP probe identical); markdown-preview passes 6/6 test packages; karl2d blocked by `matrix` and Objective-C | [M7 report §2, §5](m7/report/M7-report.md); [`m7/results/projects/`](m7/results/projects) | Functional checks sample behaviour; projects pinned at one commit each; performance under load not checked |
| How much of `core:` can Vili check after M7? | Whole-package check of all 272 `core` directories, classified by exit status (M7) | 74 → 202 ok in both; 0 wrong rejections; 55 still stop at an unsupported feature (29 first at `#simd` across the C boundary) | [M7 report §1, §4](m7/report/M7-report.md); [`m7/results/stdlib/`](m7/results/stdlib) | Checking only; execution covered by 34 smoke packages, the corpus and the projects |
| Does a structure-aware generator find defects the corpus misses? | Whole-program generator over 11 snippet kinds, valid and invalid modes, official as oracle (M7) | Yes: two diagnostic defects (untyped kind mismatch, `append` argument diagnosis); then 800/800 valid and 2×400/400 invalid programs agree | [M7 WORKLOG, "Structure-aware differential fuzzer"](m7/report/WORKLOG.md); [`crates/difftest/src/m7gen.rs`](crates/difftest/src/m7gen.rs) | Covers only the generator's space; agreement between Vili's own backends not counted |
| Did M7's compatibility work cost performance? | Instruction counts and RSS, M7 vs alpha.2 built from its tag, 12 workloads; real-project builds vs official with hyperfine (M7) | Compile 1.006–1.012× of alpha.2; generated code 0.999–1.001×; ols builds in 445 ms vs 1,645 ms (official `-o:none`) with 134 vs 664 MiB | [M7 report §8–10](m7/report/M7-report.md); [`m7/results/bench/`](m7/results/bench) | Generated-code wall time not re-measured; 4 of 12 workloads execute more instructions than official `-o:minimal` |
| Can all of upstream's `simd_*` intrinsics be compiled to correct code, and with NEON where it fits? | Each intrinsic tested against official, including edge lanes (NaN, ±0, shift amounts ≥ lane width, saturation); NEON encodings checked against Apple Clang; `#simd` values in the C ABI tested against clang (M7.5) | All 71 implemented; `core:simd` and all 65 `crypto` directories check; 16-byte vectors use NEON where one instruction fits. Five kernels run 0.28–1.48× as long as official `-o:none`, and official `-o:speed` and clang `-O2` are 5–6× faster | [docs/SIMD.md](docs/SIMD.md); [M7.5 report §3, §13](m7.5/report/M7.5-report.md); [`m7.5/results/bench/simd/`](m7.5/results/bench/simd) | The random C ABI generator has no `#simd` types; vector code is not optimized; the final audit found a NaN miscompile in float reductions that the tests had missed |
| How much of `core:` can Vili check after M7.5? | The M7 survey script over all 272 `core` directories (M7.5) | 202 → 235 ok in both; 0 wrong rejections; 23 stop at a named unsupported feature (matrices, Objective-C, `syscall`, `f16`, and single items) | [M7.5 report §5](m7.5/report/M7.5-report.md); [`m7.5/results/stdlib/survey-final.tsv`](m7.5/results/stdlib/survey-final.tsv) | A passing check means the package type-checks, not that every procedure ran |
| Did M7.5 cost compile or run time? | Instruction counts, RSS and hyperfine wall clock: M7.5, M7 and alpha.2 built from source, official `-o:none`/`-o:minimal`, 12 workloads and two projects (M7.5) | Compiler 0.988–1.006× of M7's instructions; ols and odin-http +1.1% and +0.7%; generated code 0.988–1.001× of M7's instructions, `__text` 3–17% smaller; run time 0.23–0.93× of official `-o:none` | [M7.5 report §12–14](m7.5/report/M7.5-report.md); [`m7.5/results/bench/`](m7.5/results/bench) | One machine and session; wall times are not comparable across sessions (official itself was 1.5× slower in M7's session) |
| How large is the compiler, as opposed to the repository? | A census script classifying every tracked file and counting physical lines and source lines of code (M7.5) | The repository's 1.3 million lines at M7 were 89% recorded benchmark data (1.4 million and 88% at M7.5); the compiler is 49,945 source lines of Rust at M7.5 (45,262 at M7) | [docs/CODEBASE-CENSUS.md](docs/CODEBASE-CENSUS.md); [`scripts/census.py`](scripts/census.py) | Lines of code measure size, not effort or quality |

---

## 1. Research motivation

### 1.1 Origin

The project began with a research plan dated 2026-12-13 ("Independent Rust-Based Odin
Compiler: Research Report & Plan", revision 3). **That plan is not stored in this
repository**, so it cannot be linked; its content is summarized here and cited as "the
original research plan". Its stated goal was an independent Odin compiler in Rust, compatible
with existing Odin code, with compilation speed as the main differentiator and a long-term
aim of an original, Odin-specialized backend that removes LLVM and Cranelift from code
generation. Initial priorities: ARM64 macOS, fast debug builds, correct code generation,
incremental compilation and low memory use. The README states the same motivation in short
form ([README "Why"](README.md)).

### 1.2 Problems identified in the official compiler (as of the original research)

The original research plan read the pinned upstream source and public discussion and recorded
the following (its labels: verified from source or primary document, unless noted):

- **The official frontend is already data-oriented, arena-allocated, interned and
  multithreaded.** The plan's first conclusion was that "rewriting the frontend in Rust alone
  will not make Odin compile faster". On published non-macOS data, parse plus check was about
  15% of build time and LLVM code generation about 75% (upstream issue #8460).
- **No non-LLVM backend and no real incremental compilation.** `-internal-cached` is an
  all-or-nothing executable cache.
- **Memory.** The plan recorded, from the source, that the reference never frees memory and
  keeps one LLVMContext per module. M0 then measured its peak memory (section 2); it did not
  test the allocation behaviour itself.
- **Earlier upstream backend attempts did not ship.** A custom SSA backend (2017) was deleted
  within months; the Tilde backend (integrated 2023, Windows x64 only, behind a development
  flag) was removed in March 2026 (PR #6483); an in-tree `codegen` branch was a two-commit
  stub. The plan's lesson: a backend must be in-tree, tested on every change and used by
  default early.
- **No macOS timings for the reference existed** in what the plan found, so the speed thesis
  was explicitly unproven on macOS until M0.

The plan also recorded that "several 2026 attempts at independent Odin compilers, mostly
AI-agent generated, stalled on subsets" and were slower than the reference checker, and
listed AI-assisted development as a risk ("plausible-but-wrong semantics and code bloat"),
with oracle-driven tests as the mitigation.

### 1.3 Original research questions

The plan set M0's Gate A questions and the later Gate B criteria:

1. What share of a debug build is LLVM? This bounds any backend's end-to-end gain.
2. Does Apple `ld` link time matter enough to justify an own linker?
3. What are peak memory and CPU use, and how does the reference scale with threads?
4. What does a cached or no-op rebuild cost?
5. (Gate B) Can an original backend give meaningful compile-time and memory gains, with
   correctness, at an acceptable maintenance cost, and fit incremental compilation? The 10×
   backend and 3× end-to-end figures were "aspirational targets, not requirements".

Decisions recorded in the plan (2026-12-13) that shaped the work: D1 compatibility first,
performance as differentiator; D2 no backend committed until after M0–M2 (Gate B); D2a
Cranelift approved only as a temporary prototyping and benchmarking backend; D3 pin
`dev-2026-12` (`709b1cf`); D4 reuse upstream `base/`, `core/`, `vendor/` by reference; D8 a
temporary, documented subset mode; D9 per-package object caching first; D10 same diagnostic
positions and categories, not identical wording; D11 a bounded backend feasibility experiment
(M2).

---

## 2. Baseline investigation (M0)

**Report:** [m0/report/M0-report.md](m0/report/M0-report.md) (2026-12-13). **Deviations:**
[m0/report/DEVIATIONS.md](m0/report/DEVIATIONS.md) (15 entries). **Raw data:**
[`m0/results/raw/`](m0/results/raw), [`m0/results/summary.csv`](m0/results/summary.csv),
[`m0/report/tables.md`](m0/report/tables.md). **Scripts:** [`m0/scripts/`](m0/scripts)
(`bench.py`, `aggregate.py`, `gen_synthetic.py`, `toggle.py`, `bump.py`, `run_all.sh`).
**Environment:** [`m0/env/env.json`](m0/env/env.json). M0 contains no Vili code.

### 2.1 Method

Workloads W1–W7 (hello via runtime, hello via `core:fmt`, `examples/demo`, all of `core`
checked, `tests/core`, three pinned real projects — ols `d2d09b5`, karl2d `0f9f6a3`,
odin-http `5e301be` — and synthetic projects of 9k/95k/937k generated lines), configurations
C1 `-o:none -debug`, C2 `-o:none`, C3 `-o:minimal`, C4 `-o:speed`, C5 `odin check`
([M0 report §2](m0/report/M0-report.md)). Synthetic code was made reachable and
input-dependent so the compiler could not remove it; this was checked three ways. Each cell
had 3–5 instrumented runs plus hyperfine; cells with CV above 5% were retried at most twice,
and every attempt was kept.

### 2.2 Findings

- **Phase shares (C1).** LLVM share: 51% (fmt hello), 64% (demo), 81% (`tests/core`), 76%
  (ols), 57% (karl2d), 55% (odin-http), 58%/77% (synthetic 10k/100k). Object generation is
  76–86% of LLVM time; parse and check are 6–19% of the build
  ([M0 report §3](m0/report/M0-report.md)).
- **Amdahl bounds (Gate A).** With a backend 10× faster than all LLVM stages: 1.86× (fmt
  hello), 3.14× (ols), 3.71× (`tests/core`); with a zero-cost backend at most 2.06×–5.31×.
  Skipping `dsymutil` as well raises the ols bound to 4.52× ([M0 report §4](m0/report/M0-report.md)).
- **Linking.** `ld` alone 36.4 ms (63 objects) to 129.6 ms (290 objects); `dsymutil`, which
  Odin always runs with `-debug` on macOS, 31.0 ms to 526.9 ms. Odin's reported "link" phase
  includes `dsymutil` ([M0 report §5](m0/report/M0-report.md)).
- **Rebuilds.** A one-line edit to ols costs about one clean build (1,020 vs 1,032 ms);
  `-internal-cached` hits only for an exact no-op without `-debug` (64 ms for ols) and with
  `-debug` never hits on macOS (DEVIATIONS #4) ([M0 report §6](m0/report/M0-report.md)).
- **Threads.** 4→8 threads speeds debug builds by 1.00–1.22× and `odin check` by 1.02–1.09×;
  instructions retired stay constant while CPU time grows ([M0 report §7](m0/report/M0-report.md)).
- **Frontend speed.** `odin check` runs at about 0.9–1.9 million lines per second.
- **Memory.** Check 1.7–2.2 KB RSS per line; debug builds 2.9–6.1 KB per line (ols 748 MB;
  `tests/core` 2,257 MB, 3.2 GB footprint; `tests/core -o:speed` 5.8 GB footprint). A 1M-line
  debug build was estimated, not measured, at about 5.3 GB (DEVIATIONS #8).
- **Optimized builds** are effectively single-threaded (CPU/wall 1.01–1.13): ols 17.5 s,
  `tests/core` 169 s ([M0 report §8](m0/report/M0-report.md)).
- **Generated-code baseline.** Four `tests/benchmark` packages at `-o:none` and `-o:speed`
  (e.g. `hash` 5.495 s vs 0.450 s) ([M0 report §8](m0/report/M0-report.md)).

### 2.3 Data quality

All 74 build cells ended with CV ≤ 5% (median 1.0%). The fanless machine throttled under
sustained load without any thermal warning: long all-core series drifted up by as much as 23%
while instructions retired stayed constant. Affected cells are flagged, and conclusions use
phase shares and retired instructions ([M0 report §9](m0/report/M0-report.md);
[DEVIATIONS #12–13](m0/report/DEVIATIONS.md)). M0 consequently recommended instructions retired
as the primary throughput metric for later milestones ([M0 report §10](m0/report/M0-report.md)).

### 2.4 Gate A conclusions

Proceed to M1; an original backend plus incremental builds remain the direction, with
realistic expectations of up to about 2× faster clean builds for small programs and 3–4× for
large ones; an own linker not justified; avoid `dsymutil` in development builds; the
frontend needs only to match the reference ([M0 report §10](m0/report/M0-report.md)).

---

## 3. Architecture and its rationale

Current architecture: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Native backend:
[docs/NATIVE-BACKEND.md](docs/NATIVE-BACKEND.md). ABI: [docs/ABI.md](docs/ABI.md). OIR memory
model: [docs/OIR-MEMORY.md](docs/OIR-MEMORY.md).

### 3.1 Rust

Rust was a premise of the project as stated in the original research plan, not the result of
an experiment recorded in the repository. The plan's feasibility table lists "memory-safe
compiler: yes, by construction" and names the Rust crates it expected to use (`object` for
Mach-O, `gimli` for DWARF). It also stated plainly that Rust would not by itself speed up the
frontend (section 1.2). In the repository, `unsafe` is denied workspace-wide and forbidden in
`codegen_native`; the only `unsafe` in the release binary is in `crates/vili/src/sys.rs`
([docs/ARCHITECTURE.md](docs/ARCHITECTURE.md); [M2 report §4](m2/report/M2-GateB-report.md)).

### 3.2 An original frontend

The original research found no existing Rust Odin parser or checker (plan §4, "searched for
and not found"). The frontend is a hand-written lexer and recursive-descent parser, chosen
because Odin's semicolon insertion and context-dependent parsing make parser generators a poor
fit (plan §6). Upstream behaviour studied in the C++ source was reimplemented, not copied;
each case is recorded in [docs/PROVENANCE.md §1](docs/PROVENANCE.md).

The frontend's data layout was revised on evidence. M1 measured Vili's frontend as slower and
larger than the official one at 113k lines (check wall 137.8 vs 79.5 ms; about 1.3 KB per
line) ([M1 report §6, finding 3](m1/report/M1-report.md)); M2 then measured the frontend as
the dominant cost once the native backend was in place ([M2 report §16.2, §28](m2/report/M2-GateB-report.md)).
M3A replaced the boxed AST with per-file arenas, interned identifiers, hash-consed `TypeId`s
and compact side tables ([M3A report §3–9](m3/report/M3A-report.md)).

### 3.3 OIR, a backend-neutral IR

OIR exists so that backends are interchangeable and no backend's types leak into the frontend
(plan §6; [M1 report §8](m1/report/M1-report.md)). Key properties
([docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)): typed locals for mutable state, single-assignment
values used only within their block, wrapping integers, explicit memory operations, explicit
`context` and multiple results. A verifier guards every backend (a `Verified` wrapper since M2,
[M2 report §2](m2/report/M2-GateB-report.md)), and an interpreter serves as the reference
executor for random-OIR testing.

**Design trade-off: locals plus block-local values instead of block-parameter SSA.** The plan
proposed SSA with block parameters. M1 chose locals and block-local values as simpler and a
good fit for a single-pass backend, flagging the deviation ([M1 report §8, weakness 1](m1/report/M1-report.md)).
M2 recommended keeping it ("not now"), since it is what makes the single-pass allocator simple
([M2 report §25](m2/report/M2-GateB-report.md)); M3A reconsidered and again did not adopt it
([M3A report §7](m3/report/M3A-report.md)). The cost appeared in M6: the block-local cleanup
cannot remove copies between locals across blocks, which kept matmul slow until M6.5's home
sharing ([M6 report §12](m6/report/M6-report.md)). SSA for an optimizing tier remains an open
design item (R-63, [RELEASE-BACKLOG.md](m5.5/report/RELEASE-BACKLOG.md)).

### 3.4 An independent ARM64 backend

The plan's backend comparison (plan §7) rated an own backend as potentially fastest but the
highest correctness risk, and deferred the decision to Gate B. M2 built `codegen_native` as a
bounded experiment: one forward pass per function with fused selection, register assignment
and encoding; no machine IR; its own encoder written from the Arm architecture reference;
`object` used only to serialize Mach-O ([M2 report §3–9](m2/report/M2-GateB-report.md);
[docs/PROVENANCE.md, "Native backend (M2) — sources of knowledge"](docs/PROVENANCE.md)). The
design follows TPDE and V8 Liftoff as ideas only. Gate B accepted the recommendation to make
native the intended long-term default for development builds ([ROADMAP.md, M2](ROADMAP.md);
[M2 report §27](m2/report/M2-GateB-report.md)). Native became the default backend after M3
review ([M3 report, post-review update](m3/report/M3-report.md)).

Linking uses Apple `ld` through `clang`, as the official compiler does; an own linker was not
pursued because M0 measured `ld` at 2–14% of a debug build ([M0 report §5](m0/report/M0-report.md)).

### 3.5 Cranelift as a development reference

Cranelift was approved only as a temporary prototyping and benchmarking backend (D2a). It is
confined to `crates/codegen_cranelift`; a native-only build has no Cranelift, `regalloc2`,
`gimli` or LLVM crate in its dependency graph, which the verification suite checks
([M2 report §11](m2/report/M2-GateB-report.md); [M3 report §20](m3/report/M3-report.md);
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)). Release builds are native-only
([M5.5 complete report §10.1](m5.5/report/M5.5-COMPLETE-REPORT.md)).

Its role as an oracle is limited and documented: Cranelift shares Vili's frontend, lowering,
verifier and ABI lowering, so it independently checks only the native code generator
([M4 report §5.7](m4/report/M4-report.md); [M3 report §8](m3/report/M3-report.md)). Agreement
between the two Vili backends is never treated as ABI evidence; ABI is checked against clang
and official ([M3 report §8, §11](m3/report/M3-report.md)).

---

## 4. Research chronology

Each entry gives the objective or hypothesis, experiments, findings, limitations and the
decision that followed. Dates are the reports' dates.

### M0 — Reference benchmarking (2026-12-13)

- **Hypothesis.** The official compiler's debug-build time is dominated by LLVM, and rebuilds
  are full rebuilds (plan §1, unverified on macOS).
- **Experiments and findings.** Section 2.
- **Limitations.** One machine, warm cache only, throttling, LLVM 20.1.8 not 22, no source
  build ([M0 report §9](m0/report/M0-report.md); [DEVIATIONS #15](m0/report/DEVIATIONS.md)).
- **Decision.** Proceed to M1; prioritize the backend, incremental builds and avoiding
  `dsymutil`; no own linker.

### M1 — Minimal end-to-end compiler (2026-12-13)

- **Objective.** The smallest real pipeline to a correct ARM64 Mach-O executable for a scalar
  subset: lexer, parser, checker, OIR, verifier, interpreter, Cranelift backend, `clang` link,
  and a differential harness ([M1 report §1](m1/report/M1-report.md); subset contract
  [docs/M1-SUBSET.md](docs/M1-SUBSET.md)).
- **Experiments.** Corpus (79 run, 4 ABI pairs, 31 reject, 14 unsupported), 840 random
  programs over 4 seeds, 920,000 fuzz inputs, benchmarks S1–S5 ([M1 report §5–6](m1/report/M1-report.md);
  raw data [`m1/results/`](m1/results)).
- **Findings.** All suites passed; one fuzz-found panic (EOF span) fixed. Cranelift cost about
  515 ns per OIR instruction; linking dominated small builds; Vili's frontend was slower and
  used more memory than official's at 113k lines. A study showed lldb can resolve source lines
  from object files without a `.dSYM` via the debug map ([M1 report §6](m1/report/M1-report.md)).
- **Limitations.** Subset mode (no runtime), no DWARF, single file, non-coverage-guided fuzzer,
  live lldb debugging not verified because Developer Mode was off
  ([M1 report §6–7](m1/report/M1-report.md)). End-to-end timings are explicitly not a
  superiority claim.
- **Decision.** Run M2 as recommended: an original backend for the same subset, with the
  generators extended first ([M1 report §9](m1/report/M1-report.md)).

### M2 — Original native backend and Gate B (2026-12-13)

- **Hypothesis.** An original single-pass AArch64 backend can be correct and much faster than
  Cranelift on identical input.
- **Experiments.** Differential corpus (138), 2,100 generated programs, randomized ABI matrix
  (400), encoder validation (3 × 30,000 random encodings against `llvm-mc` 22.1.8 and the clang
  21 assembler), 500 random OIR modules, a planted-bug check, unwind verification with
  libunwind, 60,000 fuzz inputs, backend benchmarks on 25 workloads, end-to-end and runtime
  benchmarks ([M2 report §12–19](m2/report/M2-GateB-report.md); scripts
  [`m2/verify.sh`](m2/verify.sh), [`m2/bench/`](m2/bench); data
  [`m2/results/summary.json`](m2/results/summary.json)).
- **Findings.** Correct on the subset; 12.9× geometric-mean backend speedup over Cranelift;
  6–15× fewer bytes allocated but mixed peak memory (0.45–2.1× Cranelift's); generated code as
  fast as Cranelift's; twice Cranelift's stack traffic under register pressure; larger frames
  ([M2 report §1, §7–8, §16–19](m2/report/M2-GateB-report.md)). The backend was 2,639 lines; the
  test infrastructure written for it was of similar size.
- **Official-compiler finding F1.** Exported `proc "c"` procedures returning a narrow unsigned
  constant do not zero-extend it ([M2 report §2](m2/report/M2-GateB-report.md); [docs/ABI.md](docs/ABI.md)).
- **Limitations.** Scalar subset only; no aspirational target against LLVM measured as defined
  ("not claimed"); engineering time not measured precisely ("one extended AI-assisted session")
  ([M2 report §21, §26](m2/report/M2-GateB-report.md)).
- **Decision (Gate B, accepted).** Native becomes the intended long-term default for debug
  builds; Cranelift is kept as an independent differential oracle until feature parity
  ([M2 report §27](m2/report/M2-GateB-report.md); [ROADMAP.md](ROADMAP.md)).

### M3A — Frontend foundation and backend efficiency (2026-12-14)

- **Objective.** Behaviour-preserving architecture work recommended by Gate B: arena AST,
  interned types, modular checker, flat OIR, streaming object writing, buffer reuse, eviction
  ([M3A report §3](m3/report/M3A-report.md)).
- **Experiments.** Equivalence checking of diagnostics, OIR text and objects across 86 run
  programs, 54 others, S3–S5, 3,841 generated programs, 5,000 fuzz inputs and 63 OIR workloads
  ([`m3/tools/equiv.py`](m3/tools/equiv.py)); counts-based benchmarks (on battery), then timed
  reproduction on AC power at the gate ([M3A report §2, §15](m3/report/M3A-report.md);
  [`m3/results/m3a-timed-comparison.md`](m3/results/m3a-timed-comparison.md)).
- **Findings.** 0 unintended differences; frontend −52% instructions and 2.46× faster on S5;
  `vili check` peak RSS −53%; native backend 2–29% fewer instructions; eviction cut stack
  operations under pressure from 31.6% to 14.4% of instructions. The corpus caught one bug
  introduced by the work (an eviction store between a relocation pair), which led to an
  always-on relocation invariant ([M3A report §1, §10](m3/report/M3A-report.md)).
- **Decision.** Proceed to M3B.

### M3B — Type system, memory operations and ABI (2026-12-14)

- **Objective.** Pointers, arrays, slices, strings, structs, unions, enums, `distinct`,
  bit_sets, procedure groups, multiple results, `defer`, aggregate ABI, still in subset mode
  ([M3 report Part II §2](m3/report/M3-report.md)).
- **Experiments.** New generators for layout probes and semantics programs, an aggregate ABI
  matrix, an OIR memory generator; benchmarks on aggregate workloads A1–A3
  ([M3 report §10–19](m3/report/M3-report.md); [`m3/verify.sh`](m3/verify.sh); data
  [`m3/results/`](m3/results)).
- **Findings.** 12 defects found and fixed, 4 of them miscompiles (one latent since M2);
  official deviation F2 found; native code faster than official `-o:none` on 4 of 5 aggregate
  programs but 6–39% slower than Cranelift; a measured frontend regression of +21.7%
  instructions on unchanged scalar code ([M3 report §1, §12, §15–16](m3/report/M3-report.md)).
- **Limitations.** Subset mode; `-export-semantics` comparison not done; no DWARF
  ([M3 report §21–22](m3/report/M3-report.md)).
- **Decisions.** Default backend switched to native (approved after review); keep the 2 GiB
  type limit and the recursive-type divergence; M4 to compile `base:runtime`
  ([M3 report §26](m3/report/M3-report.md)).

### M4 — Official runtime compatibility (2026-12-15)

- **Objective.** Compile the pinned, unmodified `base:runtime` with the native backend, with
  real startup and context ([m4/BRIEF.md](m4/BRIEF.md)).
- **Experiments.** Corpus with a new runtime category comparing stdout, stderr and status;
  checker comparison against `-export-semantics`; the first equal-work compile comparison
  ([M4 report §5–6](m4/report/M4-report.md); [`m4/bench/`](m4/bench); data
  [`m4/results/`](m4/results)).
- **Findings.** Runtime compiled unmodified; corpus 260/0; name resolution agreed on 37,820 of
  37,833 occurrences, and the comparison found three real divergences, all fixed; comparing
  what each compiler keeps for an empty program found four more. Equal work: 8.5–11.1× fewer
  instructions than official `-o:none` ([M4 report §5.3–5.4, §6.1](m4/report/M4-report.md)).
- **Limitations.** Battery power: counts only, no wall-clock (timed later, in M5); the
  interpreter cannot run runtime programs; library packages checked on demand
  ([M4 report §5.7, §6.4, §8](m4/report/M4-report.md)).
- **Decision.** Prepare F1/F2 upstream reproducers but do not submit
  ([`m4/upstream-reproducers/`](m4/upstream-reproducers)); proceed to M5.

### M5 — Standard library compatibility (2026-12-15/16)

- **Objective.** Run unmodified `core:fmt` programs and practical stdlib programs; feature
  freeze at the end ([m5/BRIEF.md](m5/BRIEF.md)).
- **Experiments.** 12 practical programs, upstream `tests/issues` and `examples/demo`, a
  compile-only real-project run, a whole-package survey of 272 `core` directories, a parser
  survey of 3,347 upstream files, stdlib-inclusive benchmarks, and a time-boxed audit
  ([M5 report §4–8](m5/report/M5-report.md); scripts [`m5/scripts/`](m5/scripts),
  [`m5/bench/`](m5/bench); data [`m5/results/`](m5/results)).
- **Findings.** `core:fmt` hello world works; 10 of 12 practical programs match; 62 `core`
  directories hit wrong rejections; parser accepts 96.5% of files; three silent wrong-output
  bugs were exposed only by stdlib programs ([M5 report §1, §3.3, §4.3, §6.4](m5/report/M5-report.md)).
  The M4 timed benchmarks, run in M5 on AC power, showed native generated code slower than
  official `-o:none` on 5 of 8 programs; the cause for RA1 was traced to unconditional
  bounds-check calls in runtime mode ([M5 report §2, §8.3](m5/report/M5-report.md)).
- **Audit.** Two silent miscompiles (A-01, A-02), a crash and a hang, a data-loss defect and
  release-readiness findings ([M5-AUDIT.md](m5/report/M5-AUDIT.md)).
- **Limitations.** No AC-powered M5 timings; library support is "what is reached"; Vili has no
  test runner, so upstream `tests/core` was not run ([M5 report §7.4, §10](m5/report/M5-report.md)).
- **Decision.** Accept with limitations; M5.5 to fix all verified wrong-code defects before any
  alpha ([m5.5/BRIEF.md](m5.5/BRIEF.md)).

### M5.5 — Stabilization, release preparation and hardening (2026-12-16)

- **Objective.** Fix every verified defect, resolve the 62 wrong rejections, add `vili test`,
  `-collection`, `-define`, `--check-all`, prepare a reproducible release, and pass a final
  audit ([m5.5/BRIEF.md](m5.5/BRIEF.md); [m5.5/HARDENING-BRIEF.md](m5.5/HARDENING-BRIEF.md)).
- **Experiments.** Consolidated backlog R-01..R-78 ([RELEASE-BACKLOG.md](m5.5/report/RELEASE-BACKLOG.md));
  stdlib and parser surveys; six real-world runs over 375 targets; a coverage-guided fuzzing
  investigation; release benchmarks; two audits; privacy review
  ([M5.5 complete report §2](m5.5/report/M5.5-COMPLETE-REPORT.md)).
- **Findings.** Corpus 450/450; wrong rejections in `core` 62 → 0; parser 3,342 of 3,347 (the
  rest also rejected by official); 375 targets with 0 wrong outputs; two further silent
  wrong-code defects found and fixed (`@(disabled)` ignored; CRLF raw strings kept `\r`)
  ([M5.5 complete report §3–8](m5.5/report/M5.5-COMPLETE-REPORT.md)). Three regressions
  introduced by the hardening work were caught by reverification
  ([§3.7](m5.5/report/M5.5-COMPLETE-REPORT.md)).
- **Limitations.** No real project builds completely; generated code 1.05–1.63× official
  `-o:none` time; wall times on battery with the owner's waiver
  ([§1, §9.3–9.4](m5.5/report/M5.5-COMPLETE-REPORT.md)).
- **Decision.** "Ready with limitations"; licence chosen (Apache-2.0, `b48acea`); evidence
  sanitized and history rewritten before publication (`040e5fb`); **v0.1.0-alpha.1** released
  2026-12-16, tag at `477d10e` ([ROADMAP.md](ROADMAP.md); [CHANGELOG.md](CHANGELOG.md)).

### M6 — Native backend optimization and comparative performance (2026-12-17/19)

- **Objective.** Improve generated code without sacrificing compile speed; compare against
  official, Cranelift and Apple Clang ([m6/BRIEF.md](m6/BRIEF.md)).
- **Experiments.** Static code statistics and profiling to find waste; a block-local OIR
  cleanup (`crates/oir/src/opt.rs`); backend changes; branch relaxation, stack probing and
  large stack-argument areas; before/after and cross-compiler benchmarks; paired Odin/C
  programs ([M6 report §2–8](m6/report/M6-report.md); [`m6/bench/m6_bench.py`](m6/bench/m6_bench.py),
  [`m6/scripts/codestats.py`](m6/scripts/codestats.py), [`m6/workloads/gen_program.py`](m6/workloads/gen_program.py);
  data [`m6/results/`](m6/results)).
- **Findings.** Profiling attributed most waste to aggregate temporaries and prologue zeroing
  ([§2](m6/report/M6-report.md)). Generated code: standard-library programs 44–51% faster,
  aggregates 60% faster, `__text` 28–29% smaller; faster than official `-o:none` on 11 of 12
  workloads, but matmul 1.83× (battery) ([§6–8](m6/report/M6-report.md)). Compile cost rose
  (section 5.5 for how this figure was corrected). The audit found a miscompile introduced in
  M6 ([M6-AUDIT.md](m6/report/M6-AUDIT.md)).
- **Limitations.** Wall clock on battery (approved); block-local scope; register moves up
  about 30%; `#no_bounds_check` still ignored ([§12](m6/report/M6-report.md)).
- **Decision.** M6 accepted; M6.5 to recover compile latency ([m6.5/BRIEF.md](m6.5/BRIEF.md)).

### M6.5 — Compile latency and code generation follow-up (2026-12-19)

- **Objective.** Recover M6's compile overhead while keeping its runtime gains; publish
  v0.1.0-alpha.2 ([m6.5/BRIEF.md](m6.5/BRIEF.md)).
- **Experiments.** Phase-by-phase instruction counts for alpha.1, M6 and M6.5; byte-identical
  output checks for refactors ([`m6.5/scripts/same_code.sh`](m6.5/scripts/same_code.sh)); an
  attribution build separating `#no_bounds_check` from code generation
  ([`m6.5/scripts/attribution.sh`](m6.5/scripts/attribution.sh)); large-program scaling; all
  wall clock on AC power ([M6.5 report §1–9](m6.5/report/M6.5-report.md); data
  [`m6.5/results/`](m6.5/results)).
- **Findings.** Whole compile 3.7–6.6% fewer instructions than alpha.1, but the codegen phase
  alone still +30–45%; matmul from 1.96× to 0.93× of official `-o:none` through home sharing;
  a third to a half of the stdlib programs' M6 → M6.5 instruction reduction came from honouring
  the libraries' `#no_bounds_check` ([§5–6](m6.5/report/M6.5-report.md)). The audit found a
  miscompile in home sharing ([M6.5-AUDIT.md](m6.5/report/M6.5-AUDIT.md)).
- **Limitations.** Four wall-time batches above 5% CV were not re-run (a method deviation); the
  sampling profile of the M6.5 candidate could not be completed; upstream `tests/core` and
  `tests/issues` not re-run ([§9–10, §12](m6.5/report/M6.5-report.md)).
- **Release.** **v0.1.0-alpha.2**, tag at `961dd3e`; archive built twice and identical; GitHub
  Actions green on `7105db2` and `961dd3e` ([M6.5 report, Release](m6.5/report/M6.5-report.md)).

---

### M7: real-world compatibility and engineering assurance (2026-12-19/20)

- **Question.** Can Vili build and run existing, unmodified Odin projects, and what does it
  take? A second question came from two addenda. Can the project's correctness evidence be
  reproduced and reviewed by others ([`m7/BRIEF.md`](m7/BRIEF.md),
  [`m7/ADDENDUM.md`](m7/ADDENDUM.md), [`m7/ADDENDUM-RESEARCH.md`](m7/ADDENDUM-RESEARCH.md))?
- **Method.**
  - Blocker-driven implementation: fix the first blocker each project or standard-library
    directory met, in Vili only, and rebuild.
  - A stricter standard-library survey, classifying by exit status.
  - A structure-aware differential fuzzer.
  - Benchmarks against alpha.2 built from its tag, and against official on the real projects.
  - A fresh-copy run of a scripted verification workflow.
  - A time-limited internal audit ([M7 report](m7/report/M7-report.md);
    [WORKLOG](m7/report/WORKLOG.md)).
- **Findings.**
  - ols and odin-http build unmodified and pass functional checks against official.
  - `core:` coverage rose from 74 to 202 of 272 directories.
  - Eight miscompilations were found and fixed, seven of them from earlier milestones. Two
    of those seven were found only by the last sweep of upstream tests, after the audit:
    `string16` constants, and the `context` seen after an early `return`
    ([M7 report §7](m7/report/M7-report.md)).
  - Writing the invariants document found ten places where the documentation disagreed with
    the code ([docs/INVARIANTS.md](docs/INVARIANTS.md)).
- **Limitations.**
  - Objective-C, `matrix`, comprehensive SIMD and library build modes are deferred.
  - Generated-code wall time was not re-measured.
  - The new CI jobs have not run on GitHub ([M7 report §13](m7/report/M7-report.md)).
    They ran after M7 was published, and passed.

### M7.5: compatibility hardening, SIMD and engineering assurance (2026-12-20)

- **Question.** Is M7's compatibility evidence sound? Can the rest of Odin's SIMD support be
  added without giving up correctness or compile speed? And can the project's size and
  verification be stated and reproduced exactly ([`m7.5/BRIEF.md`](m7.5/BRIEF.md))?
- **Method.**
  - Re-examined the real-world sweep harness for errors that changed results.
  - Ran upstream's `tests/core` packages that had newly started to build, and fixed what
    they exposed, in Vili only.
  - Implemented the SIMD intrinsics against upstream's definitions, with edge-lane tests
    compared against official.
  - Gave every unchecked compiler invariant an enforcement point and a negative test.
  - Wrote a census script.
  - Benchmarked M7.5, M7 and alpha.2, all built from source, against official.
  - Re-ran the verification from a clean export.
  - Ran a time-limited internal audit
    ([M7.5 report](m7.5/report/M7.5-report.md); [WORKLOG](m7.5/report/WORKLOG.md);
    [audit](m7.5/report/M7.5-AUDIT.md)).
- **Findings.**
  - The sweep harness had recorded official's failed-test count as 0 in every test target:
    it read official's output twice through one process substitution. The M7 report had put
    three differences down to that.
  - Seven silent miscompilations were found and fixed, all in code older than M7.5:
    - assignments evaluated the value before the target's address (present since M3;
      found by `tests/core/compress`);
    - file-private `@(init)` procedures of library packages never ran (found by a
      progressive JPEG test);
    - four in M7's `#soa` lowering (found by `tests/core/runtime`);
    - float `simd_reduce_min`/`max` with NaN lanes and signed zeros (present since alpha.2;
      found by the final audit).
  - All 71 `simd_*` intrinsics are implemented. `core:` coverage rose from 202 to 235 of 272
    directories. The compiler's instruction counts stayed within 1.2% of M7's.
- **Limitations.**
  - Objective-C, matrices, inline assembly and the `using` statement are still deferred.
  - Vector code is correct but not optimized.
  - The random C ABI generator does not cover `#simd` types.

---

## 5. Experimental results

Representative measurements only; the full tables are in the linked reports.

### 5.1 Compile time and memory against the official compiler

The comparison changed character over the milestones. Until M4, Vili compiled a subset with no
runtime while official compiled its runtime, so these were **not equal work**; M4 is the first
equal-work comparison (same program, same unmodified runtime), though Vili still checks library
code only on demand.

| Milestone | Workload | Official `-o:none` | Vili native | Basis | Source |
|---|---|---:|---:|---|---|
| M2 | S5, 100k-line scalar | 1,174 ms | 202 ms | wall, not equal work | [M2 §16.2](m2/report/M2-GateB-report.md) |
| M3B | A3, 91k-line aggregate | 2,133.9 ms | 202.0 ms | wall, not equal work | [M3 §15](m3/report/M3-report.md) |
| M4 | S5 with runtime | 15,667 M instr. / 396 MiB | 1,416 M / 83 MiB | instructions, equal work | [M4 §6.1](m4/report/M4-report.md) |
| M4 (timed in M5) | S5 with runtime | 1,129.2 ms | 125.2 ms | wall, AC | [M5 §2](m5/report/M5-report.md); [`m4/results/m4-bench/summary.json`](m4/results/m4-bench/summary.json) |
| M5 | `core:fmt` hello (H1) | 5,161 M instr. | 691 M | instructions, battery | [M5 §8.1](m5/report/M5-report.md) |
| M5.5 | H1, p01–p12 | 214–241 ms | 85–102 ms | wall, battery (waived) | [M5.5 §9.3](m5.5/report/M5.5-COMPLETE-REPORT.md) |
| M6.5 | RS1–RS3 | 234–245 ms / 293–309 MiB | 91–98 ms / 41–42 MiB | wall, AC | [M6.5 §5](m6.5/report/M6.5-report.md); [docs/BENCHMARKS.md](docs/BENCHMARKS.md) |
| M6.5 | generated, 208k lines | 8,422 ms / 1,039 MiB | 508 ms / 273 MiB | wall, AC | [M6.5 §7–8](m6.5/report/M6.5-report.md) |

Raw data: [`m2/results/raw/`](m2/results/raw), [`m3/results/m3b-timed/`](m3/results/m3b-timed),
[`m4/results/m4-bench/`](m4/results/m4-bench), [`m5/results/m5-bench/`](m5/results/m5-bench),
[`m5.5/results/bench/`](m5.5/results/bench), [`m6.5/results/bench/raw/`](m6.5/results/bench).

### 5.2 Backend throughput

| Comparison | Result | Source |
|---|---|---|
| M1: Cranelift on S5 (451k OIR instructions) | ≈515 ns/instruction | [M1 §6](m1/report/M1-report.md) |
| M2: native vs Cranelift, identical verified OIR, 25 workloads | native 35–132 ns, Cranelift 487–1,814 ns; geometric mean 12.9× | [M2 §16.1](m2/report/M2-GateB-report.md); [`m2/results/tables.md`](m2/results/tables.md) |
| M3B: A3 aggregate code | native 46 ns, Cranelift 1,086 ns | [M3 §15](m3/report/M3-report.md) |
| M5.5: one development build | native 14.5–17.4 M OIR instr/s, Cranelift 1.4–1.5 M | [M5.5 §9.5](m5.5/report/M5.5-COMPLETE-REPORT.md); [`m5.5/results/bench/throughput.json`](m5.5/results/bench/throughput.json) |

### 5.3 Generated code against official `-o:none`

| Milestone | Workloads | Vili native, ratio to official `-o:none` run time | Source |
|---|---|---|---|
| M2 | 7 scalar programs, subset mode | geometric mean 0.60 (Cranelift 0.62) | [M2 §19](m2/report/M2-GateB-report.md) |
| M3B | 5 aggregate programs, subset mode | faster on 4 of 5 (RA5 6.6% slower); 6–39% slower than Cranelift | [M3 §16](m3/report/M3-report.md) |
| M4 (timed in M5) | 8 programs with runtime | slower on 5 of 8; RA1 1,456 vs 420 ms (3.5×) | [M5 §2](m5/report/M5-report.md) |
| M5.5 | RS1–RS3 (battery) | 1.05–1.63× | [M5.5 §9.4](m5.5/report/M5.5-COMPLETE-REPORT.md) |
| M6 | 12 workloads (battery) | 0.23–0.92× on 11 of 12; matmul 1.83× | [M6 §8](m6/report/M6-report.md) |
| M6.5 | 12 workloads (AC) | 0.23–0.93× on all 12 | [M6.5 §6](m6.5/report/M6.5-report.md); [`m6.5/results/bench/tables.md`](m6.5/results/bench/tables.md) |

Against optimizing compilers, Vili's code is slower: at M6.5 official `-o:minimal` is faster on
RS1, and clang `-O1`/`-O2` are faster on 7 of 9 paired kernels, by up to 5.5× (matmul, `-O2`)
([M6.5 report §6](m6.5/report/M6.5-report.md)).

### 5.4 Selected static and memory results

- **Frame and code size (M6):** RS1 `__text` 582,500 → 419,240 bytes; frame bytes of the stdlib
  programs −36% to −40%; prologue zeroing on RS1 10,188 → 35 instructions
  ([M6 report §7](m6/report/M6-report.md); [`m6/results/codestats/`](m6/results/codestats)).
- **Stack traffic (M3B, A3):** native 29.0% stack loads/stores, official `-o:none` 46.4%,
  Cranelift 16.7% ([M3 report §18](m3/report/M3-report.md); [`m3/results/m3b-frames.md`](m3/results/m3b-frames.md)).
- **Compiler memory (M6.5):** 40–63 MiB on the standard workloads; linear growth of about
  15 MiB per 1,000 generated procedures beyond 2,000 ([M6.5 report §8](m6.5/report/M6.5-report.md)).
- **Repository size (M7.5 census):** the M7 commit tracks 1,312,925 physical lines. 89.3% are
  raw benchmark results and 4.0% (52,596 lines; 45,262 source lines of code) are the Rust
  compiler source. A "1.3 million lines" description is accurate as a line count, but it is
  not the size of the compiler ([docs/CODEBASE-CENSUS.md](docs/CODEBASE-CENSUS.md);
  [`scripts/census.py`](scripts/census.py); [`m7.5/results/census/`](m7.5/results/census)).

### 5.5 How findings evolved (corrections and superseded claims)

Each earlier report is kept as written; the correction is recorded in a later document.

| Earlier claim | Later finding | Where corrected |
|---|---|---|
| M3 report compared its end-to-end ratio against official with "M2's 12.9×" | Different measurements: 12.9× is native vs Cranelift backend time on identical OIR; the end-to-end ratios against official were not equal work | [M3 report §15, "Correction"](m3/report/M3-report.md); required by [m4/BRIEF.md](m4/BRIEF.md) |
| M4 §7: Apple's C ABI passes a 128-bit integer in an aligned register pair that "can differ" in odd registers | Darwin arm64 does no even-register rounding; Vili's existing handling was already right | [M5 report §3.2](m5/report/M5-report.md); test `tests/odin/abi/abi_i128.*` |
| M5.5 README: generated code "comparable" to official `-o:none` | Measured 1.05–1.63× slower | [FINAL-AUDIT.md F-15](m5.5/report/FINAL-AUDIT.md) |
| M5.5 documents: no evaluation had found a behavioural difference | The `@(disabled)` miscompile had been found and fixed | [FINAL-AUDIT.md F-15](m5.5/report/FINAL-AUDIT.md) |
| M6: code generation "about 40% slower" in its own phase | Re-measured on AC: +99% time and +78% instructions on p03_containers; +53–78% instructions on other programs | Correction note at top of [M6 report](m6/report/M6-report.md); [M6.5 report §2, §4](m6.5/report/M6.5-report.md); [`m6.5/results/codegen-time/`](m6.5/results/codegen-time) |
| M6: matmul 1.83× official `-o:none` (battery) | The M6 binary re-measured on AC in M6.5: 1.96× | [M6.5 report §6](m6.5/report/M6.5-report.md); [docs/BENCHMARKS.md](docs/BENCHMARKS.md) |
| M6 wall clock had to run on battery | The M6 harness's power check could never pass on AC (it matched "Battery" in "InternalBattery") | [M6.5 report §4](m6.5/report/M6.5-report.md) |
| alpha.2 README/release notes: `-o:minimal` faster on most benchmark programs | Faster on one of twelve | Commit `961dd3e`; [M6.5 report, Release](m6.5/report/M6.5-report.md) |
| M6.5 stdlib speedups attributed to code generation (draft documents) | A third to a half came from honouring `#no_bounds_check` | [M6.5-AUDIT.md finding 6](m6.5/report/M6.5-AUDIT.md); [M6.5 report §6](m6.5/report/M6.5-report.md) |
| Original roadmap: M3 acceptance includes `-export-semantics` comparison; M4 removes subset mode; M5 parser accepts every file | Comparison done in M4; subset mode kept by the M4 brief; parser goal reached only in M5.5 (5 files rejected, also rejected by official) | [M3 report §22](m3/report/M3-report.md); [M4 report §8](m4/report/M4-report.md); [M5 report §6.4](m5/report/M5-report.md); [M5.5 report §5](m5.5/report/M5.5-COMPLETE-REPORT.md) |

---

## 6. Failed approaches, rejected optimizations and trade-offs

### 6.1 Tried and not kept, or not effective

- **Coverage-guided fuzzing (M5.5).** A stable-Rust SanitizerCoverage fuzzer worked, but in two
  200,000-input runs guidance reached fewer new edges than the same loop unguided (+1,594 vs
  +2,003 and +1,698 vs +1,885 of 183,427 edges); the mutators, not the queue, limit reach
  ([RELEASE-BACKLOG.md R-44](m5.5/report/RELEASE-BACKLOG.md); [`crates/difftest/src/covfuzz.rs`](crates/difftest/src/covfuzz.rs)).
- **Rematerialisation precheck limited to the entry block (M6.5):** no measurable gain;
  reverted ([M6.5 report §3.3](m6.5/report/M6.5-report.md)).
- **Home sharing in every function (M6.5):** kept only as a test hook
  (`VILI_NATIVE_SHARE_HOMES=1`); by default sharing applies only under register pressure,
  because the interference analysis costs compile time ([M6.5 report §3.3](m6.5/report/M6.5-report.md)).
- **A first home-sharing regression test** passed both with and without the rules it guarded,
  so it tested nothing; it was rewritten and checked by mutation ([M6.5 report §4](m6.5/report/M6.5-report.md)).
- **Time Profiler recording of the M6.5 candidate** hung and was abandoned; instruction counts
  were used instead ([M6.5 report §2](m6.5/report/M6.5-report.md)).
- **Bounded native aggregate-code fixes for the alpha (R-37):** "no bounded fix was worth its
  risk"; deferred to M6 ([M5.5 complete report §9.1](m5.5/report/M5.5-COMPLETE-REPORT.md)).
- **M6 did not write a new register allocator or implement stack-slot colouring;** unused-slot
  elimination plus the cleanup removed most temporaries ([M6 report §3.3](m6/report/M6-report.md)).

### 6.2 Considered and rejected or deferred

- **Block-parameter SSA in OIR** (M1, M2, M3A): not adopted; section 3.3.
- **Interning types into the OIR instruction stream** (M3A): measured as unnecessary at current
  sizes ([M3A report §7](m3/report/M3A-report.md)).
- **An own linker:** not justified by M0's link measurements ([M0 report §5](m0/report/M0-report.md)).
- **Branch relaxation** (M3A): designed and boundary-tested but not implemented ("only if
  needed"); implemented in M6 ([M3A report §12](m3/report/M3A-report.md); [M6 report §4](m6/report/M6-report.md)).
- **Backends rejected in the original research** (plan §7): QBE (no i128, atomics or SIMD),
  Tilde/TB (unmaintained, abandoned by upstream), C transpilation (kept only as an emergency
  testing fallback), direct use of TPDE (ELF only, C++).
- **Reproducing official ABI bugs:** rejected; Vili follows clang where official deviates (F1,
  F2) ([docs/ABI.md](docs/ABI.md)).

### 6.3 Trade-offs accepted on evidence

- **Compile speed vs code quality (M3).** Switching the default to native: A3 built 4.6× faster
  end to end than with Cranelift, while its code ran 6–39% slower than Cranelift's on aggregate
  programs ([M3 report §25–26](m3/report/M3-report.md)).
- **Single-pass allocation without eviction (M2)** was chosen for simplicity and measured at 2×
  Cranelift's stack traffic under pressure; eviction was added in M3A
  ([M2 report §7, §24](m2/report/M2-GateB-report.md); [M3A report §10](m3/report/M3A-report.md)).
- **On-demand library checking (M4 onward)** is the main reason Vili does much less work on
  stdlib programs; it means errors in unreached library code are not reported
  ([ON-DEMAND-CHECKING.md](m5/report/ON-DEMAND-CHECKING.md); [M4 report §8](m4/report/M4-report.md)).
  `--check-all` was added in M5.5 ([M5.5 complete report §6](m5.5/report/M5.5-COMPLETE-REPORT.md)).
- **Code quality vs compile time (M6, M6.5).** M6's cleanup made code generation markedly more
  expensive; M6.5 recovered the total compile time through frontend savings but not the
  backend phase itself ([M6.5 report §5](m6.5/report/M6.5-report.md)).
- **Peak memory in M2** was mixed because native held all machine code until object writing;
  streaming object writing was added in M3A ([M2 report §18](m2/report/M2-GateB-report.md);
  [M3A report §10](m3/report/M3A-report.md)).
- **Regressions recorded rather than hidden.** M3B's +21.7% frontend instructions on scalar
  code was reported and fixed in M4 only in part (still +16% over M3A); the M4 brief chose not to
  pursue it further ([M3 report §15](m3/report/M3-report.md); [M4 report §6.3](m4/report/M4-report.md)).

---

## 7. Correctness research

### 7.1 Oracle design

Expected outputs are never stored; the harness obtains them by running the official compiler
([docs/PROVENANCE.md §3](docs/PROVENANCE.md); [M1 report §5](m1/report/M1-report.md)). The
oracles in use ([docs/ARCHITECTURE.md, "Testing oracles"](docs/ARCHITECTURE.md)):

| Oracle | Checks | Harness |
|---|---|---|
| Official compiler | Output and exit status (stderr for runtime programs); diagnostic position and category | `difftest corpus`, `gen`, `sem`, `abi`, `layout` |
| OIR interpreter | Every backend on random OIR; the M6 cleanup before vs after | `difftest oir`, `oirmem`, `bench-check` |
| Two assemblers | Every encoded instruction vs `llvm-mc` and clang | `difftest enc` |
| libunwind | Compact unwind through every backend's frames | `difftest unwind` |
| Robustness | Mutated programs through every stage | `difftest fuzz`, `covfuzz` |

Generators and harness: [`crates/difftest/src/`](crates/difftest/src) (`progen.rs`, `semgen.rs`,
`layoutgen.rs`, `abigen.rs`, `oirgen.rs`, `encval.rs`, `fuzz.rs`, `covfuzz.rs`, `unwind.rs`).
The full suite with fixed seeds is [`m3/verify.sh`](m3/verify.sh) (30–31 steps).

### 7.2 Differential corpus growth

| Milestone | Corpus result | Source |
|---|---|---|
| M1 | run 79, abi 4, reject 31, unsupported 14 — all passed | [M1 §5](m1/report/M1-report.md) |
| M2 | 138/138 | [M2 §12](m2/report/M2-GateB-report.md) |
| M3A | 140/140 | [M3A §11](m3/report/M3A-report.md) |
| M3B | 204/204 | [M3 §12](m3/report/M3-report.md) |
| M4 | 260 passed, 0 failed | [M4 §5.1](m4/report/M4-report.md) |
| M5 | 307 passed, 0 failed | [M5 §7.1](m5/report/M5-report.md) |
| M5.5 | 450/450 | [M5.5 §8](m5.5/report/M5.5-COMPLETE-REPORT.md) |
| M6 | 450 (also with every branch in the far-branch layout) | [M6 §10](m6/report/M6-report.md) |
| M6.5 | 458 (also with home sharing forced and with far branches) | [M6.5 §10](m6.5/report/M6.5-report.md) |
| M7 | 651 | [M7 report §7](m7/report/M7-report.md) |
| M7.5 | 743 (also with home sharing forced, with far branches, and with the OIR verifier on optimized code) | [M7.5 report §16](m7.5/report/M7.5-report.md) |

The corpus is in [`tests/odin/`](tests/odin) ([tests/README.md](tests/README.md)). Tests were
retired only when their feature became supported, and the reports state that no test was
weakened ([M4 §5.1](m4/report/M4-report.md); [M5 §7.2](m5/report/M5-report.md); M6 audit
checked this specifically, [M6-AUDIT.md](m6/report/M6-AUDIT.md)).

### 7.3 Program generators

- **Scalar programs (`gen`)**: 40 random statements per program over every integer and float
  type, division edge cases, shifts, evaluation order through side-effecting calls. 840 in M1,
  2,100 per run from M2 on ([M1 §5](m1/report/M1-report.md); [M2 §12](m2/report/M2-GateB-report.md)).
- **Semantics programs (`sem`, M3B)**: pointer aliasing, slices, strings, groups, multiple
  results, `defer`, evaluation order, conversions; every index in range, every value defined
  ([M3 §12](m3/report/M3-report.md); [`m3/results/sem-300-2026.txt`](m3/results/sem-300-2026.txt)).
- **Layout probes (`layout`, M3B)**: 20–29 random types per program; 27,105 probes in 300
  programs; found two defects ([M3 §10](m3/report/M3-report.md)).

### 7.4 ABI verification

`difftest abi` generates C↔Odin programs with calls in both directions, up to 20 arguments,
variadic C callees, inline-asm checks that callee-saved registers survive, and (since M3B)
random aggregates whose layouts are checked against C `sizeof`/`offsetof`, with C compiled at
-O0, -O1, -O2 or -Os ([M2 §13](m2/report/M2-GateB-report.md); [M3 §11](m3/report/M3-report.md);
[docs/ABI.md, Tests](docs/ABI.md)). Result: 400/400 on every Vili backend; in 51 programs only
the official build fails, all traced to two deviations from the C ABI:

- **F1 (M2):** narrow unsigned results of exported `proc "c"` procedures not zero-extended.
- **F2 (M3B):** small non-HFA aggregates in `proc "c"` signatures lowered as `iN`, misplacing
  them and later arguments on the stack (offsets 0/1/2/4 instead of clang's 0/8/16/24)
  ([`m3/abi-probes/small-agg-stack/RESULT.md`](m3/abi-probes/small-agg-stack/RESULT.md)).

The harness tolerates these failures only for the official build and only for the checks they
predict. Minimal reproducers with draft issues are in [`m4/upstream-reproducers/`](m4/upstream-reproducers);
as of M5.5 they had not been submitted upstream (R-61, [M5.5 complete report §14](m5.5/report/M5.5-COMPLETE-REPORT.md)).
An M5 interoperability test corrected Vili's own documentation of 128-bit argument passing
(section 5.5).

### 7.5 Instruction encoding validation

The encoder ([`crates/codegen_native/src/enc.rs`](crates/codegen_native/src/enc.rs)) checks
every operand field and returns an error rather than a wrong word. `difftest enc` generates
random encodings and requires byte-identical output from both `llvm-mc` 22.1.8 and the clang 21
integrated assembler, plus rejection of invalid cases by both. M2: seeds 1–3 gave 28,742,
28,702 and 28,692 valid instructions (86,136 in all), 942/1,007/1,004 invalid ones rejected by
both, 0 failures ([M2 §6, §14](m2/report/M2-GateB-report.md)); the same totals recur in
the M5.5 verification ([M5.5 §8](m5.5/report/M5.5-COMPLETE-REPORT.md)). Unit tests round-trip
all 5,334 64-bit and 1,302 32-bit logical immediates through an independent `DecodeBitMasks`
implementation. Two architecturally unpredictable pair forms are rejected by policy. M6 added
`umulh` to the encoder fuzzer, which shifts the random draws so pre-M6 seeds no longer
reproduce the same sequences ([M6 §12](m6/report/M6-report.md)).

### 7.6 OIR-level testing

Random OIR modules are run in the interpreter and compiled by every backend, and objects are
compiled twice to check determinism: 500 modules (288,022 instructions) in M2; memory-heavy
modules (`oirmem`) since M3B; since M6 the interpreter also runs the cleanup's output
([M2 §15](m2/report/M2-GateB-report.md); [M3 §12](m3/report/M3-report.md); [M6 §4, §10](m6/report/M6-report.md)).
A planted bug (arithmetic shift via `ubfm`) was detected in 3 of 60 modules and minimized from
1,029 to 63 lines, then reverted ([M2 §15](m2/report/M2-GateB-report.md)). The interpreter's
memory model tracks per-byte initialization, object liveness and overlapping copies
([M3 §9](m3/report/M3-report.md); [docs/OIR-MEMORY.md](docs/OIR-MEMORY.md)); it cannot run
programs that use `base:runtime` ([M4 §5.7](m4/report/M4-report.md)).

### 7.7 Fuzzing

The in-process mutational fuzzer requires that every accepted input verifies and compiles under
every backend: 920,000 inputs in M1 (one bug), 60,000 per verification run since M2
([M1 §5](m1/report/M1-report.md); [M2 §15](m2/report/M2-GateB-report.md)). It is not
coverage-guided and has no output oracle; lowering bugs are visible only against the official
compiler because all Vili paths share lowering ([M5-AUDIT A-16](m5/report/M5-AUDIT.md)).
Coverage guidance was investigated in M5.5 (section 6.1). cargo-fuzz was not used because it
needs nightly Rust, which was not approved ([M2 §15](m2/report/M2-GateB-report.md)).

### 7.8 Regression tests

Every fixed defect has a regression test in the corpus or in Rust integration tests
([`crates/vili/tests/`](crates/vili/tests), [`crates/oir/tests/`](crates/oir/tests),
[`crates/codegen_native/tests/`](crates/codegen_native/tests)). Backend tests added in M6.5 were
checked by mutation: with the guarded rule removed, each test must fail ([M6.5 §4](m6.5/report/M6.5-report.md)).
The M3A relocation invariant (`check_relocs`) runs on every function and turns a misplaced
relocation into a compile error ([M3A §10](m3/report/M3A-report.md)). Refactors in M3A and
M6.5 were checked with byte-identical output tools ([`m3/tools/equiv.py`](m3/tools/equiv.py);
[`m6.5/scripts/same_code.sh`](m6.5/scripts/same_code.sh)).

### 7.9 Defects found by audits and by non-corpus evaluations

**About the audits.** Each audit was time-boxed (30 minutes of wall clock) and run as parallel
"read-only reviewers" plus direct probes, within the project's AI-assisted development process.
They were internal reviews, not independent human reviews. Every audit report states that it
does not establish correctness.

| Audit | Duration | Method | Source |
|---|---|---|---|
| M5 pre-alpha | about 10 min | 4 reviewers + probes | [M5-AUDIT.md](m5/report/M5-AUDIT.md) |
| M5.5 step 11 | under 2 min | — | [M5.5 complete report §12](m5.5/report/M5.5-COMPLETE-REPORT.md) |
| M5.5 final hardening | 10 min 18 s | 6 reviewers + 80+ probe programs | [FINAL-AUDIT.md](m5.5/report/FINAL-AUDIT.md) |
| M6 final | 6 min 33 s | 3 reviewers (code reading only) | [M6-AUDIT.md](m6/report/M6-AUDIT.md) |
| M6.5 final | findings by about 12 min | 3 reviewers | [M6.5-AUDIT.md](m6.5/report/M6.5-AUDIT.md) |
| M7 final | about 10 min | 3 reviewers + fresh-copy verification | [M7-AUDIT.md](m7/report/M7-AUDIT.md) |
| M7.5 final | findings by about 12 min | 3 reviewers + author checks | [M7.5-AUDIT.md](m7.5/report/M7.5-AUDIT.md) |

**Wrong-code and data-loss defects, and how they were found:**

| Defect | Kind | Found by | Fixed in |
|---|---|---|---|
| Native float-store base clobber (latent since M2) | miscompile | `layout` generator (M3B) | M3B ([M3 §12](m3/report/M3-report.md)) |
| Native multi-result register hint; Darwin alignment-16 pairs; 1 TiB array silently became an 8-byte slot | miscompiles | `oirmem`, ABI corpus, robustness probes (M3B) | M3B |
| `bool(256)` false (MC-1); named-result defaults ignored (MC-6); `#shared_nil` tag kept (MC-7) | silent wrong output | stdlib programs (M5) | M5 ([M5 §3.3](m5/report/M5-report.md); [WORKLOG](m5/report/WORKLOG.md)) |
| `case any` binds a wrong value (A-01); partially overlapping aggregate copies (A-02) | silent wrong code | M5 audit | M5.5 |
| `-o X` deletes user's `X.o` (A-10) | data loss | M5 audit | M5.5 |
| `@(disabled)` ignored | silent miscompile | real-world evaluation (M5.5) | M5.5 |
| `-out:` naming a source file replaced it (F-1); CRLF raw strings kept `\r` (F-3); relative `foreign import` paths resolved wrongly (F-2) | data loss; silent wrong value; wrong library | M5.5 final audit | M5.5 |
| Returning call before a `-> !` call treated as cold | miscompile introduced in M6 | M6 audit (two reviewers independently) | M6 |
| Home-sharing interference ignored a read before a coalescing candidate | miscompile introduced in M6.5 | M6.5 audit | M6.5 |
| 128-bit C-call result high half (latent) | miscompile | exposed by M6 forwarding, corpus | M6 ([M6 §4](m6/report/M6-report.md)) |
| Eight in M7, among them empty string constants with a non-nil pointer (since M4), `string16` constants read as UTF-8, and the `context` after an early `return` | silent miscompiles, seven older than M7 | ols, the stdlib work, the M7 audit, the final upstream sweep | M7 ([M7 §7](m7/report/M7-report.md)) |
| Assignment evaluation order (value before the target's address) | silent miscompile, since M3 | upstream `tests/core/compress` (M7.5) | M7.5 ([WORKLOG](m7.5/report/WORKLOG.md)) |
| File-private `@(init)` procedures of library packages never ran; four `#soa` defects in M7 code | silent miscompiles | upstream `tests/core` packages (M7.5) | M7.5 |
| Float `simd_reduce_min`/`max` with NaN lanes and signed zeros | silent miscompile, since alpha.2 | M7.5 audit | M7.5 ([M7.5-AUDIT.md](m7.5/report/M7.5-AUDIT.md)) |

The pattern recorded across these milestones is that the hand-written corpus under-sampled real
library code and unusual code shapes; this was recorded as audit finding A-17 and motivated the
real-world evaluations and stdlib surveys ([M5-AUDIT.md](m5/report/M5-AUDIT.md)).

### 7.10 What the verification does not establish

- No independent oracle for the frontend and lowering: Cranelift and the interpreter share them
  ([M5.5 complete report §8](m5.5/report/M5.5-COMPLETE-REPORT.md)).
- Only observable output is compared; address-dependent output is excluded
  ([M5 §7.4](m5/report/M5-report.md); [M3 §9](m3/report/M3-report.md)).
- Diagnostics are compared by first-error position and category, not wording
  ([M5-AUDIT A-16](m5/report/M5-AUDIT.md)).
- Live debugging with lldb was never verified, because Developer Mode stayed off
  ([M1 §6](m1/report/M1-report.md); [M5.5 §8](m5.5/report/M5.5-COMPLETE-REPORT.md)).
- Some semantics (float→int conversion, division traps) are pinned to observed `-o:none`
  behaviour of one release, not to a specification ([M1 §8](m1/report/M1-report.md)).
- No large real program has been compiled end to end ([M5.5 §8](m5.5/report/M5.5-COMPLETE-REPORT.md)).

---

## 8. Real-world compatibility progression

| Milestone | What compiled | Measured compatibility | Source |
|---|---|---|---|
| M1 | Single-file scalar subset, no runtime (subset mode) | 128 hand-written corpus programs | [M1 §3, §5](m1/report/M1-report.md) |
| M3B | Typed subset with aggregates; minimal multi-file packages, no imports | 204 corpus programs | [M3 §2–3](m3/report/M3-report.md) |
| M4 | Unmodified `base:runtime`; maps, dynamic arrays, `any`, type info, TLS | 24 runtime programs; no `core:` | [M4 §1, §7](m4/report/M4-report.md) |
| M5 | 31 packages as reached: `base:runtime`, `core:fmt` and 29 further `core:` packages | Practical programs 10/12; `tests/issues`: 12 identical, 10 unsupported, 0 miscompiled (206 n/a); real projects: 34 of 39 compile-only targets unsupported, 1 parser defect; `core` survey 55 ok, 62 wrong rejections; parser 3,229/3,347 | [M5 §1, §4–6](m5/report/M5-report.md); [`m5/results/realworld/`](m5/results/realworld) |
| M5.5 | Plus `vili test`, `-collection`, `-define` | 375 targets: 75 agree, 0 wrong outputs, 5 wrong rejections, 181 unsupported feature or option, 114 rejected by official too; `core` survey 74 ok, 0 wrong rejections; parser 3,342/3,347 | [M5.5 §4–5, §7](m5.5/report/M5.5-COMPLETE-REPORT.md); [REALWORLD.md](m5.5/report/REALWORLD.md); [STDLIB-SURVEY.md](m5.5/report/STDLIB-SURVEY.md); [PARSER-SURVEY.md](m5.5/report/PARSER-SURVEY.md) |
| M6.5 | `#no_bounds_check` and `-no-bounds-check` | The 375 targets give results byte-identical to alpha.1's final run; `tests/core`/`tests/issues` and the stdlib sweep not re-run | [M6.5 §10](m6.5/report/M6.5-report.md) |
| M7 | Dynamic literals, `[dynamic; N]T`, `#load` family, `bit_field`, `#align` > 16, `#soa`, atomics, endian types, array arithmetic and more | ols and odin-http build and pass functional checks; markdown-preview 6/6 test packages; `core` survey 202 ok, 0 wrong rejections; upstream tests in [M7 §6](m7/report/M7-report.md) | [M7 report](m7/report/M7-report.md); [`m7/results/`](m7/results) |
| M7.5 | All `simd_*` intrinsics, `#simd` in the C ABI, AArch64 crypto intrinsics, wide bit_sets, `#soa` pointers, and many smaller items | ols with leak checking enforced; four odin-http examples; `core` survey 235 ok, 0 wrong rejections; 375 upstream targets: 156 agree (M7: 123), 0 wrong rejections, 0 internal errors | [M7.5 report §6–7](m7.5/report/M7.5-report.md); [`m7.5/results/`](m7.5/results) |

**Real projects** (ols `d2d09b5`, karl2d `0f9f6a3`, odin-http `5e301be`, markdown-preview
`8d17653`): none builds completely as of M5.5/M6.5. They stop at dynamic literals (ols),
`[dynamic; N]T`, `#exists` and `#load` (karl2d), `[dynamic; N]T` in `core:nbio` (odin-http),
and `#load`, `#soa` and array arithmetic (markdown-preview; 2 of 9 packages check)
([M5.5 complete report §7](m5.5/report/M5.5-COMPLETE-REPORT.md)). `[dynamic; N]T` is the largest
single blocker (R-74). M7 removed these blockers: ols and odin-http now build unmodified, and
markdown-preview's test packages pass, while karl2d still needs `matrix` and Objective-C
([M7 report §2, §5](m7/report/M7-report.md)). The current user-facing summary is
[docs/release/COMPATIBILITY.md](docs/release/COMPATIBILITY.md).

---

## 9. Research limitations

### 9.1 Unequal compiler workloads

Vili implements a subset of Odin, checks library code only as far as a program reaches it,
emits no debug information, and has no optimizing mode; official checks everything it imports
and runs LLVM with debug-capable output ([docs/BENCHMARKS.md](docs/BENCHMARKS.md);
[M5 §8.1](m5/report/M5-report.md)). Before M4, Vili also compiled no runtime. Every compile-time
ratio against official in this document is therefore an observation about these builds, not
evidence that Vili is generally faster. Several comparisons also measure "excluding the link"
differently per compiler ([M6.5 §7](m6.5/report/M6.5-report.md)).

### 9.2 Incomplete language support

Atomics, `[dynamic; N]T`, dynamic literals, `bit_field`, `#soa`, matrices, most SIMD,
Objective-C, inline `asm`, `#load`/`#exists` and other features are refused with
`[unsupported]` ([docs/release/KNOWN-LIMITATIONS.md](docs/release/KNOWN-LIMITATIONS.md)). Five
upstream issue tests and three audit-found cases of valid code are still rejected, and a few
invalid programs are accepted ([M5.5 complete report §13](m5.5/report/M5.5-COMPLETE-REPORT.md)).
No DWARF; first error only; single-threaded; no incremental compilation.

### 9.3 Hardware and measurement conditions

- One fanless MacBook Air M2 with 8 GB; throttling affects long runs ([M0 DEVIATIONS #12](m0/report/DEVIATIONS.md)).
- Several milestones measured on battery: M3A development counts, all of M4 (counts only), M5
  (counts only), M5.5 wall times (waived), M6 wall times (approved; and the harness could not
  have run on AC, section 5.5). M3A's gate timings, M4's timed suite (run in M5) and all of
  M6.5 are on AC power.
- Short benchmark cells have high variance (9–19% CV in M2/M3), reported as measured.
- M6.5 did not re-run four wall-time batches above 5% CV, contrary to the method
  ([M6.5 §9](m6.5/report/M6.5-report.md)).
- Workloads are small programs or generated code; none of the four real projects builds.
- One pinned upstream release; LLVM 22 was never measured.
- The `work/` directory with frozen comparison binaries is local and not committed; older
  compilers must be rebuilt from their commits ([M6.5 §1](m6.5/report/M6.5-report.md)).

### 9.4 Gaps in independent verification

- **No independent human review is recorded** for any milestone. The audits were internal,
  AI-assisted and time-boxed (section 7.9).
- The original research plan, which records the motivation and the external sources consulted,
  is not in the repository.
- Raw evidence was sanitized of machine paths before publication; the originals are kept
  privately (commit `040e5fb`), so the public evidence is a sanitized copy, and
  pre-rewrite commit hashes in older reports do not resolve.
- Upstream was not asked to confirm F1/F2.

---

## 10. External references

**No external literature was consulted in preparing this document.** The sources below are those
the repository or the original research plan records as consulted.

### 10.1 Consulted in the original research, 2026-12-13

From the original research plan, §14 (the plan itself is not in the repository):

- **Upstream Odin** at commit `709b1cf510c95f4890976aae2f57e06e2efde230`: compiler sources
  (`src/tokenizer.cpp`, `parser.cpp`, `checker.cpp`, `checker_global.cpp`, `check_*.cpp`,
  `types.cpp`, `exact_value.cpp`, `llvm_backend*.cpp`, `llvm_abi.cpp`, `linker.cpp`,
  `cached.cpp`, `build_settings.cpp`, `main.cpp` and others), `base/runtime`, `core/rexcode`,
  `odin.ebnf`, CI and governance files, the `codegen` and `bill/codegen-benchmark` branches.
- **Upstream PRs and issues:** #6483 (Tilde removal), #6481, #7701, #7720, #7729, #7747, #3896;
  issues #8460, #8548, #2704.
- **Upstream documentation:** releases dev-2026-04 to dev-2026-12; the Odin FAQ and
  specification pages; newsletters 2023-07, 2026-10, 2026-12; the 2017 blog post on a custom
  backend; forum threads; a third-party post on Odin compile speed.
- **Tilde/Cuik:** the Cuik repository and TB documentation; c3c commits removing TB.
- **Other Odin implementations and tools:** thor, odinc (Su3h7aM), odin-son, odin_compiler,
  Bor, codin, Thor, ols, tree-sitter-odin, MetOdin.
- **Backends and compiler literature:** inkwell and llvm-sys; LLVM AArch64 target sources;
  Cranelift (varargs issue #1030) and posts on aegraphs and regalloc2; rustc_codegen_cranelift;
  QBE; **TPDE (arXiv 2505.22610)**; Zig devlogs, release notes and a post on incremental
  compilation internals; Go release notes and its register allocator and code-signing sources;
  **V8 Liftoff and Sparkplug** posts; **copy-and-patch (arXiv 2011.13127)**; PEP 836; LWN 964735.
- **Platform:** Apple, "Writing ARM64 code for Apple platforms"; Apple code-signing
  documentation; lld `MachO/UnwindInfoSection.cpp`; libunwind `compact_unwind_encoding.h`; the
  `object` crate's Mach-O writer; Chromium `mac_lld.md`; mold and wild release notes.
- **Rust ecosystem:** crates.io entries for regalloc2, object, gimli, dynasm, iced-x86 and
  others; Zig PR #7920; Carbon's parse tree header.
- **Prior art:** gccrs, mrustc, Go 1.5 notes, c3-lang.org "How bad is LLVM really".

### 10.2 Recorded as consulted during the milestones

From [docs/PROVENANCE.md](docs/PROVENANCE.md):

- **Upstream Odin source files studied for reimplemented behaviour** (lexer, parser, checker,
  type layout, ABI, type information, maps, startup, `when` cycles, nesting limit, test runner),
  each listed with the Vili file that mirrors it (§1).
- **Arm Architecture Reference Manual for A-profile** (encoding diagrams, `DecodeBitMasks`,
  `VFPExpandImm`) for the encoder (§2, "Native backend (M2) — sources of knowledge").
- **AAPCS64** and Apple's "Writing ARM64 code for Apple platforms" for the calling convention,
  confirmed against clang output ([`m3/abi-probes/`](m3/abi-probes)).
- **macOS SDK `mach-o/compact_unwind_encoding.h`** for compact unwind constants.
- **TPDE and V8 Liftoff** as design ideas only; "no code was read from these projects for the
  implementation".

### 10.3 Tools used as oracles (not distributed)

The official Odin release binary; `llvm-mc` and `llvm-objdump` (Homebrew `llvm@22` 22.1.8);
Apple clang, its integrated assembler, `ld`, `otool`, `size`, `dsymutil`, lldb; the system
libunwind; hyperfine 2.0.0 ([docs/PROVENANCE.md §2, §4](docs/PROVENANCE.md)).

---

## 11. Reproducibility

[VERIFYING.md](VERIFYING.md) is the reproduction workflow. It goes from a fresh clone to the
complete verification:

- **Fetching.** `scripts/fetch-official.sh` fetches the pinned upstream source and the
  official release binary, and checks the commit, a clean tree, the SHA-256 and the reported
  version. `scripts/fetch-corpus.sh` fetches the four projects at their pinned commits and
  refuses local changes.
- **Profiles.** `scripts/verify.sh quick` runs formatting, the tests, the differential
  corpus and the standard-library smoke test. `scripts/verify.sh full` adds clippy, the
  native-only and frontend-only builds, every random generator, both fuzzers, the encoder
  check and the full survey. `scripts/project-check.sh` runs the functional checks of
  odin-http, markdown-preview and ols.
- **Checked from a fresh copy (M7).** The workflow was run on a copy of exactly the files git
  would publish, with dependencies from local mirrors. The quick profile and all three
  project checks passed. The full profile's result is in
  [M7 report §11](m7/report/M7-report.md). The timings are in VERIFYING.md.
- **CI.** [`.github/workflows/ci.yml`](.github/workflows/ci.yml) adds a differential job
  (official compiler, corpus, smoke test, odin-http) and a release job (package, install
  into an empty prefix, run). [`verify-full.yml`](.github/workflows/verify-full.yml) runs the
  full profile by hand or weekly. These had not run on GitHub at the end of M7, because
  nothing was pushed.
- **Benchmarks.** Each benchmark record names its revision, command, flags, hardware and raw
  data ([`m7/results/bench/README.md`](m7/results/bench/README.md);
  [docs/BENCHMARKS.md](docs/BENCHMARKS.md)).
- **Earlier milestones.** M0 has its own reproduction ([m0/README.md](m0/README.md)), and
  each report has a reproduction section ([M2 §30](m2/report/M2-GateB-report.md),
  [M3 §27](m3/report/M3-report.md), [M4 §11](m4/report/M4-report.md),
  [M5 §14](m5/report/M5-report.md), [M5.5 §15](m5.5/report/M5.5-COMPLETE-REPORT.md),
  [M6 §9](m6/report/M6-report.md), [M6.5 §9](m6.5/report/M6.5-report.md)).
- **Known obstacles.**
  - Apple Silicon macOS only.
  - Encoder validation needs `llvm-mc`.
  - The frozen comparison binaries are not committed; alpha.2 is rebuilt from its tag.
  - Wall-clock harnesses refuse battery power unless told otherwise.
  - The release archive's reproducibility was verified on one machine only
    ([FINAL-AUDIT.md F-13](m5.5/report/FINAL-AUDIT.md)).

---

## 12. AI-assisted development disclosure

- **Who did what.**
  - Anthropic's Claude, working through Claude Code, wrote most of Vili: the code, the tests
    and the documentation, including this document.
  - The project's owner set the goals, wrote the milestone briefs, made the decisions
    recorded in them, and approved each commit, push and release.
  - See [README, "Development with AI assistance"](README.md) and
    [CONTRIBUTING.md](CONTRIBUTING.md).
- **Commit trailers.** Every commit in the public history carries a `Co-Authored-By`
  trailer naming a Claude model (`git log`).
- **Recorded risk.** The original research plan listed AI-assisted development as a risk:
  plausible-but-wrong semantics, and code bloat. Its mitigation was oracle-driven testing
  (section 1).
- **Reviews.** Every audit in this record was internal and AI-assisted: parallel reviewer
  agents within the same process, with time limits. **None is an independent review, and
  none is a human code review.** Human involvement is recorded as owner direction, decisions
  and approvals. No systematic line-by-line human review of the code is recorded.
- **Evidence.** The correctness evidence is therefore mostly automated. It consists of:
  - differential testing against the official compiler;
  - random program, layout, ABI and OIR generators;
  - a structure-aware fuzzer;
  - encoder validation against two assemblers;
  - byte-identical refactor checks;
  - real projects' own test suites.
  A passing suite shows agreement on what it exercises. It does not prove the compiler
  correct.
- **For reviewers.** [REVIEW-GUIDE.md](REVIEW-GUIDE.md) lists the highest-risk components,
  the assumptions that are not checked, and the past miscompilations, for an outside
  reviewer.
