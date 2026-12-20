<!-- M7 brief, as given on 2026-12-19. The text received ends mid-sentence in section 16
     ("Which real projects now compile and ope"); the rest of section 16 was not received. -->

M7 — Real-World Odin Compatibility

M6.5 is accepted, and v0.1.0-alpha.2 has been released.

Begin M7 of Vili, our independent, Apache-2.0-licensed Odin compiler written in Rust, featuring an original native ARM64 backend.

M7 is a major compatibility milestone. Its objective is to transform Vili from a fast compiler supporting a substantial subset of Odin into a compiler that developers can begin using with existing Odin projects.

Prioritize practical compatibility, correctness and developer usability over further speculative performance optimization.

Continue targeting Apple Silicon macOS, using my MacBook Air M2 with 8 GB of RAM as the primary development and benchmarking machine.

1. Review and establish the baseline

Before implementing changes:

- Read the roadmap, architecture documentation, M5.5 complete report, M6 report, M6.5 report and outstanding backlog.
- Review the existing compatibility matrix and known limitations.
- Review public issues and relevant feedback submitted to Vili's GitHub repository, if available.
- Verify the current Git state.
- Establish a recoverable baseline from "v0.1.0-alpha.2".

Continue using the existing pinned official Odin compiler and standard library as the compatibility reference.

Do not upgrade the upstream Odin version during M7 without a compelling reason and my approval. Maintaining a stable reference is important for measuring compatibility progress.

2. Primary success criteria

M7 should be evaluated primarily on practical compatibility.

At the beginning of this milestone, Vili:

- Parses essentially all valid files in the pinned upstream source tree.
- Successfully checks 74 of the 272 surveyed standard library directories.
- Encounters unsupported features in 176 standard library directories accepted by official Odin.
- Cannot completely build any of the four previously evaluated real-world projects.
- Has substantial compilation-speed and memory-efficiency advantages on supported workloads.
- Produces executables that outperform official Odin "-o:none" across the 12 M6.5 runtime benchmarks.

The primary objectives of M7 are:

1. Build and successfully exercise multiple existing, unmodified Odin projects.
2. Substantially expand usable standard library coverage.
3. Implement the missing language features that prevent practical adoption.
4. Improve compatibility with official Odin's test suites.
5. Preserve the performance and correctness improvements achieved in M6 and M6.5.

Do not optimize compatibility statistics at the expense of actual usability.

A project that merely parses or passes semantic checking is not equivalent to a project that successfully builds and runs.

3. Real-world project-driven development

Re-evaluate the four previously selected projects:

- "ols" — Odin Language Server.
- "karl2d".
- "odin-http".
- "markdown-preview".

Use the same pinned revisions as the earlier evaluations initially, so results remain comparable.

For each project:

1. Build it with the official Odin compiler.
2. Attempt to build the same unmodified project with Vili.
3. Identify the first actual compiler or language compatibility blocker.
4. Investigate subsequent blockers as earlier ones are resolved.
5. Implement reusable compiler functionality rather than project-specific workarounds.
6. Add regression tests.
7. Retry the project.
8. Verify its behavior whenever it builds successfully.

Record whether each project:

- Parses.
- Passes semantic checking.
- Compiles.
- Links.
- Executes.
- Passes applicable tests or functional smoke tests.

A successful build is not sufficient by itself. Exercise the project's functionality and compare its behavior with the official compiler where practical.

For example, test OLS using representative language-server requests and responses, and test HTTP functionality through controlled local connections.

Do not modify upstream project sources or bundled standard library sources to artificially obtain passing results.

If a project requires dependencies unavailable on this machine, distinguish that environmental limitation from a Vili compiler limitation.

Maintain a compatibility-driven development loop throughout M7.

4. Language implementation priorities

Use the real-world project evaluations and standard library dependency analysis to determine implementation order.

The following are initial priorities, not a rigid implementation sequence.

4.1 Dynamic arrays and literals

Investigate and implement:

- Fixed-capacity dynamic arrays: "[dynamic; N]T".
- Dynamic array literals.
- Related initialization and allocation semantics.
- Built-in operations on fixed-capacity dynamic arrays.
- Interactions with polymorphic procedures.
- Type checking, layout, lowering and runtime behavior.

These were identified as major blockers for "karl2d", "odin-http" and other standard library packages.

Ensure that the implementation supports the actual language semantics rather than only the examples encountered in current projects.

Test capacity boundaries, initialization, copying, mutation, allocator behavior and invalid operations.

4.2 Compiler directives and built-ins

Prioritize frequently used missing directives, including:

- "#load".
- "#exists".
- "#location".
- Relevant uses of "intrinsics.type_merge".
- Other directives identified as real-world project blockers.

Implement their official Odin semantics, including relevant compile-time behavior, source-relative paths, error handling and interactions with packages.

Pay particular attention to filesystem safety and appropriate dependency tracking for compile-time file access.

Design this functionality so that future incremental compilation can track file dependencies correctly.

Do not implement incremental compilation itself during M7.

4.3 Atomics and concurrency

Implement the atomic operations needed by the official standard library and common Odin projects.

Investigate:

- Atomic loads and stores.
- Exchange operations.
- Compare-and-exchange operations.
- Atomic arithmetic and bitwise operations.
- Supported memory-ordering semantics.
- Memory barriers and fences.
- Appropriate ARM64 instruction selection.
- Alignment requirements.

Verify behavior against the pinned upstream compiler and authoritative ARM64 and Darwin documentation.

Do not treat ordinary loads and stores as substitutes for atomic operations.

Correctness is particularly important for concurrency features.

Where unsupported atomic configurations remain, provide explicit diagnostics rather than silently generating incorrect code.

Use atomic support to expand compatibility with:

- Synchronization packages.
- Threading packages.
- Cryptography packages.
- Networking and other dependent libraries.

Create suitable multithreaded regression tests, keeping their runtime and resource requirements reasonable.

4.4 Bit fields and alignment

Investigate and implement:

- "bit_field" types and their supported operations.
- Explicit alignment above 16 bytes.
- Alignment propagation through nested types.
- Relevant layout, packing and ABI behavior.

Verify type sizes, field offsets, alignment and memory representations against official Odin.

Include tests for aggregates, nested records, arrays and foreign-function interactions where applicable.

These features were among the largest blockers in the earlier standard library survey.

4.5 Structure-of-arrays support

Investigate "#soa" and the related syntax and operations used by real Odin projects.

Implement the necessary:

- Type representations.
- Layout rules.
- Semantic checking.
- Indexing.
- Field access.
- Built-in operations.
- Lowering.

Prioritize the forms that unblock substantial real-world project or library coverage.

Do not silently substitute a different memory layout for the required representation.

4.6 Additional language compatibility

Implement further language features when they provide meaningful compatibility benefits.

Potential candidates include:

- Array arithmetic.
- Matrix operations.
- Complex and quaternion arithmetic.
- Polymorphic procedure parameters.
- Foreign variables.
- Relevant procedure-group and overload behavior.
- Remaining compile-time evaluation features.
- Selected SIMD operations where practical.

Objective-C interoperability, comprehensive SIMD support and inline assembly may be deferred if they require disproportionate architectural work and are not essential to the selected project targets.

Document remaining gaps explicitly.

5. Resolve existing correctness and diagnostic gaps

Revisit outstanding compatibility issues from previous milestones, including:

- The five upstream issue tests where Vili incorrectly rejected valid code.
- Additional wrong rejections identified by the M5.5 final audit.
- Remaining accepted invalid programs.
- Incorrect constant-expression behavior.
- Type resolution and polymorphic instantiation edge cases.
- Unsupported or silently ignored compiler options and attributes.

Use the final backlog documents as the authoritative list.

For each issue:

- Reproduce it.
- Determine official Odin's behavior.
- Identify the underlying cause.
- Fix the general compiler defect.
- Add a meaningful regression test.

Correct known silent miscompilations immediately if any are discovered.

Prioritize accurate diagnostics and supported language behavior over matching every detail of upstream diagnostic wording.

6. Expand standard library compatibility

Repeat the standard library survey from M5.5 at the beginning and end of M7.

Classify each package as:

- Successfully checked by both compilers.
- Successfully built and exercised where applicable.
- Correctly rejected invalid code.
- Unsupported feature or option.
- Incorrect rejection.
- Incorrect acceptance.
- Internal compiler error.
- Linking or environmental limitation.

Identify which missing compiler features block the greatest number of useful packages.

Prioritize packages and dependencies associated with:

- Collections.
- Strings and formatting.
- Mathematics.
- Filesystem operations.
- Synchronization.
- Threading.
- Networking.
- Cryptography.
- JSON and serialization.
- Testing.
- Operating-system functionality.

Continue using the unmodified, pinned upstream Odin standard library.

Avoid substituting reduced-functionality implementations for existing standard library packages merely to make programs compile.

Preserve the distinction between on-demand checking and "--check-all" when reporting results.

7. Build modes, linking and integration

Review compiler command-line options and build modes encountered by the target projects.

Implement practical missing functionality where necessary, including:

- Static library builds.
- Shared library builds on macOS.
- Relevant foreign import functionality.
- Required linker options.
- Collection handling.
- Build definitions.
- Relevant runtime configuration options.

Only introduce build modes when their implementation can preserve the expected ABI, symbol visibility, linkage and object-file behavior.

Continue using the existing platform linker.

Do not begin developing a custom linker.

Where a project requires external C libraries, macOS frameworks or prebuilt dependencies, distinguish between Vili's functionality and the external dependency requirements.

Request approval before installing additional system dependencies.

8. Improve map compatibility and efficiency where justified

M6 and M6.5 identified generic dynamic map calls as a remaining performance difference between Vili and the official compiler.

Investigate whether specialized map lowering would also improve compatibility or simplify implementing current project requirements.

If it is a reasonably bounded extension of the existing frontend and runtime integration, implement specialization for common key and value types.

Otherwise, defer comprehensive map specialization to M9.

Map performance must not take precedence over M7's primary compatibility objectives.

9. Expand upstream test coverage

Run the existing upstream evaluation infrastructure, including:

- "tests/core".
- "tests/internal".
- "tests/issues".
- Existing upstream examples.
- Relevant official test-runner commands.
- Existing Vili regression suites.

Improve "vili test" compatibility where required by the expanded standard library and real projects.

Ensure supported tests actually execute rather than being skipped or classified as successful simply because compilation completed.

Record:

- Tests passing with matching behavior.
- Correctly rejected invalid programs.
- Unsupported-feature errors.
- Incorrect rejections.
- Missing diagnostics.
- Incorrect execution.
- Crashes and hangs.
- Environmental limitations.

Maintain comparable results against the M5.5 baseline.

Do not change test classifications to make compatibility metrics appear better.

10. Performance preservation

Vili's compilation speed and low memory consumption are important differentiators.

M7 introduces significant compiler functionality, but should avoid unnecessary performance regressions.

Measure representative alpha.2 workloads throughout development, using the established M6.5 benchmarks.

Track:

- End-to-end build time.
- Compiler instructions retired.
- Peak RSS.
- Frontend phase timings.
- Native code generation time.
- Generated executable performance.
- Machine code size.

At the end of M7, compare the completed compiler against alpha.2.

Use the existing synthetic scaling workloads to detect unintended regressions.

For newly supported real-world projects, establish fresh comparisons against the official Odin compiler:

- Clean build wall-clock time.
- Peak compiler memory.
- Instructions retired where available.
- Executable size.
- Runtime or functional test performance where meaningful.

Use comparable build configurations.

Include full-check measurements where useful to distinguish Vili's on-demand checking advantage from other compilation improvements.

Keep Apple Clang as an additional reference for existing paired C/Odin workloads, but do not spend unnecessary time repeating every previous C benchmark.

Prefer AC power and reuse the established benchmark methodology.

Automatically repeat unusually noisy benchmark batches in accordance with the intended methodology.

Do not compensate for added language complexity by silently skipping required semantic checks.

11. Engineering requirements

Preserve Vili's current architectural direction:

- Rust implementation.
- Independent frontend.
- Original native ARM64 backend.
- Existing OIR architecture.
- Native-only public release builds.
- Cranelift as an optional development and verification backend.
- Apple Silicon macOS as the primary platform.
- Unmodified upstream Odin runtime and standard library.

Allow necessary architectural improvements where required to implement language features correctly.

Avoid unrelated rewrites.

Do not begin:

- Incremental compilation.
- Persistent compilation caching.
- Broad parallel compilation.
- A full global optimizing compiler.
- Additional target architectures.
- A custom linker.

These remain later milestones.

Do not introduce LLVM as a native backend dependency.

12. Practical success targets

Treat these as meaningful engineering targets rather than reasons to compromise correctness or inflate results.

Real-world projects

- Target: at least two of the four existing real-world projects successfully build and pass appropriate functional checks using unmodified source code.
- Strong result: three projects successfully build and operate.
- Stretch result: all four projects successfully build and operate.

If a project remains blocked, document its precise remaining blockers and the work required to resolve them.

Standard library

- Increase the number of fully checked standard library directories substantially beyond the previous 74.
- Aim toward at least 150 successfully checked directories, provided profiling and compatibility work support that target.
- Prioritize usable packages over the raw count of accepted directories.
- Eliminate compiler crashes and internal errors encountered in the survey.

Correctness

- No known unresolved silent miscompilation of supported features.
- No newly introduced regressions in previously supported Odin programs.
- Explicit diagnostics for intentionally unsupported functionality.

Performance

- Preserve most of alpha.2's compilation performance on previously supported workloads.
- Maintain low compiler memory consumption.
- Establish real-world compilation benchmarks for successfully supported projects.

Explain any meaningful performance trade-offs introduced by improved language compatibility.

13. Verification

Add regression tests throughout implementation.

Pay particular attention to:

- Dynamic array semantics.
- Allocation and ownership behavior.
- Atomic operations and memory ordering.
- Type layout and alignment.
- Structure-of-arrays representation.
- Polymorphic types and procedures.
- Compile-time file access.
- ABI compatibility.
- Foreign-function linkage.
- Bounds checks.
- Native backend correctness.
- New interactions between frontend lowering and backend optimization.

Use the existing verification infrastructure:

- Official Odin as the primary language behavior oracle.
- Native-baseline.
- Native optimized backend.
- Cranelift.
- OIR interpreter where applicable.
- Existing randomized generators and fuzzing infrastructure.

Expand generators and targeted tests where new features require coverage.

Use mutation-checked regression tests where practical for subtle correctness defects.

Run targeted verification during implementation and the complete verification suite once the final M7 candidate is ready.

Do not weaken existing tests or remove previously passing coverage.

14. Final audit — maximum 30 minutes

After implementation and regression verification, perform a comprehensive, risk-based final audit.

Maximum duration: 30 minutes of wall-clock time, including documenting its findings.

Multiple parallel read-only reviewers may be used to improve coverage.

Prioritize:

- Silent miscompilations.
- Atomic and concurrency correctness.
- Memory layout and alignment.
- Dynamic array operations.
- Compile-time file access.
- Foreign-function ABI behavior.
- Native ARM64 lowering.
- Integration with existing optimizer assumptions.
- Compiler crashes and hangs.
- Newly accepted invalid programs.
- Incorrect compatibility claims.
- Benchmark fairness.
- Repository privacy and licensing.

Record:

- Areas examined.
- Checks performed.
- Confirmed findings.
- Severity.
- Areas not examined.
- Actual elapsed time.

Fix confirmed release-blocking issues and reverify the affected components.

A time-limited audit and passing tests do not establish complete correctness.

15. Documentation and deliverables

Create an M7 directory following existing repository conventions.

Produce a complete M7 report containing:

1. Initial compatibility baseline.
2. Real-world project dependency and blocker analysis.
3. Implemented language features.
4. Standard library compatibility improvements.
5. Real-world project build and execution results.
6. Upstream test results.
7. Correctness fixes and regression tests.
8. Compilation performance comparisons against alpha.2.
9. Real-world comparisons against official Odin.
10. Memory consumption.
11. Verification results.
12. Final audit findings.
13. Remaining limitations.
14. Recommendations for the next milestone.

Include reproducible evaluation scripts and sanitized raw measurements.

Update:

- README.
- Roadmap.
- Compatibility matrix.
- Known limitations.
- Architecture documentation.
- Relevant frontend and native backend documentation.
- Benchmark documentation.
- Changelog draft.

Keep historical benchmark results intact.

Do not overstate Vili's level of Odin compatibility.

16. Completion

At the end of M7, provide an honest assessment:

- Which real projects now compile and ope
