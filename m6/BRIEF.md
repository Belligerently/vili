# M6 brief (saved verbatim as received on 2026-12-17)

# M6 — Native Backend Optimization and Comparative Performance

M5.5 and its final hardening pass are accepted. Begin M6 of Vili, our independent Odin compiler written in Rust.

## 1. Objective

M6 focuses on improving the quality of machine code produced by Vili's original ARM64 backend without sacrificing its compilation speed or low memory consumption.

Vili's long-term objective is to become a practical, fast alternative to the official Odin compiler.

We are not merely trying to generate machine code quickly. We also want the generated programs to execute efficiently.

Continue targeting Apple Silicon macOS, using my MacBook Air M2 with 8 GB of RAM as the primary development and benchmarking machine.

Read the existing roadmap, architecture documents, M5.5 complete report, final audit and outstanding backlog before beginning.

Verify the current Git state and establish a recoverable baseline before making changes.

## 2. Existing performance baseline

The M5.5 reports established the following preliminary results:

- Vili compiled the tested small Odin programs approximately 2.4–2.6× faster than official Odin `-o:none`.
- Vili consumed approximately 86% less peak compilation memory.
- Native code generation was approximately 10× faster than Vili's Cranelift backend.
- Generated machine code was 25–71% larger than official Odin's unoptimized code.
- Generated programs executed 1.05–1.63× slower than official Odin `-o:none`.

Known causes of inefficient generated code include:

- Missing aggregate copy elision.
- Insufficient stack-slot reuse.
- Excessive stack-frame sizes.
- Register spills and reloads.
- Redundant memory operations.

Treat the historical results as context, not assumptions. Establish a fresh M6 baseline from the current source revision.

## 3. Profile before optimizing

Investigate where the native backend loses execution performance.

Measure and examine:

- Generated instruction counts.
- Stack-frame sizes.
- Spill and reload frequency.
- Aggregate copies and their sizes.
- Register allocation behavior.
- Redundant loads, stores and moves.
- Function prologues and epilogues.
- Branch generation.
- Machine code size.
- Compilation time per backend phase.
- Peak compiler memory consumption.

Use the existing runtime benchmarks, especially `RS1_sort_map`, where Vili previously took approximately 1.63× as long as official Odin `-o:none`.

Identify the largest opportunities based on measurements instead of implementing speculative optimizations.

## 4. Improve the native backend

Prioritize the following areas. Their exact implementation and order should be guided by profiling.

### 4.1 Aggregate copy elimination

Reduce unnecessary copies of structs, arrays, unions and other aggregate values.

Investigate:

- Direct construction into destination storage.
- Eliminating redundant temporary aggregates.
- Destination-aware lowering.
- Avoiding unnecessary copies across procedure boundaries.
- More efficient aggregate movement.

Preserve Odin semantics, aliasing behavior and the overlapping-copy fixes introduced in M5.5.

### 4.2 Stack-slot reuse

Reuse stack storage where value lifetimes permit it.

Reduce:

- Unnecessarily large stack frames.
- Duplicate temporary storage.
- Stack slots reserved for non-overlapping lifetimes.
- Unnecessary stack memory accesses.

Preserve alignment, address-taken values, ABI requirements and observable behavior.

### 4.3 Register allocation

Improve the existing native register allocator where profiling identifies worthwhile opportunities.

Consider:

- Better register utilization.
- Spill placement.
- Spill-slot reuse.
- Redundant move elimination.
- Handling values across function calls.
- Avoiding unnecessary reloads.

Do not replace the register allocator entirely unless there is compelling evidence that incremental improvements are insufficient.

Keep `native-baseline` available as a correctness and performance reference.

### 4.4 Local machine-code optimization

Investigate inexpensive improvements such as:

- Redundant instruction elimination.
- Immediate-value folding.
- Addressing-mode improvements.
- Load/store pairing where appropriate.
- Unnecessary branch elimination.
- More efficient function entry and exit sequences.
- Better instruction selection for common operations.

Focus on inexpensive local optimizations that preserve Vili's fast development-build philosophy.

Do not introduce a heavyweight optimizing compiler pipeline. Full optimized release builds remain a later milestone.

### 4.5 Backend robustness

Review relevant outstanding M5.5 findings, particularly:

- Large stack frames and stack probing requirements.
- Heavy register pressure.
- Large outgoing argument areas.
- Long-branch handling and architectural branch limits.
- Large offsets and immediates.
- ABI edge cases.
- Native backend unwind behavior.

Fix confirmed correctness or robustness issues within M6's scope and add regression tests.

## 5. C compiler comparison

Introduce Apple Clang as an additional comparative baseline.

The objective is to understand how Vili compares with a mature C compiler in compilation latency, memory consumption, generated code quality and execution performance.

Use the installed Apple Clang toolchain. Record its exact version and configuration.

If other suitable native ARM64 C compilers are already installed, optionally include them. Do not install additional toolchains or introduce dependencies without approval.

### 5.1 Compiler configurations

Compare:

- Vili native backend.
- Vili native-baseline backend.
- Vili Cranelift backend.
- Official Odin `-o:none`.
- Official Odin `-o:minimal`.
- Apple Clang `-O0`.
- Apple Clang `-O1`.

Optionally measure Apple Clang `-O2` as a higher-optimization reference, but keep it separate from fast-build comparisons.

Cranelift is an internal backend reference, not a separate independent Odin compiler.

### 5.2 Equivalent workloads

Create paired C and Odin implementations of equivalent programs.

Include representative workloads such as:

- Integer arithmetic.
- Floating-point arithmetic.
- Loops and control flow.
- Function calls.
- Struct operations.
- Array operations.
- Sorting.
- Matrix multiplication.
- Pointer manipulation.
- Aggregate-heavy functions.
- Larger generated programs.

Where possible, use identical algorithms, data types, data layouts, input data and observable results.

Include both minimal programs and realistically sized programs.

Avoid comparing an Odin program that imports a substantial standard-library dependency graph with an effectively empty C program and presenting the result as an equivalent compiler comparison.

Separate minimal-language benchmarks, equivalent algorithm benchmarks and standard-library workloads.

Account for differences in bounds checking, integer semantics, runtime initialization and library dependencies. Where safe and useful, measure both native safety behavior and explicitly matched checking behavior.

Verify each equivalent workload produces the same expected result before using it for performance measurements.

### 5.3 Metrics

For each applicable workload, measure:

**Compilation:**

- End-to-end build time.
- Compilation time excluding linking, where measurable.
- Instructions retired.
- Peak RSS.
- Scaling with source size.

**Generated programs:**

- Execution time.
- Instructions retired.
- Executable size.
- Machine code section size.

Keep compile-time performance and generated-program performance separate.

Where available, use compiler phase timings to distinguish frontend, backend and linking costs.

### 5.4 Fairness

- Use the same host architecture and comparable target settings.
- Disable debug information and LTO for the primary comparison.
- Use equivalent optimization configurations where practical, while acknowledging that they do not guarantee equal compiler work.
- Prevent accidental dead-code elimination from invalidating runtime benchmarks.
- Avoid letting process startup dominate execution benchmarks.
- Use repeated measurements, warmups and appropriate cooldowns.
- Prefer AC power for wall-clock measurements. If this is unavailable, document the conditions and request approval for any methodological deviation.

Do not claim Vili is faster than C compilers or LLVM generally based on a small collection of benchmarks.

Present these results as specific, reproducible comparisons.

## 6. Performance goals

Treat these as engineering targets, not reasons to compromise correctness.

| Metric | M6 target |
|---|---|
| Generated code execution time | Ideally no more than 1.25× official Odin `-o:none` across the existing runtime workloads |
| Aggregate-heavy workloads | Material improvement over the M5.5 baseline |
| Machine code size | Meaningful reduction where current output is unnecessarily large |
| Native compilation time | Preserve most existing compilation speed |
| Peak memory consumption | Avoid material regressions |
| Correctness | No known silent miscompilations or newly introduced regressions |

A small compilation-time cost may be justified if it produces a substantial execution-time or memory improvement. Explain the trade-off with measurements.

If a target proves unrealistic within this milestone, report why rather than manipulating the benchmarks.

## 7. Implementation boundaries

Continue using Vili's original Rust-based native ARM64 backend.

- Do not introduce LLVM as a native backend dependency.
- Keep Cranelift as an optional development and differential-testing backend.
- Maintain Apple Silicon macOS as the primary supported platform.
- Do not begin incremental compilation or broad frontend compatibility work.
- Do not introduce unrelated language features.
- Do not begin a full global optimizer.
- Do not rewrite major architectural components unnecessarily.
- Do not introduce dependencies without justification.

Small supporting frontend or OIR changes are acceptable when needed to improve native code generation.

## 8. Verification

Add regression tests for every identified correctness issue and significant optimization.

Test the optimized native backend against:

- The official Odin compiler.
- Vili's native-baseline backend.
- Cranelift.
- The OIR interpreter, wherever applicable.

Pay particular attention to:

- Aliasing and overlapping copies.
- Aggregate layout.
- ABI compliance.
- Address-taken variables.
- Register pressure.
- Large stack frames.
- Integer and floating-point edge cases.
- Runtime and standard-library behavior.

Use targeted verification during implementation.

Run the existing complete verification suite once the final M6 candidate is ready. Re-run affected tests after subsequent fixes.

Preserve all existing passing tests.

## 9. Final audit — maximum 30 minutes

Conduct a focused but comprehensive audit after implementation and regression verification.

The audit, including writing its findings, must not exceed 30 minutes of wall-clock time.

Prioritize:

- Silent miscompilations caused by optimization.
- Register allocation and lifetime correctness.
- Stack-slot reuse.
- Aggregate aliasing.
- ABI violations.
- Unsafe memory operations.
- Compiler crashes and hangs.
- Benchmark fairness.
- Performance regressions.
- New assumptions introduced into OIR or the native backend.

Parallel read-only reviewers may be used where beneficial.

Record findings, coverage, limitations and actual elapsed time.

Fix release-blocking correctness issues discovered by the audit and reverify the affected areas.

## 10. Deliverables

Produce an M6 report containing:

1. Baseline measurements.
2. Profiling findings.
3. Implemented backend improvements.
4. Correctness fixes and new regression tests.
5. Before-and-after compilation performance.
6. Before-and-after generated-code performance.
7. Stack-frame and machine code size improvements.
8. Comparison against official Odin, Cranelift and Apple Clang.
9. Benchmark methodology and reproducible raw results.
10. Verification results.
11. Final audit findings.
12. Remaining backend limitations.
13. Recommended priorities for the next milestone.

Place reproducible benchmark scripts, workloads and reports under an appropriate `m6/` directory, following existing repository conventions.

Update relevant architecture and native backend documentation.

Conclude with an honest assessment of whether M6 achieved its objectives.

Stop at the end of M6. Do not begin M7, push changes, publish a release or create a release tag without my approval.

Prioritize meaningful engineering progress, correctness and measurable performance improvements over excessive process or documentation.
