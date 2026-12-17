# Open issues from M0–M4 documents (extracted 2026-12-16 for the M5.5 consolidated backlog)

Each line: source | title | category | detail. Resolutions are recorded in `RELEASE-BACKLOG.md`.

## Defects / deviations
- E-01 m4/report/M4-report.md:517 | Library code checked on demand | defect | unreached library errors not reported (B-20)
- E-02 m4/report/M4-report.md:521 | Unreachable user procedures compiled and kept | defect | upstream drops them
- E-03 m4/report/M4-report.md:524 | `card` built-in in subset mode | defect | 13 -export-semantics mismatches
- E-04 m4/report/M4-report.md:283 | -export-semantics type differences | defect | enum members in own body; generic params as first instance
- E-05 docs/M3B-PROGRESS.md:262 | bit_set ranges wider than i64 refused | defect | upstream accepts via overflow
- E-06 docs/M1-PROGRESS.md:79 | One diagnostic per run | defect | official reports up to 36
- E-07 docs/M1-SUBSET.md:126 | Vili-only nesting limits | defect | >1000 nested statements / expression height >4000 refused
- E-08 m4/report/M4-report.md:531 | Maps lowered as -dynamic-map-calls | defect | runtime calls; same results; cost not measured
## Missing features
- E-09 M4:475 | matrices, complex/quaternion arithmetic, #soa, bit_field
- E-10 M4:481 | f16 arithmetic
- E-11 M4:484 | 128-bit leftovers: i128->f32/f16, endian 128 arithmetic, min/max/clamp, enum backing
- E-12 M4:493 | struct/array/cstring map keys; maps in subset mode
- E-13 M4:496 | arithmetic on arrays and #simd
- E-14 M4:497 | len/cap of enum types and #simd; len of cstring
- E-15 M4:504 | -define (B-12)
- E-16 M4:505 | Objective-C, asm, #load
- E-17 NATIVE-BACKEND.md:239 | atomics and SIMD intrinsics
- E-18 M1-PROGRESS.md:77 | no DWARF
- E-19 NATIVE-BACKEND.md:234 | no branch relaxation (B-25)
- E-20 NATIVE-BACKEND.md:235 | frames >= 16 MiB rejected; no stack probing (B-26)
- E-21 M3-report.md:759 | macOS arm64 only
- E-22 INCREMENTAL-READINESS.md:87 | incremental compilation (M7)
- E-23 NATIVE-BACKEND.md:225 | module-local relocation indices
- E-24 M4-PROGRESS.md:372 | spans not stored per file (M7)
- E-25 M3-report.md:821 | string-literal symbols named by order (M7)
## Performance
- E-26 M4:578 | frontend +16% over M3A
- E-27 M3A:331 | lowering allocation +6%
- E-28 M3A:333 | locals beyond 10 register homes in stack slots
- E-29 M3A:335 | no reloads after eviction
- E-30 M3A-PROGRESS:350 | eviction only in Fast mode
- E-31 M3:822 | baseline mode emits 2.6x code
- E-32 M3:892 | native aggregate code quality (B-24)
- E-33 M3:867 | native 6-39% slower than Cranelift on aggregates
- E-34 NATIVE-BACKEND.md:237 | no scheduling / cross-block forwarding; leaf frames
- E-35 M0:269 | debug-tier runtime goal <= 1.25x -o:none
- E-36 M0:327 | cache checked core packages
- E-37 M0:334 | own linker / optimized-build parallelism
- E-38 M2-PROGRESS:74 | Cranelift slow on deep nesting (test backend)
## Test gaps
- E-39 M1:188 | live lldb never checked (Developer Mode off)
- E-40 M2:576 | no coverage-guided fuzzing (B-17)
- E-41 M2:542 | rarely hit native paths: frames > 4 KiB, large immediates, near branch limit
- E-42 M2:548 | no DWARF CFI
- E-43 M2:560 | Cranelift emits no unwind info
- E-44 M4:322 | Cranelift not a fully independent oracle
- E-45 M4:325 | interpreter cannot run runtime programs
- E-46 OIR-MEMORY.md:106 | address-dependent output not comparable
- E-47 OIR-MEMORY.md:136 | verifier does not check access ranges
- E-48 M2:578 | executable stack depth / heap not measured
- E-49 M2:561 | noisy short benchmark cells
- E-50 M2:641 | 10x vs LLVM / 3x end-to-end targets not measured as defined
- E-51 M0:290 | M0 baseline gaps (cold cache, W7c, W5 check, vendor, fan-cooled)
- E-52 DEVIATIONS.md:11 | weak runtime baseline
- E-53 DEVIATIONS.md:19 | throttling on fanless Mac
- E-54 M3:890 | extend difftest sem with each feature
## Documentation
- E-55 ABI.md:73 | stale "not supported yet" list
- E-56 NATIVE-BACKEND.md:238 | stale scope notes
- E-57 PROVENANCE.md:3 | provenance incomplete (B-09)
## Decisions / questions
- E-58 licence (D5) | decision
- E-59 F1/F2 upstream submission | decision (B-31)
- E-60 2 GiB type limit | decision
- E-61 recursive-type divergence `T :: []T` | decision/status unclear
- E-62 per-package objects vs per-function sections | decision (M7)
- E-63 block-parameter SSA or mem2reg | decision (M9)
- E-64 when to retire Cranelift | decision (M6)
- E-65 nightly Rust for cargo-fuzz | decision (never approved)
- E-66 LLVM 22 vs bundled 20.1.8 | question
- E-67 observed-behaviour semantics (float->int, division traps) | question
