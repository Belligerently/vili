# M5 post-milestone audit (pre-alpha)

Brief §10. Time-boxed to 30 minutes of wall-clock time.

**Timing.** 2026-12-16 15:15:52 EST to 15:25:48 EST, within the 30-minute limit.

**Method.** Four read-only reviewers ran in parallel with my own probes, each with a narrow
scope and a hard stop:
1. backend and miscompile risks;
2. differential semantic probes against official;
3. release readiness;
4. frontend robustness and test quality.

**Verification.** Every finding marked *verified* was reproduced. I re-ran the
critical and high ones myself (A-01, A-02, A-03, A-05 and A-10 were re-run independently).
The repro programs are kept in the scratch directories named below. They are not committed;
M5.5 should turn each one into a regression test.

**Repository.** Nothing was changed during the audit, apart from this file and the backlog.
**No finding was fixed:** none prevents M5's acceptance criteria (brief §10 boundary). This
audit does not claim the project is free of other defects. It found two silent miscompiles
in 30 minutes, so more are likely.

**Severity.** *critical*: silent wrong code or a crash in common use. *high*: a crash or hang
of the compiler, or a release-blocking gap. *medium*, *low*: as usual.

## Findings

### Verified defects: wrong code

**A-01 — `case any` in a type switch binds a garbage value; printing `[]any` segfaults.** Critical.

| | |
|---|---|
| Component | Lowering of type switches on `any` |
| Status | Verified on native and Cranelift; alpha-blocking: **yes** |
| Description | When an `any` holds an `any`, the variable bound in `switch a in x { case any: }` is wrong. The type assertion `x.(any)` is correct. |
| How it reaches users | `core:fmt`'s `_fmt_arg` uses this pattern, so `fmt.println([]any{1})` and printing any `[N]any` crash with SIGSEGV (exit 139). |
| Evidence | `auditC/src/any4.odin`: official prints `any case true 42`, Vili prints `any case false 6159688240`. `auditC/src/any3.odin`: official prints `[1]`, Vili segfaults. |
| Repro | `bash auditC/run.sh any4`; `bash auditC/run.sh any3` |
| Consequence | Silent wrong values; crash on a common print |
| Resolution | Bind the arm's value as the assertion does; add runtime tests for `case any` with both `a` and `&a` forms. |

**A-02 — Partially overlapping aggregate copies are wrong on the native backend.** Critical
(silent, but rare in practice).

| | |
|---|---|
| Component | OIR `MemCopy` contract (`docs/OIR-MEMORY.md:64`, `oir/src/lib.rs:384`), `lower.rs:802-806`, `codegen_native/src/func.rs:1850-1900` |
| Status | Verified; alpha-blocking: **yes** |
| Description | `MemCopy` requires disjoint or identical ranges, but lowering emits it for any aggregate assignment. `p^ = q^` through partly overlapping pointers is valid Odin. The native backend copies forward in 16-byte chunks. The interpreter refuses such a program ("partially overlapping ranges"). |
| Evidence | `auditB/ovl.odin`. Native and native-baseline: `0 0 1 1 3 \| 0 1 1 31`. Official and Cranelift: `0 0 1 2 3 \| 0 1 2 31`. |
| Consequence | Wrong data with no diagnostic |
| Resolution | Use `MemCopy` only when the ranges are provably disjoint; otherwise copy via a temporary or `memmove`. The interpreter should accept overlap. |

**A-07 — Some procedure types print without their results.** Medium.

| | |
|---|---|
| Component | Procedure-type interning or type-info names |
| Status | Name difference verified; whether typeid identity is also affected is **suspected**. Alpha-blocking: no (borderline). |
| Description | `typeid_of(type_of(sq))` and `%T` of `sq :: proc(x: int) -> int` print `proc(int)`; official prints `proc(int) -> int`. It depends on which other procedure types the program contains. |
| Evidence | `auditC/src/pti3.odin` (`run.sh pti3`) |
| Consequence | Wrong reflection and `%T` output; possibly a wrong typeid |
| Resolution | Check how results survive canonicalisation of procedure types with and without parameter names (M5 step 3's change is the likely origin). |

### Verified defects: compiler crashes, hangs and data loss

**A-03 — Stack-overflow abort on a self-instantiating polymorphic record.** High.

| | |
|---|---|
| Component | `check/poly_record.rs` |
| Status | Verified; alpha-blocking: **yes** |
| Evidence | `S :: struct($T: typeid) { next: ^S([1]T) }` with `x: S(int)` (`auditE/p_poly2.odin`). Vili: "thread has overflowed its stack", SIGABRT. Official: "Polymorphic instantiations are nested too deeply: the limit is 100 levels". |
| Resolution | Same limit and diagnostic as upstream |

**A-04 — Hang with growing memory on a self-instantiating polymorphic procedure.** High.

| | |
|---|---|
| Component | `check/poly.rs` |
| Status | Hang verified (timeout at 30 s); unbounded memory growth suspected. Alpha-blocking: **yes** |
| Evidence | `f :: proc(x: $T) { f([1]T{x}) }` and `f :: proc($N: int) -> int { return f(N+1) }` (`auditE/p_poly.odin`, `p_poly3.odin`) |
| Resolution | Instantiation depth and count limits, as upstream |

**A-10 — `vili build -o X` deletes the user's `X.o`; a failed build leaves stale files.** Medium.

| | |
|---|---|
| Component | Driver (`main.rs:248-273`) |
| Status | Verified (reproduced: an existing `out.o` was deleted); alpha-blocking: **yes** (data loss) |
| Description | The intermediate object is always `<exe>.o` next to the output and is removed afterwards. A failed link leaves it behind. A failed compile leaves an older executable at the output path. |
| Resolution | Write a unique temporary object (in `$TMPDIR` or as a temp file in the output directory); remove it on every path; validate the output path first. |

**A-13 — Constant big-integer multiplication is unbounded.** Medium.

| | |
|---|---|
| Component | `bignum.rs:365` |
| Status | Verified; alpha-blocking: no |
| Evidence | Six lines of repeated squaring of `1<<4000` time out after 30 s (`auditE/p_pow.odin`). |
| Resolution | Apply the existing 65,536-bit cap to integer results, with a diagnostic. |

### Verified defects: wrong rejections (error where official accepts; never wrong code)

**A-05 — Commonly used stdlib procedures cannot be built.** High.

| | |
|---|---|
| Component | Checker |
| Status | Verified with `vili build` on user programs; alpha-blocking: **yes** |
| Evidence | `strings.fields_iterator`: two-variable `for r, i in s` over `^string`. `time.components_to_time`: grouped `#any_int year, month, ...: i64` applies only to the first name, so `f(1, u8(2))` fails where official prints 3. Any use of `c.NULL`: `rawptr(uintptr(0))` is not accepted as a constant. |
| Scale | The M5 full-check survey finds wrong rejections in 62 `core:` package directories (M5 report §4.3; `m5/results/realworld/core_package_check.tsv`). |
| Resolution | Fix by frequency of use; re-run the survey as a gate. |

**A-06 — Wrong rejections in ordinary user code.** Medium.

| | |
|---|---|
| Component | Checker |
| Status | Verified (programs in `auditC/src`: `ea1`, `rej1`, `ts1`, `un2`, `dl1`); alpha-blocking: decision 3 in the M5 report |
| Cases | Iteration over enumerated arrays; untyped constant cast to a union (`U("u")`, `Maybe(int)(3)`); `len`, `min` and `max` of an enum type; `max(1.5, -2)`; `#any_int` arguments; `p.(B)` with `p: ^Union` and `&w.(B)`; array swizzle fields `.xyz`; dynamic map and array literals under `#+feature dynamic-literals` |
| Resolution | Implement, or at least label `[unsupported]`. Wrong categories mislead users into thinking their program is invalid. |

**A-15 — The parser rejects 118 of 3,347 upstream files.** Medium.

| | |
|---|---|
| Component | Parser |
| Status | Verified (`m5/results/parser/upstream_tree.txt`); alpha-blocking: **yes for `#subtype` and foreign-import lists** |
| Description | Foreign-import identifier lists (36 files, including `vendor:box2d`), `#subtype` (in `core:sync/chan`, which `core:testing` needs), `asm`, results with inferred types |
| Resolution | Parse all of them; refuse in the checker with `[unsupported]` where needed. |

### Verified defects: release readiness

**A-08 — README contradicts the project's state.** High.

| | |
|---|---|
| Component | README.md |
| Status | Verified; alpha-blocking: **yes** |
| Description | It says Vili cannot build `import`, maps, `any`, polymorphism or `core:`, and that the runtime is "planned for M4". |
| Resolution | Rewrite Status from the M4 and M5 reports, with qualified numbers. |

**A-09 — The library root is baked in at build time and undocumented.** High.

| | |
|---|---|
| Component | `loader.rs:58-64` |
| Status | Verified; alpha-blocking: **yes** |
| Description | Without `ODIN_ROOT`, Vili uses `CARGO_MANIFEST_DIR/../../third_party/odin`. An installed or moved binary cannot find `base:` or `core:`. The error names neither the root nor the fix. |
| Resolution | Document `ODIN_ROOT` and the pinned Odin release; give a clear error; drop the build-tree default for release builds. |

**A-11 — Provenance is incomplete for M4/M5.** Medium.

| | |
|---|---|
| Component | `docs/PROVENANCE.md` |
| Status | Verified; alpha-blocking: **yes** (licensing) |
| Description | No rows for M4/M5 code ported from upstream (e.g. `poly_record.rs`, `numconv.rs`, `bignum.rs` rationals). No NOTICE file. |
| Dependencies | Clean: no copyleft crates; Cranelift is Apache-2.0 WITH LLVM-exception. |
| Resolution | Add the rows and a NOTICE with the zlib attribution before the licence decision. |

**A-22 — Absolute home paths are in 1,126 tracked files and in the release binary.** Low.

| | |
|---|---|
| Component | Repository and build |
| Status | Verified; alpha-blocking: **yes for publication** (privacy) |
| Resolution | Relativize or scrub raw results before any public push; `--remap-path-prefix` for release builds. |

**A-20 — CLI text is stale and argument errors are vague.** Low.

| | |
|---|---|
| Status | Verified; alpha-blocking: no (cheap to fix) |
| Description | `--help` says "(M4, in progress)". `--version` says "Odin subset mode". Unknown flags print only the usage. `import "core:fmt"` without `--runtime` fails inside `core_builtin.odin` instead of at the import. There is no `-no-entry-point` for `vili check` of a library package. |

**A-21 — CI does not exercise runtime mode; the toolchain is not pinned.** Low.

| | |
|---|---|
| Status | Verified; alpha-blocking: recommended yes for the runtime smoke test |
| Description | `ci.yml` is manual-trigger only (as required) and runs only subset mode. There is no `rust-toolchain.toml`. |

**A-24 — The M5 evidence and report are not in git.** Low. Verified. Decision 2 in the M5
report.

### Architectural weaknesses and testing gaps

**A-17 — The differential corpus under-samples real library code.** Medium.

| | |
|---|---|
| Status | Verified evidence; further defects suspected. Alpha-blocking: **yes** (as a coverage gate) |
| Evidence | Five silent or crashing wrong-code defects (MC-1, MC-6, MC-7, A-01, A-02) were found by stdlib programs or probes, not by the corpus. |
| Resolution | A test runner so upstream `tests/core` (85 directories) can be run differentially; more stdlib-based programs; seeded generators for `any`, unions and aliasing copies. |

**A-16 — Fuzzing finds crashes only; the oracles share the same lowering.** Medium.

| | |
|---|---|
| Component | `difftest` (`fuzz.rs`, `main.rs:219-239`, `309-333`) |
| Status | Verified by reading the code; alpha-blocking: no |
| Description | The fuzzer mutates the corpus at random with no coverage feedback and no output oracle. The interpreter and every backend share `vili::lower`, so lowering bugs are visible only against official. Reject tests check only the first diagnostic's position and Vili's own category. stderr is not compared in `compare_three`. |
| Resolution | Coverage guidance (stable Rust only, e.g. an in-tree edge counter); an output oracle; a stderr comparison. |

**A-12 — No branch relaxation.** Medium.

| | |
|---|---|
| Component | `codegen_native` fixups |
| Status | Verified; alpha-blocking: no |
| Description | Functions over about 1 MiB of code fail with an explicit encoding error (`auditB/huge.odin`). |
| Resolution | Invert and branch-around relaxation. |

**A-23 — No stack probing for frames over the guard page.** Low.

| | |
|---|---|
| Status | Matches official (verified); possible memory corruption on overflow suspected. Alpha-blocking: no |

**A-27 — Library code is checked on demand.** Medium.

| | |
|---|---|
| Status | Verified; known and documented (`ON-DEMAND-CHECKING.md`). Alpha-blocking: decision 4 |
| Description | Errors in unreached library code are not reported. This is why A-05-class rejections went unnoticed until the M5 survey. |

### Performance

**A-18 — Bounds checks in runtime mode always call the runtime.** Medium.

| | |
|---|---|
| Status | Verified; alpha-blocking: no |
| Description | `runtime.bounds_check_error_with_context` is called unconditionally, with spilled arguments. RA1 runs 5× slower than subset mode and 3.5× slower than official `-o:none`. |
| Resolution | Inline the compare, and call only on failure. |

**A-19 — Parsing dominates Vili's compile work.** Low.

| | |
|---|---|
| Status | Verified (battery, single run); alpha-blocking: no |
| Description | Parsing is 59% of instructions for a `core:fmt` hello: 34 ms, against 12 ms for official's parallel parse. |
| Resolution | Profile the lexer and parser; parse files in parallel. |

**A-26 — No AC-powered M5 timings.** Low.

| | |
|---|---|
| Status | Verified; alpha-blocking: **yes for any published timing** |

**A-25 — `ulimit -v` has no effect on macOS.** Low.

| | |
|---|---|
| Status | Verified; alpha-blocking: no |
| Description | The memory caps used in audit and benchmark scripts are not enforced. |
| Resolution | An RSS watchdog. |

### Unresolved questions

**Q-1.** How does official `-o:none` produce `main::matmul` with no bounds-check calls
(M5 report §8.3)?

**Q-2.** Does A-07 also change typeid values, or only names?

**Q-3.** Suspected and not verified:
- a UTF-8 BOM at the start of a file is rejected;
- `0x1p…` is reported as an invalid integer literal (official may also reject it).

## Areas examined

- **Native backend:** encoder ranges; frames; relocations; register allocation around
  calls; the copy and zero contract; ABI against clang. 14 differential programs.
- **Semantics:** about 41 differential programs, covering `fmt` verbs, 3,000 random floats,
  20,000 integer division and shift cases, 128-bit arithmetic, unions, `#shared_nil`,
  `or_*`, `defer`, procedure groups, polymorphism, maps, dynamic arrays, `bit_set`,
  enumerated arrays, the C ABI, allocators and panics.
- **Frontend robustness:** about 40 malformed or extreme inputs.
- **Test harness:** difftest oracles and the fuzzer.
- **Release readiness:** README, ROADMAP, CLI, provenance and dependencies, CI, git
  hygiene, binary linkage.
- **Other:** build constants; stdlib procedures reached by user programs; module sizes and
  `unsafe` (confined to the documented `sys.rs`; `codegen_native` forbids it).

## Areas not examined (or only partly)

- **Compiler internals:** the OIR verifier in depth; `lower/unions.rs`, `wide.rs` and
  `numconv.rs` line by line; Mach-O layout details.
- **Libraries:** `core:time`, `core:os` beyond p06, `encoding/json`, `container`,
  `math/big`; multi-package projects beyond the corpus.
- **Configuration and resources:** `#config` / `-define` (absent); import cycles and the
  loader; deep run-time recursion and stack size.
- **Performance and tooling:** memory regressions beyond peak RSS; incremental-compilation
  obstacles (design-level only, no new evidence).
- **Documentation and reproducibility:** a number-by-number check of reports against raw
  data; SECURITY/CONTRIBUTING documents; reproducibility of benchmarks across machines.

## Timing

- Audit start: 2026-12-16 15:15:52 EST
- Audit end: 2026-12-16 15:25:48 EST (about 10 minutes, within the 30-minute limit; the four reviewers ran in parallel from 15:16 to about 15:24)
