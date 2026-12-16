Vili — M5.5: Alpha Stabilization and Release Readiness
Objective
M5 is accepted with its documented limitations.
Proceed with M5.5, the final stabilization milestone before Vili v0.1.0-alpha.1.
The objective is to resolve known correctness defects, improve practical compatibility, address outstanding technical debt and prepare a reliable, reproducible experimental compiler release.
Vili remains an independent Odin compiler written in Rust, targeting Apple Silicon macOS, using its original native backend by default.
The official reference remains Odin dev-2026-12, commit `709b1cf510c95f4890976aae2f57e06e2efde230`.
1. Review existing work
Read the actual implementation and all relevant project records, particularly:

* M5 implementation report.
* M5-AUDIT.md.
* M5.5-BACKLOG.md.
* ON-DEMAND-CHECKING.md.
* WORKLOG.md.
* Earlier milestone reports and documented unresolved issues.
* Existing architecture and provenance documentation.
* Raw benchmark measurements and verification logs.

Preserve the completed M5 state and all historical evidence.
Consolidate outstanding issues from M0–M5 into a single release backlog. Do not overlook issues simply because they originated in earlier milestones.
Create a recoverable local checkpoint. A Git commit requires separate approval.
2. Resolve correctness and robustness defects
Fix all verified wrong-code defects and compiler crashes or hangs identified in the M5 audit, including:

* A-01: incorrect `case any` binding in type switches, including the `fmt.println([]any{1})` failure.
* A-02: partially overlapping aggregate copies through pointers.
* A-03 and A-04: the documented compiler crash and hang cases.
* Every additional verified correctness defect identified in the complete audit and backlog.

Investigate suspected correctness issues and either resolve them or document the evidence and remaining uncertainty.
Add regression tests for every defect fixed.
Prioritize correct output, predictable resource consumption and explicit failure over compilation performance.
Do not release with any known silent miscompilation affecting supported language features.
3. Standard library compatibility
Investigate and resolve the 62 incorrect rejections identified in the M5 standard library survey.
Prioritize defects affecting commonly used packages:

* core:fmt
* core:strings
* core:bytes
* core:c
* core:os
* core:time
* core:strconv
* core:slice
* core:mem
* core:math
* core:unicode

Address their shared root causes rather than implementing package-specific workarounds.
Re-run the entire 272-directory survey after fixes.
Distinguish genuine compiler bugs from intentionally unsupported language functionality.
Aim to eliminate every verified wrong rejection that can reasonably be addressed within M5.5. Any remaining rejection must have an explicit explanation and release-impact assessment.
Do not modify upstream sources to improve the reported compatibility.
4. Parser compatibility
Investigate the 118 upstream files that failed parsing.
Prioritize valid syntax currently rejected incorrectly, including:

* Foreign-import identifier lists.
* Supported field directives.
* Procedure signatures and inferred results where appropriate.
* Other valid Odin grammar incorrectly rejected.

Where a feature remains unsupported semantically, parse it correctly where practical and report a clear unsupported-feature diagnostic.
Exclude intentionally invalid upstream test fixtures from the valid-source acceptance denominator.
Re-run the upstream parser survey and document the resulting coverage.
5. Practical compiler functionality
The M5 feature freeze remains in effect, but the following are approved exceptions because they directly affect alpha usability:

* `-collection` support.
* `-define` support.
* A usable `vili test` command or equivalent documented test-runner implementation.
* A complete semantic-checking mode, such as `--check-all`.
* Essential build-mode or command-line compatibility required by representative projects.

Preserve on-demand library checking as an explicit development compilation strategy if useful.
Complete semantic checking must not silently skip unreached declarations. If unsupported features prevent a complete check, report that limitation honestly.
Use engineering judgment to implement other narrowly scoped compatibility features that are necessary for a useful alpha.
Avoid unrelated major language expansion.
6. Real-world compatibility
Expand evaluation beyond our own generated programs.
Attempt to compile and execute existing, unmodified Odin projects and representative upstream tests.
Investigate the previously reported blockers in:

* ols
* karl2d
* odin-http
* markdown-preview
* upstream examples and test packages

Not every large project must work before alpha. The goal is to establish meaningful compatibility with existing code rather than relying exclusively on synthetic programs.
Use the test runner to execute applicable upstream standard library tests.
Record for every evaluated project or test package:

* Whether official Odin accepts it.
* Whether Vili accepts it.
* Whether it executes correctly.
* Unsupported features.
* Incorrect rejections.
* Compiler crashes.
* Incorrect output.
* External dependency limitations.

Reconcile all reported compatibility totals with the underlying results.
Do not weaken or modify projects merely to report higher compatibility.
7. Performance and technical debt
Address the outstanding performance issues documented throughout M0–M5, prioritizing those with meaningful user-visible consequences.
Runtime bounds checks
Fix the unconditional runtime bounds-check procedure calls identified by the M4/M5 generated-code benchmarks.
Use an efficient inline check with a correctly implemented failure path wherever appropriate.
Preserve bounds-check correctness, source locations, runtime diagnostics and observable failure behavior.
Do not remove checks merely to improve benchmark results.
Re-run the affected matrix multiplication and other memory-intensive runtime benchmarks.
Frontend
Investigate parser overhead, which represents approximately 59% of Vili's compiler instructions for the standard library hello-world workload.
Address remaining significant allocation and frontend regressions where justified.
Avoid broad architectural rewrites or implementing the complete incremental compilation system.
Native backend
Investigate and address:

* Excessive aggregate copies.
* Stack-slot reuse.
* Large stack frames.
* Register spilling and pressure.
* Branch relaxation.
* Object-writing overhead and peak memory.
* Generated-code size.
* Remaining ABI and type-layout discrepancies.

Use profiling and existing benchmarks to determine priorities.
Preserve compilation throughput, correctness and maintainability.
The objective is to improve the existing fast backend, not implement the complete optimized release backend planned for M9.
8. Additional robustness and testing
Review the existing test infrastructure and audit findings.
Improve coverage where weaknesses have been identified, including:

* Real standard library execution.
* Aliasing and overlapping memory.
* Reflection and polymorphism.
* Error and exceptional paths.
* Invalid source inputs.
* Resource exhaustion and recursion limits.
* ABI boundary cases.
* Native-only execution.
* Compiler and interpreter robustness.

Investigate coverage-guided fuzzing. If it requires installing additional tooling, present the requirement before installation.
Preserve the existing differential suites and Cranelift reference backend.
The full established verification suite must pass on the final release candidate.
9. Release benchmarks
Complete the outstanding M5 wall-clock and generated-code benchmarks on AC power.
Repeat representative benchmarks using the final M5.5 release candidate.
Report:

* End-to-end compilation latency.
* Compiler instructions retired.
* Peak RSS.
* Backend throughput.
* Generated-code execution time.
* Executable and machine-code size.
* Differences in checking and optimization effort.
* Compatibility limitations of the workloads.

Use reproducible scripts, identical source inputs and comparable configurations.
Distinguish direct backend comparisons against Cranelift from comparisons against the complete official compiler.
Do not make general performance claims from incomplete or unequal compiler functionality.
10. Alpha release preparation
Prepare Vili for its first experimental public release, tentatively v0.1.0-alpha.1.
Prepare or verify:

* macOS ARM64 native-only release binary.
* Build-from-source instructions.
* Installation and usage instructions.
* Required Apple command-line tools.
* Version reporting.
* Reproducible release build procedure.
* Release notes.
* Supported-language compatibility matrix.
* Known limitations.
* Accurate README performance claims.
* Contribution guidelines.
* Bug-reporting guidelines.
* Security policy.
* CI configuration.
* Dependency and source-provenance review.
* Required third-party license notices.
* Release artifact checksums.

Verify the release candidate on a clean environment or isolated staged installation where practical.
Ensure the project does not accidentally distribute downloaded toolchains, private information, recovery archives or unlicensed third-party material.
The project's final license must be selected by me before public release. Do not choose one independently.
Prepare release artifacts locally. Do not publish them.
Keep the GitHub repository private.
11. Final M5.5 audit
After completing stabilization, release preparation and normal verification, perform a final comprehensive release audit.
The audit must take no more than 30 minutes of total elapsed wall-clock time, including the written report.
This limit applies to the audit itself, not the preceding stabilization work or normal verification.
Review:

* Resolution of the M5 audit backlog.
* Compiler correctness and recent regression fixes.
* Silent miscompilation risks.
* Compiler crashes, hangs and resource exhaustion.
* Native code generation and ABI correctness.
* Runtime and standard library compatibility.
* Remaining incorrect rejections.
* Real-world compatibility results.
* Dependency and licensing requirements.
* Build and distribution artifacts.
* Documentation accuracy.
* Benchmark reproducibility and fairness.
* Release readiness.

Prioritize high-risk areas and recently modified code.
Use targeted tests that can complete within the audit window.
Record the audit's start time, end time, duration, coverage and unexamined areas.
For newly discovered issues, record severity, evidence, reproduction instructions and release impact.
Do not conceal unresolved defects or claim that a time-limited audit guarantees correctness.
If release-blocking defects remain, fix them and verify the fixes before recommending publication. Do not repeatedly extend the final audit beyond its time limit.
12. Release acceptance criteria
The first alpha must satisfy the following:

* No known silent miscompilations within supported functionality.
* No unresolved release-blocking compiler crashes or hangs.
* All established regression suites pass.
* Meaningful compatibility with existing Odin programs and standard library tests.
* Native-only compilation remains independent of LLVM and Cranelift.
* Runtime and standard library code is compiled from unmodified upstream sources.
* Essential command-line features and installation procedures work.
* Performance claims are reproducible and accurately qualified.
* Unsupported functionality is clearly documented.
* The release candidate is ready to distribute.
* The final audit recommends readiness.

All verified release blockers must be resolved.
Every previously identified issue must be investigated and either fixed or explicitly deferred with a technical justification. Missing functionality must not be presented as implemented.
13. Final deliverables
Produce:

1. M5.5 implementation and stabilization report.
2. Consolidated backlog showing the resolution of each outstanding issue.
3. Updated parser and standard library compatibility surveys.
4. Real-world project and upstream test results.
5. Correctness and regression verification results.
6. Final performance measurements.
7. Alpha compatibility matrix.
8. Release candidate artifacts and preparation report.
9. Final comprehensive audit.
10. Outstanding limitations and decisions requiring approval.

The final report must conclude with one of:

* Ready for alpha.
* Ready with documented non-blocking limitations.
* Not ready, with specific release blockers.

14. Scope and permissions
Do not begin M6 or later milestones.
Do not undertake complete incremental compilation, production optimization, additional architectures or unrelated tooling.
Do not perform privileged operations, install unapproved system dependencies, submit upstream issues, commit changes, push commits, change repository visibility or publish releases without approval.
Preserve all provenance and benchmark evidence.
Final instruction
Proceed with M5.5 using engineering judgment.
Prioritize compiler correctness, practical compatibility and release readiness over arbitrary test counts or performance targets.
Complete the final audit within its 30-minute limit.
Stop with the verified release candidate and release-readiness recommendation, awaiting my explicit approval to publish Vili v0.1.0-alpha.1.
