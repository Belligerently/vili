# M5 brief (verbatim, received 2026-12-15)

Vili — M4 Acceptance and M5: Standard Library Compatibility and Pre-Alpha Audit
1. Objective
M4 is accepted based on its reported functional and verification results.
Proceed with M5, the final major feature-development milestone before Vili's first public alpha.
The primary objective is to compile and execute practical Odin programs using the pinned, unmodified official standard library, beginning with `core:fmt`.
Vili remains an independent Odin compiler written in Rust, targeting Apple Silicon macOS and using its original native backend by default.
The project priorities remain:

* Upstream Odin compatibility.
* Fast compilation.
* Low memory consumption.
* Correct native code generation.
* Maintainability.
* Independence from LLVM and Cranelift for the default compilation path.
* Future incremental compilation.

The official reference remains Odin `dev-2026-12`, commit `709b1cf510c95f4890976aae2f57e06e2efde230`.
2. Revised release roadmap
The development roadmap is updated as follows:

* M0–M4: Completed.
* M5: Standard library compatibility and alpha feature completion.
* M5.5: Stabilization, technical debt resolution, compatibility testing, release preparation and final audit.
* v0.1.0-alpha.1: First public release, subject to explicit approval.
* M6: Continued native backend improvements and feature parity.
* M7: Incremental compilation.
* M8: Expanded language compatibility.
* M9: Optimized release builds.
* M10: Additional platforms and architectures.

The intention is to introduce a feature freeze at the conclusion of M5. Major new functionality should generally be deferred until after the first alpha, unless necessary to resolve a release-blocking compatibility issue.
Update the project roadmap accordingly.
3. Preserve and close M4
Review the completed M4 implementation, reports, verification results and documented limitations.
Preserve:

* M0–M4 source checkpoints.
* Frozen compiler binaries.
* Benchmark scripts and raw measurements.
* Test corpora.
* Deterministic test seeds.
* Regression tests.
* Upstream ABI defect reproducers.
* Architectural and provenance documentation.

Complete the outstanding AC-powered M4 wall-clock and generated-code benchmarks using the prepared harness.
Report separately:

* Compilation wall-clock time.
* CPU instructions retired.
* Peak memory consumption.
* Generated-code performance.
* Machine-code size.

If AC power is unavailable, document the blocker and continue with M5.
Do not commit, push or submit upstream issues without explicit approval.
4. Compatibility prerequisites
Resolve correctness issues that directly obstruct M5, particularly:

* Procedure-type identity and parameter-name handling, including upstream-compatible typeids.
* The 128-bit C ABI register-pair alignment issue, with independent Clang interoperability tests.
* Any existing semantic inaccuracies that interfere with standard library compilation.
* Runtime and reflection discrepancies exposed by standard library use.

Review on-demand library checking and document how Vili can eventually offer complete semantic checking while preserving its compilation-performance advantages.
Do not undertake unnecessary architectural rewrites.
Remaining issues that do not directly obstruct M5 should be recorded for M5.5.
5. Official standard library compatibility
Inspect the actual dependency graph of `core:fmt` and implement the language functionality required to compile it.
Expected prerequisites include:

* Parametric polymorphism and specialization.
* `where` clauses.
* Polymorphic aggregate types.
* Odin variadic procedures.
* `#load`.
* `-define` and configuration handling.
* Enumerated arrays.
* `bit_field`.
* Additional reflection and type information.
* Required builtins, intrinsics and conversions.
* Darwin foreign-function integration.

Implement additional language functionality when justified by actual standard library dependencies and practical alpha compatibility.
Prioritize the relevant portions of:

* `core:fmt`
* `core:c`
* `core:os`
* `core:strings`
* `core:unicode/utf8`
* `core:mem`

Investigate additional commonly used standard library packages where they can be supported without disproportionately expanding M5.
Do not:

* Modify upstream Odin source files to manufacture compatibility.
* Substitute simplified custom standard library implementations.
* Silently stub required functionality.
* Use precompiled upstream Odin objects to bypass compiler limitations.
* Introduce LLVM or Cranelift code generation into the native compilation path.

Continue using Apple's existing system linker.
6. Practical compatibility targets
The first acceptance target is an unmodified standard library Hello World:

```
package main

import "core:fmt"

main :: proc() {
    fmt.println("Hello, World!")
}
```

Once this succeeds, expand to meaningful programs exercising:

* Formatted output with multiple argument types.
* String processing and Unicode.
* Dynamic arrays and maps.
* Generic procedures and aggregate types.
* Reflection and custom structs.
* File reading and writing.
* Memory management.
* Multiple packages.
* Procedure values and callbacks.
* Standard library error handling.

Select additional example programs based on actual compatibility coverage rather than arbitrary test counts.
Attempt to compile selected existing small Odin programs without source modifications.
Record:

* Programs that compile and execute correctly.
* Programs that compile but exhibit incorrect behavior.
* Programs rejected because of unsupported functionality.
* Programs blocked by compiler defects.
* Programs blocked by external dependencies.

Do not modify existing programs merely to increase reported compatibility.
7. Testing and verification
Maintain the established differential testing strategy.
Compare Vili against the pinned official Odin compiler for:

* Standard output.
* Standard error.
* Exit status.
* Observable program behavior.
* Type layouts.
* ABI compatibility.
* Semantic analysis.

Extend the test infrastructure as new functionality is implemented.
Pay particular attention to:

* Generic specialization.
* Polymorphic type identity.
* Reflection and type information.
* Variadic arguments.
* Cross-package resolution.
* Runtime initialization.
* Memory operations.
* Standard library error paths.

Preserve the existing:

* Scalar and aggregate differential suites.
* Randomized ABI matrix.
* Type-layout probes.
* Instruction encoder tests.
* OIR verification.
* Native-only dependency checks.
* Unwind tests.
* Mutation fuzzing.
* Rust formatting, Clippy and workspace tests.

Preserve Cranelift as a temporary independent code-generation reference.
Every discovered miscompilation should receive a regression test.
Unsupported features must produce explicit diagnostics rather than silently generating approximate or incorrect programs.
Use engineering judgment for testing depth and implementation order. Do not create unnecessary testing infrastructure simply to increase test counts.
8. Performance evaluation
Introduce meaningful standard-library-inclusive benchmarks.
Measure:

* End-to-end compilation time.
* CPU instructions retired.
* Peak RSS.
* Frontend and backend phase costs.
* Machine-code size.
* Generated-code execution performance.

Compare identical source programs against official Odin's `-o:none` and `-o:minimal` configurations.
Include small programs and larger practical workloads where possible.
Preserve direct native-versus-Cranelift comparisons using identical verified OIR.
Explicitly document differences in:

* Semantic checking.
* Dependency selection.
* Runtime and standard library coverage.
* Optimization effort.
* Debug-information generation.
* Linking.

Do not claim general superiority over official Odin based on unequal compiler functionality.
Investigate significant regressions that obstruct M5, but defer broader performance tuning to M5.5 or later milestones.
Respect the MacBook Air M2's 8 GB memory and thermal constraints.
9. M5 acceptance criteria
M5 is functionally successful when:

* Vili compiles and executes `core:fmt` Hello World using unmodified upstream sources.
* Representative standard library programs execute correctly.
* Runtime and standard library Odin code are compiled using Vili's native backend.
* The native-only compiler remains independent of LLVM and Cranelift.
* Existing supported functionality continues to pass regression tests.
* Newly implemented functionality has meaningful differential coverage.
* Compatibility limitations are explicitly documented.
* The post-M5 audit described below has been completed.

If a criterion cannot be satisfied, report the exact blocker rather than declaring premature success.
Do not claim complete Odin or standard library compatibility unless supported by evidence.
10. Mandatory post-M5 comprehensive audit
After implementing M5 and completing its normal verification, conduct a separate pre-alpha audit of the entire Vili project.
Time limit
The audit must take no more than 30 minutes of total elapsed wall-clock time.
This is a hard limit, including investigation, targeted tests and writing the audit report.
Use read-only analysis wherever practical. The audit is intended to discover and document issues, not to become another implementation milestone.
Prioritize high-risk areas and use existing test infrastructure to investigate suspicious findings.
Do not initiate long-running exhaustive test suites that cannot finish within the audit window.
If the time limit prevents reviewing an area, explicitly record that coverage gap.
Audit scope
Review the entire project, including:
Compiler correctness

* Lexer and parser.
* Name resolution.
* Type checking.
* Exact constant evaluation.
* Polymorphism and specialization.
* Type identity and layout.
* Runtime and standard library semantics.
* OIR lowering and verification.
* Native instruction selection and encoding.
* Register allocation.
* Memory operations.
* ABI and calling conventions.
* Relocations and object generation.
* Runtime initialization.

Robustness and security

* Compiler crashes and panics.
* Malformed source handling.
* Invalid OIR.
* Integer and size overflows.
* Stack exhaustion.
* Resource exhaustion.
* Unsafe Rust and FFI boundaries.
* Dependency risks.
* Potential silent miscompilations.
* Untrusted source inputs.
* Temporary-file and output-file handling.

Performance and technical debt

* Compilation bottlenecks.
* Excessive allocations.
* Memory regressions.
* Register spills.
* Aggregate copies.
* Stack-frame sizes.
* Object-writing overhead.
* Unnecessarily expensive algorithms.
* Oversized or poorly organized modules.
* Duplicated implementation logic.
* Future incremental compilation obstacles.

Compatibility

* Existing unsupported features.
* Upstream semantic differences.
* Procedure-type identity.
* C ABI divergences.
* Runtime and standard library coverage.
* On-demand versus complete semantic checking.
* Diagnostic accuracy.
* Existing real-world Odin project compatibility.

Testing

* Missing coverage.
* Weak or misleading test assertions.
* Shared assumptions between testing oracles.
* Untested error paths.
* Insufficient randomized coverage.
* Known limitations of the current fuzzing approach.
* Benchmark reproducibility.

Repository and release readiness

* Build reproducibility.
* GitHub Actions and CI configuration.
* Documentation accuracy.
* Source provenance.
* Third-party licensing and attribution.
* Dependency configuration.
* Distribution requirements.
* Installation experience.
* CLI consistency.
* README claims and benchmark qualifications.

Audit deliverables
Create an M5 audit report and a prioritized M5.5 issue backlog.
For each finding, include:

* Unique issue identifier.
* Severity: critical, high, medium or low.
* Affected component.
* Description.
* Supporting evidence.
* Reproduction instructions where applicable.
* User-visible consequences.
* Recommended resolution.
* Whether it blocks the first alpha.
* Whether it is verified or suspected.

Order the backlog by release impact, not merely implementation difficulty.
Distinguish verified defects, architectural weaknesses, missing features, performance opportunities and unresolved questions.
Record the audit's actual duration, areas examined and areas not examined.
Do not claim the project is defect-free merely because the audit finds no additional issues.
Audit execution boundary
Do not begin resolving the newly identified audit backlog during M5.
Record the findings for M5.5.
Only resolve an issue immediately if it prevents completing M5's existing acceptance criteria.
11. M5.5 preliminary backlog
Ensure the M5 audit incorporates, rather than forgets, previously identified issues and outstanding work.
Include any unresolved items relating to:

* Native backend aggregate-code performance.
* Aggregate copy elimination and stack-slot reuse.
* Register pressure and excessive spilling.
* Generated-code size.
* Branch relaxation.
* Peak memory and object-writing overhead.
* Remaining frontend performance regressions.
* Large-stack robustness.
* Full semantic checking and diagnostic behavior.
* Remaining typeid and ABI discrepancies.
* Coverage-guided fuzzing.
* Debugging limitations.
* Real-world project compatibility.
* Upstream F1/F2 defect reproducers.
* Packaging and installation.
* Licensing and provenance.
* Documentation and CI.
* Reproducible release benchmarks.

Evaluate each item rather than assuming it must necessarily be implemented before alpha.
M5.5 must resolve all verified release-blocking defects. Other issues should be fixed or explicitly deferred with reasonable justification.
12. M5.5 final audit requirement
Document the following requirement in the roadmap for the subsequent M5.5 milestone.
After stabilization and release preparation, M5.5 must conclude with a second comprehensive audit.
This audit must also take no more than 30 minutes of total elapsed wall-clock time.
Its purpose is to:

* Verify that release-blocking M5 audit findings were resolved.
* Review fixes for correctness regressions.
* Identify newly introduced defects.
* Verify documentation and compatibility claims.
* Check distribution artifacts and dependencies.
* Confirm that the alpha's limitations are accurately communicated.
* Determine whether Vili is ready for public alpha distribution.

The final audit must produce a clear release recommendation:

* Ready for alpha.
* Ready with documented non-blocking limitations.
* Not ready, with specific blockers.

If new release-blocking defects are discovered, do not release until they have been resolved and independently verified.
Neither audit constitutes permission to publish the project.
13. Scope restrictions
Do not begin M5.5 during this session.
Do not begin M6 or later milestones.
Defer:

* Complete incremental compilation.
* Extensive release-optimization work.
* Additional CPU architectures.
* Linux and Windows support.
* Unrelated developer tooling.
* Major architectural redesigns that are unnecessary for M5.

The repository remains private.
The final public license remains undecided.
Do not perform privileged operations, modify macOS settings, install unapproved system tooling, submit upstream issues, create commits, push changes or publish releases without explicit approval.
14. Final deliverables
At the conclusion of M5, provide:

1. A complete M5 implementation report.
2. Supported standard library packages and functionality.
3. New language features.
4. Real-world Odin program compatibility results.
5. Correctness and verification results.
6. Native-only dependency verification.
7. Runtime and standard-library-inclusive benchmarks.
8. Architectural changes.
9. Remaining limitations and blockers.
10. The comprehensive post-M5 audit report.
11. A prioritized M5.5 issue backlog.
12. Recommended alpha release criteria.
13. Decisions requiring my approval.
14. Reproduction commands and locations of relevant evidence.

Clearly separate verified results, engineering estimates, recommendations and unresolved questions.
15. Final instruction
Proceed with M5.
Prioritize functional standard library compatibility, correctness, simplicity and practical usefulness.
Use your engineering judgment rather than treating every possible optimization as mandatory.
Once M5's implementation and verification are complete, perform the mandatory comprehensive audit within the 30-minute limit and prepare the M5.5 backlog.
Stop after M5 and its audit.
Do not begin M5.5 or publish Vili without my approval.
