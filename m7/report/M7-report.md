# M7 report: real-world Odin compatibility

**Status: complete, not committed.** Nothing from M7 has been committed, pushed, tagged or released; each of those waits for approval.

**Reference:** official Odin `dev-2026-12` (`709b1cf`) and its unmodified standard library, the same as alpha.2. The upstream version was not changed.

**Machine:** Apple M2, 8 GB, macOS 27.2.1.

**Companion documents:**
- [WORKLOG.md](WORKLOG.md): every change, with its tests.
- [M7-AUDIT.md](M7-AUDIT.md): the final audit.
- [MAINTAINABILITY-REVIEW.md](MAINTAINABILITY-REVIEW.md).
- [`m7/results/`](../results/): the surveys, project records and benchmarks.
- Root documents: [VERIFYING.md](../../VERIFYING.md), [REVIEW-GUIDE.md](../../REVIEW-GUIDE.md), [RESEARCH.md](../../RESEARCH.md).
- [docs/INVARIANTS.md](../../docs/INVARIANTS.md) and [docs/DECISIONS.md](../../docs/DECISIONS.md).

**AI assistance.** M7 was carried out by an AI coding assistant (Claude) working under the project owner's direction. The audits and reviews in this report are internal and AI-assisted. None of them is an independent or human review.

## Summary

| Measure | Start of M7 (alpha.2) | End of M7 |
|---|---|---|
| Standard-library directories checked by both compilers (of 272) | 74 | **202** |
| Directories Vili refuses as unsupported while official accepts | 183 | 55 |
| Directories Vili wrongly rejects | 0 | 0 |
| Real projects building unmodified, with functional checks | 0 of 4 | **2 of 4**: ols (1081/1081 tests, identical LSP responses) and odin-http (HTTP probe identical). A third, markdown-preview, passes all 6 test packages; its app needs Objective-C. |
| Differential corpus (programs compared against official) | 458 | 651, all passing |
| Compile cost against alpha.2 (instructions, 12 workloads) | 1.00× | 1.006–1.012× |
| Generated code against alpha.2 (instructions) | 1.00× | 0.999–1.001× |

The start count of 183 comes from M7's stricter survey, which classifies by exit status. The brief's 176 used M5.5's method.

## 1. Initial compatibility baseline

The baseline was alpha.2 (tag `v0.1.0-alpha.2`) on the pinned reference. The survey script `m7/scripts/stdlib_survey.sh` replaces M5.5's, which had counted a failing run without a recognised diagnostic as `ok`. It checks every `core` directory with both compilers:

- Vili runs `vili check DIR --runtime`;
- official runs `odin check DIR -no-entry-point`.

Results at the start (`m7/results/stdlib/survey-start.tsv`):
- 74 directories were ok in both compilers;
- 183 were refused by Vili as unsupported while official accepted them;
- 13 failed in both, mostly platform-specific;
- 2 were unsupported in Vili while failing in official.

The most frequent first blockers were:
- `#align` above 16;
- `bit_field`;
- endian-specific enums and bit_sets;
- atomics: `atomic_thread_fence` alone blocked 37 directories.

None of the four real projects built.

## 2. Real-world project dependency and blocker analysis

Each project was built repeatedly. Each time, the first blocker was fixed in Vili, never in the project or the standard library, and the build was run again. The blockers, in the order each project met them:

- **odin-http** (`examples/minimal`):
  - block constants used before their declaration;
  - indexing through `^string`;
  - composite map keys;
  - `for x in EnumType`;
  - procedure-type specializations whose parameter names differ;
  - `auto_cast`;
  - enum arithmetic;
  - atomics and `cpu_relax` (`core:sync`);
  - order-independent constants inside `when` branches (`core:nbio`);
  - `or_else` with a diverging call (`core:net`);
  - `offset_of_by_string` with `using` fields;
  - `[?]T` literals with indexed elements (`core:log`).
  - `[dynamic; N]T` (`core:nbio`) came first.
- **ols:**
  - dynamic array and map literals;
  - `#soa` and `intrinsics.alloca` (`core:encoding/cbor`);
  - two-value `&u.(T)`;
  - procedure groups with multi-value arguments;
  - `x->f(args)`;
  - enum ranges in `case`;
  - the `prefetch`, `likely` and `unlikely` intrinsics;
  - foreign variables (`environ`);
  - `**x`.
  - It also exposed a miscompilation (section 7).
- **markdown-preview** (test packages):
  - `#load` and `#load_directory` (the formula package embeds 20 fonts);
  - `or_else` with several values;
  - array programming;
  - `#simd[$N]$E` patterns.
  - The app itself needs Objective-C (Metal, through `vendor:darwin`) and `-build-mode:static`.
- **karl2d:** the first blocker is still `matrix[4, 4]f32`. Its macOS platform layer needs Objective-C (`vendor:darwin/AppKit`), so implementing `matrix` alone would not make it build on this platform.

The external dependencies are separate from Vili's functionality:
- ols and odin-http need none beyond libc;
- markdown-preview's tests link md4c, compiled by the test script, and a prebuilt static library from the repository (`libmdcore_math.a`);
- ols needs its `builtin` folder at run time, with either compiler.

## 3. Implemented language features

All of these are recorded in the work log with their tests:

- **Containers and literals:**
  - `[dynamic; N]T`;
  - dynamic array and map literals (`#+feature dynamic-literals`, `-dynamic-literals`);
  - `[?]T` with indexed elements;
  - `#partial` enumerated-array literals, with the completeness check upstream makes;
  - composite map keys.
- **Compile-time evaluation:**
  - `#load`, `#load_directory`, `#load_hash`, `#exists`, `#hash`, `#location`, and `#config` through `-define`;
  - `type_merge`, `type_has_field`, `type_field_type`, `type_base_type`, `offset_of_by_string`;
  - order-independent block and `when` constants;
  - enum ranges in `case`.
- **Data layout:**
  - `bit_field`;
  - `#align(N)` up to 4096, for fields, types and globals, with frames aligned through `alloca`;
  - `#min_field_align` and `#max_field_align`;
  - `#soa` arrays, slices and dynamic arrays, `soa_zip` and `soa_unzip`;
  - endian-specific enums, bit_sets and integer operations.
- **Atomics:** the `intrinsics.atomic_*` family with every ordering, fences and `cpu_relax`.
  - Atomics are real atomic instructions (LSE, `ldar`/`stlr`, `dmb`), never ordinary loads and stores.
  - Lock-free sizes only; misaligned and `#packed` operands are refused, as upstream does.
- **Arithmetic:**
  - element-wise array arithmetic and swizzles;
  - `abs` of complex and quaternion values;
  - `#simd` shuffles and swizzles;
  - `read_cycle_counter`.
  - Comprehensive SIMD is deferred: 38 `simd_*` intrinsics are still missing.
- **Procedures:**
  - procedure groups with multi-value arguments, and upstream's container-first diagnosis;
  - `x->f(args)`;
  - foreign variables;
  - `c_va_*`;
  - raw-union C varargs.
- **Values and expressions:**
  - `**x` and `expand_values(x)`;
  - `or_else` with several values or a diverging call;
  - two-value `&u.(T)` and `&m[k]`;
  - `for x in EnumType`;
  - `auto_cast`;
  - enum arithmetic.

**Deferred, as the brief allows:**
- Objective-C;
- comprehensive SIMD;
- inline assembly;
- `matrix` types;
- static and shared library build modes (see section 5);
- map specialization (to M9).

## 4. Standard library compatibility improvements

| Point in M7 | ok in both | Unsupported (official ok) | Wrong rejections |
|---|---|---|---|
| Start | 74 | 183 | 0 |
| After `bit_field` | 160 | 97 | 0 |
| After endian types | 189 | 67 | **1** (fixed in the next step) |
| End of step 4 | 202 | 55 | 0 |
| End of M7 (`survey-final.tsv`) | **202** | 55 | **0** |

- **What the survey covers.** The survey checks every declaration of each directory (`vili check --runtime` of the directory as the initial package). It does not run the code. Running code is covered by the corpus, the 34-package smoke test (`scripts/stdlib-smoke.sh`) and the projects.
- **What still blocks.** Of the 55 directories still unsupported, 29 first stop at `#simd` parameters or results of `"c"` procedures. Six stop at Objective-C, three at LLVM intrinsics in foreign blocks and three at `intrinsics.syscall`; the rest are single items.
- **Check modes.** Both are preserved. A program build checks on demand: what the program reaches. `--check-all` checks everything.

## 5. Real-world project build and execution results

| Project | Parses | Checks | Compiles | Links | Executes | Functional check |
|---|---|---|---|---|---|---|
| ols `d2d09b5` | yes | yes | yes | yes | yes | 1081/1081 tests (official 1081/1081); LSP responses identical to official in 3/3 scripted sessions |
| odin-http `5e301be` (`examples/minimal`) | yes | yes | yes | yes | yes | 3 GETs, a POST and 20 concurrent requests: answers identical to official (date header masked) |
| markdown-preview `8d17653` | yes | test packages | test packages | test packages | test packages | 6/6 test packages, 281 tests, with both compilers; the app needs Objective-C |
| karl2d `0f9f6a3` | yes | no (`matrix`, then Objective-C) | — | — | — | — |

- **Unmodified.** All projects were used unmodified, against the unmodified standard library.
- **Shutdown hang.** odin-http's server hangs on shutdown after a concurrent burst. This happens with official Odin too, so it is not counted as a Vili defect.
- **Fresh-copy check.** `scripts/project-check.sh` repeats these checks. They passed from a fresh copy of the repository.

**Build modes, linking and integration (brief section 7):**
- These work as the projects need them:
  - `-define`, `-collection`, `-extra-linker-flags`;
  - foreign imports of system libraries, frameworks and static archives.
- `-build-mode:static` and `-build-mode:shared` are not implemented, for two reasons:
  - The only target that uses one is markdown-preview's app, which also needs Objective-C.
  - The brief allows a build mode only when ABI, symbol visibility and linkage are preserved. Official's library modes export runtime initialization; matching that was not verified.
- No new system dependencies were installed.

## 6. Upstream test results

The M5.5 sweep of 375 targets was re-run on the final code (`m5.5/scripts/realworld.sh`; results in `m7/results/realworld/realworld-m7-final.tsv`). It covers the four projects, the upstream examples, `tests/core`, `tests/internal` and `tests/issues`. Official `odin test -o:none` and `vili test` are compared on exit status and the counts of passing and failing tests.

| Outcome | alpha.2 (run 6) | M7 |
|---|---|---|
| Same output, compiles or checks with both | 75 (all categories) | 42 (`same` 4, `compiles` 16, `checks` 22) |
| Test packages with the same results | 48 | **81** |
| Test packages with different results | 0 | 5, all environmental (below) |
| Vili crashes while official passes | 0 | 3: two environmental, one a documented runner limitation (below) |
| Wrong rejections (official accepts) | 5 | 15 (below) |
| Missing diagnostics (official rejects) | 0 | 2 |
| Stop at an unsupported feature or option | 181 + options | 91 + 24 options |
| Not applicable (official fails too, or no test) | 114 | 112 |

The two runs classify slightly differently, so only the per-target movements are exact:
- 64 targets that alpha.2 refused as unsupported now get further;
- no target that alpha.2 handled correctly is worse.

The first M7 run of the sweep found the two miscompilations, the regression and the wrong rejection in section 7. Those are fixed; this is the run after the fixes.

**Different results, crashes and missing diagnostics, examined one by one:**
- `tests/core/sys/kqueue` and `sys/posix` start `ODIN_ROOT/odin`, which the source tree used as Vili's `ODIN_ROOT` does not have. With the release directory as `ODIN_ROOT`, Vili passes 1/1 and 14/14.
- `unicode`, `text/i18n` and `test_pr_7848` need test assets that upstream downloads separately. Both compilers fail the same tests; the sweep's parser missed official's failure count.
- `encoding/hxa`: the missing asset, then a trap that ends `vili test`'s whole run (no per-test panic recovery).
- `tests/core/mem` crashes in `testing.expect_leaks`, because `vili test` installs no tracking allocator (documented).
- `ols/tests` looks for its `builtin` folder relative to the working directory. `scripts/project-check.sh ols` runs it properly: 1081/1081.
- Missing diagnostics: `test_issue_5105_5569` (a deferred-procedure call in a ternary) and `test_issue_atomic_access` (a field written plainly and also accessed atomically).

**Wrong rejections still open.** Official accepts these and Vili refuses them. Each is a rejection, not wrong code:

| Target | First error from Vili |
|---|---|
| `core/archive/sevenz`, `core/archive/zip` | comparison of a union with a converted variant (`err == compress.Error(..)`) |
| `core/compress` | an implicit selector whose type comes from context (`.Level_1`) |
| `core/fmt` | an `#soa` compound literal with positional element values |
| `core/hash` | `#hash` of a constant that is not a string literal |
| `core/runtime` (twice: `tests/core` and via `tests/issues`) | a name declared later in the procedure's scope |
| `core/text/edit` | a static local with a non-constant initializer |
| `tests/internal` | a bit_set over `[4]u64` (a 256-bit set) |
| `test_issue_7260`, `test_issue_7566`, `test_issue_type_info_variant_shim` | known since M5.5 (R-72) |
| `test_issue_7188` | a field name form in a struct literal |
| `test_issue_2039` | a `using` conversion to a pointer argument |
| `test_issue_7700` | a type used where the checker expects an expression |

These are the next compatibility work they point to: [KNOWN-LIMITATIONS](../../docs/release/KNOWN-LIMITATIONS.md) lists them.

## 7. Correctness fixes and regression tests

Every fix has a regression test. The corpus grew from 458 to 651 programs:

| Suite | alpha.2 | M7 |
|---|---|---|
| run | 140 | 148 |
| abi | 6 | 6 |
| reject | 146 | 260 |
| unsupported | 20 | 18 |
| runtime | 131 | 201 |
| runtime_package | 3 | 6 |
| package | 12 | 12 |

Seven `unsupported` tests moved to `run` or `runtime` once their feature was implemented. This makes each test stricter: it must now match official's output instead of being refused. No test was weakened or reclassified to improve a count.

**Miscompilations found and fixed in M7:**
1. **Empty string constants had a non-nil data pointer**, since M4. ols freed one at shutdown and aborted. Found by ols; test runtime/167.
2. **`abs` of `-0.0` and negative NaN kept the sign**, since M4. Found by the standard-library work; runtime/193.
3. **Constant `count_ones`/`count_*_zeros` of `u128` constants above `max(i128)` folded to 0**, since M5. Found while checking a maintainability finding; runtime/197.
4. **A named argument for a variadic parameter (`cons(elems = {a, b})`) was taken as one element** instead of the slice itself. Present before M7. Found by ols; runtime/151.
5. **`~` on a boolean was lowered as `!`.** Official applies a bitwise not to the whole byte, so `~true` stays true. Since M5.5. Found while comparing array arithmetic (see the work log; official's constant folding of `~bool(true)` crashes, so constants keep Vili's earlier result).
6. **`soa_zip` with named arguments in another order than the hint's fields** put each column under the wrong field. Found by the final audit; a CLI test.
7. **`string16("...")` conversions and the length of constant `string16` values used UTF-8.** The bytes were read as UTF-16 units, and `len` counted bytes. Present in alpha.2. Found by the final upstream-test sweep (`tests/core/strings`); runtime/199 and reject/m7_string16_const_index.
8. **A `return` inside a nested block left the rest of the procedure with the caller's `context`.** Also, deferred statements ran with the context at the exit, not at the `defer`.
   - Emitting the deferred statements for the early return popped the procedure's own `context` write, so later code used the caller's allocator and logger.
   - Upstream runs each deferred statement with the context of its `defer`.
   - Present in alpha.2. Found by the final upstream-test sweep: `net.resolve` freed temp-allocator memory with the heap allocator, and `tests/core/net` aborted. Test runtime/201.

**Other notable fixes:**
- An internal error on `for e in E` over an empty enum.
- A compile failure on `alloca(0, N)` in native fast mode.
- Missing atomic-alignment diagnostics through `transmute`.
- A 128-bit enum base reported as unsupported instead of invalid.
- Wrong diagnostics found by the fuzzer: untyped kind mismatches, and `append` argument mismatches.
- The interpreter's stack: the unoptimized build overflowed after M7's `exec` additions.
- From the final upstream-test sweep:
  - A struct value assigned to a nested array (`[4][8]Item = Item{..}`) was refused. This was a regression introduced by an earlier M7 change; alpha.2 accepted it. Upstream test `test_issue_const_array_broadcast`; runtime/200.
  - A file tagged `#+private file` did not make its declarations file-private, so two such files could not declare the same name. runtime_package/m7_private_file_tag.
- Backlog items:
  - R-78: surrogate `\u` escapes, and enumerated-array completeness;
  - R-72: issue tests 7430 and 7502 now check.

**Still open:**
- R-72: issue tests 7260 and 7566 (constant compound literals as constant values) and `type_info_variant_shim`.
- R-78: multi-value calls inside array literals.
- Final audit: indexing a constant `#partial` enumerated array at a missing element is accepted.
- Missing diagnostics found by the final sweep. Vili accepts programs that official rejects:
  - access from another package to declarations that are `@(private)` or in a `#+private` file;
  - a call with a deferred procedure inside a ternary expression (`test_issue_5105_5569`);
  - a field written plainly that is also accessed atomically (`test_issue_atomic_access`).

**Structure-aware fuzzing (Addendum 1):**
- `difftest m7fuzz` generates whole programs in the Addendum's priority areas, with official Odin as the oracle.
- It found two diagnostic defects, both fixed. Agreement between Vili's own backends is not counted.
- Final runs:
  - valid programs: 800/800 agree (seed 6);
  - invalid programs: 400/400 agree (seeds 4 and 5).
- These counts cover only the generator's space.

## 8. Compilation performance against alpha.2

Alpha.2 was built from its tag with `git archive` (`m7/results/bench/regress.json`). The workloads are the 12 M6.5 benchmark programs, with medians of 3. Instruction counts are deterministic enough to compare across sessions.

| Metric, M7 against alpha.2 | Range |
|---|---|
| Compiler instructions | 1.006–1.012× |
| Generated-code instructions | 0.999–1.001× |
| `__text` size | 0.998–0.999× |

M7 kept alpha.2's performance on these workloads; the compiler does about 1% more work. Wall-clock times of the generated code were not re-measured (section 13).

## 9. Real-world comparisons against official Odin

These are build wall times measured with hyperfine (1 warm-up, 5 runs; batches above 5% CV re-run, and every batch kept). The build has no debug information, and the machine was on AC power (`m7/results/bench/projects.json`).

| Project | Vili | Official `-o:none` | Official `-o:minimal` |
|---|---|---|---|
| ols | **445 ms** | 1645 ms | 1632 ms |
| odin-http | **184 ms** | 495 ms | 435 ms |

Against official's default `-o:minimal`, Vili's generated code executes **more** instructions on 4 of the 12 workloads:
- RS1: 1.82×;
- aggregates: 1.42×;
- matmul: 1.09×;
- calls: 1.08×.

It executes fewer on the other 8 (0.54–0.97×). Against `-o:none`, RS1 executes 1.32× the instructions, as in alpha.2. M6.5 measured RS1's *wall time* at 0.83× of `-o:none`.

The generated code of the real projects was checked for correctness but not timed: they have no repeatable performance workload.

## 10. Memory consumption

| Build | Vili peak RSS | Official `-o:none` peak RSS |
|---|---|---|
| ols | 134 MiB | 664 MiB |
| odin-http | 56 MiB | 364 MiB |
| M6.5 benchmark programs (12) | 40–63 MiB | 152–309 MiB |

The executables are of comparable size:
- ols: 3.64 MB from Vili, 4.39 MB from official (`-o:none`);
- odin-http: 0.96 MB from Vili, 0.80 MB from official.

## 11. Verification results

All of these were run on the final M7 code, after the audit fixes:

| Check | Result |
|---|---|
| `cargo fmt --check`; clippy `-D warnings` (default, native-only and frontend-only configurations) | clean |
| `cargo test --release --workspace`; unoptimized native-only and frontend-only test builds (as CI runs them) | all pass |
| Differential corpus against official (`difftest corpus`) | **651 / 651** |
| Corpus with home sharing forced everywhere (`VILI_NATIVE_SHARE_HOMES=1`) | 644 / 644 (before the last two tests were added) |
| `difftest gen` (2,100 generated programs) | 2100 / 2100 (re-run after the sweep fixes) |
| `difftest sem` (300) | 300 / 300 (re-run after the sweep fixes) |
| `difftest layout` (300 programs, 27,105 probes) | all agree |
| `difftest abi` (400 against clang) | pass |
| `difftest oir`, `oirmem`, `unwind` | pass |
| Mutation fuzzer (60,000 inputs) | 0 failures |
| `m7fuzz` valid (400, seed 2) and invalid (400, seed 4) | 400 / 400 each (re-run after the sweep fixes) |
| Encoder (28,749 instructions against `llvm-mc` and clang) | 0 differences |
| Standard-library survey; smoke test | 202 ok, 0 wrong rejections; 34 / 34 |
| Project checks (odin-http, markdown-preview, ols) | pass (re-run after the sweep fixes) |
| 375-target upstream sweep | section 6 |

**Fresh-copy run.** `scripts/verify.sh full` was run on a fresh copy of the publishable files, with dependencies from local mirrors. It took 28 minutes, sharing the machine with the audit.
- Every step passed except the native-only and frontend-only test builds. They found the interpreter stack overflow (audit finding 2).
- After the fix, both builds pass in the fresh copy.
- `verify.sh quick` was re-run there after the audit fixes and passed: corpus 646/646, smoke test 34/34. The sweep fixes came later and were verified in the main tree.
- After the sweep fixes, these were re-run in the main tree: fmt, clippy (3 configurations), the tests, the corpus, smoke, survey, the project checks, `m7fuzz`, `sem`, `gen` and the sweep. `layout`, `abi`, `oir`, `oirmem`, `unwind`, the mutation fuzzer and the encoder were not repeated: the later fixes changed only the checker and statement lowering, which those do not exercise in a way the corpus and `gen` do not.

## 12. Final audit findings

The full record is [M7-AUDIT.md](M7-AUDIT.md). The audit was time-boxed to 30 minutes and took about 10. It was internal and AI-assisted, with three reviewer agents and the author's own checks.

| # | Severity | Finding | Status |
|---|---|---|---|
| 1 | Release-blocking (silent miscompile) | `soa_zip` named arguments in another order than the hint's fields | Fixed, tested |
| 2 | Release-blocking (CI) | The interpreter's recursion test overflowed its stack in unoptimized builds | Fixed |
| 3 | Medium (compile failure) | `alloca(0, N)` in native fast mode | Fixed, runtime/198 |
| 4 | Low (missing diagnostic) | Atomic alignment through `transmute` | Fixed, reject test |
| 5 | Low (missing diagnostic) | Constant `#partial` enumerated array indexed at a missing element | Open |
| 6 | Low (gap) | `for &v in` over `#soa` arrays | Open; refused cleanly |
| 7 | Privacy | Paths in raw benchmark data | Fixed; the publishable tree is clean |

The audit examined the riskiest M7 code paths and found no further wrong code. It does not guarantee correctness; its record lists what was not examined.

**After the audit,** the 375-target upstream sweep (section 6) found two more miscompilations (7 and 8), one M7 regression and one wrong rejection (section 7). All four are fixed and tested. None of them was in a code path the audit had examined.

## 13. Remaining limitations

- **Language:**
  - Objective-C;
  - `matrix` types;
  - comprehensive SIMD: 38 `simd_*` intrinsics, and `#simd` parameters of `"c"` procedures;
  - inline assembly;
  - 128-bit bit_sets beyond copies;
  - `#soa` pointers;
  - constant compound literals as constant values;
  - multi-value calls in array literals.
- **Build modes:** static and shared libraries.
- **Projects:** karl2d does not build. markdown-preview's app and odin-http's other examples were not built.
- **Performance:**
  - Generated code is slower than official `-o:minimal` on 4 of 12 workloads.
  - No inlining and no global optimizer.
  - Generated-code wall time was not re-measured in M7.
- **Verification:**
  - Every check has one oracle, the official compiler.
  - The fuzzers cover only their generators' space.
  - Multi-threaded behaviour is tested only lightly.
  - No debug information is generated or verified.
  - [docs/INVARIANTS.md](../../docs/INVARIANTS.md) §9 lists 13 invariants that are assumed and not checked.
- **CI:** the new CI jobs (`differential`, `release`) and the weekly full profile have not run on GitHub, because nothing is pushed.
- **Technical debt:** 16 maintainability findings, and part of a 17th, are recorded as debt ([MAINTAINABILITY-REVIEW.md](MAINTAINABILITY-REVIEW.md)).
- **Official-compiler defects** found in M7 are listed in [KNOWN-LIMITATIONS](../../docs/release/KNOWN-LIMITATIONS.md). Vili does not reproduce them, except where matching is required for identical output.

## 14. Recommendations for the next milestone

1. **`#simd` across the C boundary and the missing `simd_*` intrinsics.** The largest single remaining standard-library blocker (29 directories first stop there).
2. **Objective-C interop.** This unblocks markdown-preview's app, karl2d's platform layer and `vendor:darwin`. It is large; it should be scoped from what those projects call.
3. **`matrix` types,** for karl2d and `core:math/linalg`.
4. **Library build modes,** with verification against official's exported symbols and runtime initialization.
5. **Generated-code quality on map-heavy and aggregate-heavy code** (RS1, aggregates), before broader optimization (M9).
6. **Engineering assurance:**
   - re-verify `oir::opt` output in debug builds;
   - check indirect-call signatures in the verifier;
   - add negative verifier tests for the memory, atomic and `alloca` rules;
   - run the new CI jobs once something is pushed.

## Final assessment

M7 met its primary objective: Vili now builds and runs two unmodified real-world projects, ols and odin-http, with functional checks that match official Odin. A third project passes its whole test suite. Standard-library coverage rose from 74 to 202 of 272 directories, and no directory is wrongly rejected. Compile speed and memory are still several times better than official's, and the generated code matches alpha.2's.

**What this does not mean.** Vili is still an alpha compiler for a subset of Odin:
- 55 standard-library directories and two of the four projects stay out of reach, behind Objective-C, SIMD and `matrix`;
- on 4 of 12 workloads, its generated code is slower than official's default build.

**Correctness evidence:**
- 651 corpus programs;
- random generators and a structure-aware fuzzer, all against official Odin;
- two real projects' test suites;
- a time-limited internal audit.

This evidence is substantial but not proof. The milestone itself found eight miscompilations, seven of them pre-existing since earlier milestones. Two were found only by the last sweep of upstream tests, after the audit. That shows defects remain to be found. No human or independent review of the code has taken place.
