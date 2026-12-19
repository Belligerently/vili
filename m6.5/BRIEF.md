# M6.5 brief (saved verbatim as received on 2026-12-19)

# Vili — M6.5: Performance Refinement, Stabilization and Alpha 2

M6 is accepted. Before beginning M7, undertake M6.5, a focused milestone dedicated to further improving compiler performance, refining the native backend, resolving outstanding small issues and publishing v0.1.0-alpha.2.

The objective is to make Vili faster without sacrificing the improvements achieved during M6.

I authorize you to commit the completed M6 and M6.5 work, push to GitHub and publish v0.1.0-alpha.2 once verification is complete.

## 1. Review and establish a baseline

Read the M6 report, final audit, performance data, architecture documentation and outstanding backlog.

Establish a recoverable baseline of the completed M6 implementation.

Retain three comparison points:

- v0.1.0-alpha.1.
- Final M6 implementation.
- Final M6.5 implementation.

Use the pinned official Odin compiler and Apple Clang configurations from M6.

Continue using my MacBook Air M2 with 8 GB of RAM as the primary development and benchmarking machine.

## 2. Improve compiler compilation speed

Compilation latency is the primary performance objective of M6.5.

M6 significantly improved generated code, but increased compilation instructions by approximately 4–11%, with additional overhead in the native code generation phase.

Profile the compiler and identify where this additional work occurs.

Investigate:

- Repeated traversals of OIR instructions.
- Unnecessary cloning of functions.
- Temporary allocations in the OIR optimizer.
- Repeated construction of analysis tables.
- Redundant definite-assignment and liveness analysis.
- Inefficient escape analysis.
- Excessive hash-table operations.
- Memory allocation and deallocation overhead.
- Repeated computations during instruction selection.
- Unnecessary copying of compiler data.
- Mach-O object generation overhead.

Where beneficial, consider:

- Reusing temporary buffers and analysis storage.
- Combining compatible analysis passes.
- Faster representations for dense identifiers.
- Avoiding optimization passes on functions that cannot benefit.
- Improving data locality.
- Reducing unnecessary allocations.
- More efficient native instruction emission.
- Faster handling of common compiler operations.

Profile first. Do not introduce complexity simply because an optimization sounds promising.

Preserve the semantics and runtime improvements introduced in M6.

## 3. Improve frontend performance where practical

Investigate remaining compilation bottlenecks outside the native backend.

Consider targeted improvements to:

- Lexing.
- Parsing.
- Package discovery.
- Symbol lookup.
- Type information access.
- Semantic checking.
- OIR lowering.
- Source-file access.
- Memory allocation.

Only implement improvements supported by profiling and engineering evidence.

Do not begin incremental compilation, persistent caching, parallel compilation or a substantial frontend redesign. These belong to later milestones.

## 4. Refine generated machine code

Continue improving the existing native backend through focused, inexpensive optimizations.

### Matrix multiplication

Investigate the remaining matrix multiplication performance gap.

M6 generated code took approximately 1.83 times as long as official Odin `-o:none` on this workload.

Profile the hot loop and investigate:

- Unnecessary stack loads and stores.
- Index and base-address handling.
- Values carried through bounds-check blocks.
- Redundant register moves.
- Repeated address calculations.
- Opportunities for inexpensive cross-block copy propagation.

Implement bounded improvements where they provide meaningful benefits.

Do not introduce a full global optimization pipeline or compromise bounds-check correctness.

### Register allocation and stack usage

Investigate practical improvements to:

- Register move elimination.
- Register coalescing.
- Local register assignment.
- Spill and reload elimination.
- Stack-slot reuse where lifetimes can be established safely.
- Remaining aggregate temporaries.

Prefer small, measurable changes over a major register allocator replacement.

### Additional local optimizations

Explore inexpensive opportunities for:

- Addressing-mode folding.
- Redundant instruction removal.
- Constant propagation.
- Efficient instruction selection.
- Improved function prologues and epilogues.

Retain changes only when they provide demonstrated benefits and pass correctness verification.

## 5. Resolve the remaining small issues

Address the outstanding issues from M6:

- Implement `#no_bounds_check` correctly if feasible within this milestone. Otherwise, explicitly diagnose unsupported behavior instead of silently ignoring it.
- Add regression tests for bounds-check behavior.
- Resolve the three remaining minor audit findings.
- Add a regression test for the debug-build address-folding overflow.
- Correct the performance reporting inconsistency concerning the increase from 10.5 ms to 17.4 ms in code generation time.
- Correct inaccurate or outdated documentation.

Do not disable safety checks merely to improve benchmark results.

## 6. Expand performance benchmarks

Continue the existing comparisons against:

- Vili alpha.1.
- Vili M6.
- Vili M6.5.
- Vili native-baseline.
- Cranelift.
- Official Odin `-o:none`.
- Official Odin `-o:minimal`.
- Apple Clang `-O0`.
- Apple Clang `-O1`.
- Apple Clang `-O2`, where relevant.

### Large-program wall-clock measurements

M6 established very promising instruction-count results for larger generated programs, but did not measure their wall-clock compilation times.

Address this gap.

Measure the existing generated programs of approximately:

- 6,500 lines.
- 26,000 lines.
- 104,000 lines.

Where practical and within available memory, add a larger workload to investigate scaling.

Record:

- End-to-end compilation time.
- Compiler time excluding linking, where measurable.
- Instructions retired.
- Peak RSS.
- Generated executable size.
- Runtime performance where meaningful.
- Compiler phase timings.

Use equivalent, verified C and Odin workloads.

Do not extrapolate pathological Clang optimization results to normal C programs.

### Benchmark methodology

Use the established benchmark harnesses and preserve reproducibility.

Prefer AC power for wall-clock measurements.

If AC power is unavailable, request approval for battery measurements and record the deviation.

Distinguish statistically meaningful improvements from ordinary measurement noise.

Keep compilation performance separate from generated executable performance.

## 7. Performance objectives

Treat these as aspirational engineering targets, not artificial release gates.

Primary objectives:

- Recover a meaningful portion of the compilation overhead introduced in M6.
- Improve OIR optimization and native code generation throughput.
- Preserve or improve generated executable performance.
- Maintain Vili's low compiler memory consumption.

Secondary objectives:

- Improve matrix multiplication runtime performance toward official Odin `-o:none`.
- Reduce unnecessary register moves and stack traffic.
- Improve compilation scaling on larger programs.
- Establish a credible wall-clock comparison against Apple Clang on larger workloads.

An especially successful result would be restoring alpha.1 compilation latency while retaining M6's generated-code improvements.

Do not sacrifice correctness, maintainability or useful functionality to achieve a numerical target.

Report unsuccessful optimization experiments as well as successful ones.

## 8. Scope boundaries

M6.5 is a refinement milestone, not a replacement for future milestones.

Do not begin:

- M7's broad Odin language compatibility work.
- Incremental or parallel compilation.
- A full global optimizing compiler.
- Additional target architectures.
- A custom linker.
- Major architectural rewrites.

Continue using Vili's independent Rust-based native ARM64 backend.

Keep Cranelift as an optional development and differential-testing backend.

Do not introduce LLVM as a native backend dependency.

## 9. Correctness verification

Add regression tests for all meaningful changes.

Pay particular attention to:

- Aliasing.
- Bounds checks.
- Aggregate copies.
- Register lifetimes.
- Stack-slot reuse.
- Calls and ABI behavior.
- Constant propagation.
- Cross-block transformations, if introduced.
- Optimization-related silent miscompilations.

Use the existing differential-testing infrastructure:

- Official Odin.
- Native-baseline.
- Cranelift.
- OIR interpreter, where applicable.

Run targeted tests during implementation and the complete verification suite once the final candidate is ready.

Do not weaken existing tests.

## 10. Final audit — maximum 30 minutes

Conduct a focused but comprehensive final audit, including writing its findings, within a maximum of 30 minutes of wall-clock time.

Prioritize:

- Optimization correctness.
- Silent miscompilations.
- Register and stack lifetime handling.
- Bounds-check semantics.
- Compiler crashes and hangs.
- Performance regressions.
- Benchmark fairness.
- Release packaging.
- Repository privacy.
- Documentation accuracy.

Parallel read-only reviewers may be used where beneficial.

Record findings, areas examined, areas not examined and actual elapsed time.

Fix confirmed release-blocking issues and reverify affected areas.

## 11. Documentation and final report

Update relevant documentation, including:

- README.
- Changelog.
- Roadmap.
- Native backend documentation.
- Known limitations.
- Benchmark methodology and results.
- Alpha release notes.

Produce an M6.5 report containing:

- Baseline profiling findings.
- Implemented performance improvements.
- Before-and-after compilation measurements.
- Generated-code performance changes.
- Large-program comparisons against official Odin and Apple Clang.
- Memory consumption and scaling results.
- Correctness fixes.
- Verification results.
- Final audit findings.
- Remaining limitations.
- Recommendations for future milestones.

Store reproducible scripts, measurements and reports under the appropriate M6.5 directory.

Preserve historical benchmark evidence and sanitize publication copies of private machine paths.

Avoid unsupported claims of general performance superiority.

## 12. Commit and release alpha.2

Once M6.5 is complete and the final candidate passes verification:

- Update version metadata to `0.1.0-alpha.2`.
- Commit all completed M6 and M6.5 work.
- Exclude private evidence, generated artifacts and temporary files.
- Push to the existing GitHub repository.
- Verify GitHub Actions.
- Build the release archive from the final committed revision.
- Preserve Apache 2.0 and third-party licensing notices.
- Generate SHA-256 checksums.
- Verify clean-directory installation.
- Create the `v0.1.0-alpha.2` Git tag.
- Publish the GitHub release as a pre-release.
- Upload the release archive and checksums.
- Verify the published assets.

Do not publish if any known release-blocking correctness, privacy or licensing problem remains.

Conclude with the release URL, final performance assessment and remaining limitations.

Stop after completing M6.5 and publishing alpha.2.

Do not begin M7 until I provide its instructions.
