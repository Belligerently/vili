<!-- M7.5 brief, as given on 2026-12-20. -->

M7.5 — Compatibility Hardening, SIMD, Engineering Assurance and Alpha 3
M7 is accepted.
Before beginning M8, undertake M7.5, a focused but substantial milestone addressing the remaining correctness issues, expanding SIMD compatibility, improving engineering assurance, auditing the composition of Vili's entire codebase and preparing v0.1.0-alpha.3.
I authorize you to commit the completed M7 and M7.5 work, push to the existing GitHub repository, create the release tag and publish v0.1.0-alpha.3 once all release requirements are satisfied.
Continue targeting Apple Silicon macOS, using my MacBook Air M2 with 8 GB of RAM as the primary development and benchmarking machine.
1. Review and establish a baseline
Read the following before making changes:

* M7 complete report.
* M7 final audit.
* M7 maintainability review.
* M7 work log.
* Outstanding backlog.
* RESEARCH.md.
* VERIFYING.md.
* REVIEW-GUIDE.md.
* docs/INVARIANTS.md.
* docs/DECISIONS.md.
* Existing architecture and compatibility documentation.
* Relevant public GitHub issues and technical feedback.

Establish a recoverable checkpoint of the accepted M7 implementation.
Retain the following comparison points:

* v0.1.0-alpha.2.
* Completed M7.
* Completed M7.5.

Continue using the same pinned official Odin compiler and unmodified upstream standard library. Do not change the reference version without approval.
2. Resolve outstanding M7 correctness defects
Review every unresolved correctness finding from M7, its audit, maintainability review and earlier milestones.
2.1 Incorrect rejections
Investigate and resolve the 15 remaining upstream target rejections identified in M7.
These include:

* Comparisons between unions and converted variants.
* Context-dependent implicit selectors.
* Positional element initialization in `#soa` compound literals.
* `#hash` of constant expressions that are not string literals.
* References to names declared later in procedure scopes.
* Static locals with non-constant initializers.
* Larger bit_set representations.
* Remaining constant compound-literal behavior.
* `type_info_variant_shim`.
* Remaining struct-literal field-name forms.
* `using` conversions to pointer arguments.
* Types used in expression contexts where permitted by Odin.

Resolve the underlying compiler defects rather than introducing test-specific exceptions.
2.2 Missing diagnostics
Correct all known missing diagnostics, particularly:

* Access to `@(private)` declarations from other packages.
* Access to declarations in `#+private` files from other packages.
* Calls involving deferred procedures inside ternary expressions.
* Invalid mixed atomic and non-atomic field access.
* Constant indexing into missing elements of `#partial` enumerated arrays.
* Any remaining atomic alignment and operand validation issues.

Verify the exact applicable language rules against the pinned official Odin compiler.
2.3 Remaining language bugs
Investigate and resolve:

* Multi-value calls inside array literals.
* `for &v in` over structure-of-arrays containers.
* Remaining supported `#soa` pointer operations.
* Relevant constant-expression edge cases.
* Remaining bit_set operations and layout limitations.
* Other confirmed defects listed in the existing backlog.

Add regression tests for every correction.
For each unresolved item, either fix it, provide an explicit unsupported-feature diagnostic where appropriate, or document a concrete reason that it requires future architectural work.
Do not reclassify actual correctness bugs as unsupported features merely to improve statistics.
3. SIMD compatibility
SIMD is the main new compatibility objective of M7.5.
M7 identified SIMD interoperability with C as the first blocker for 29 of the 55 remaining unsupported standard library directories.
Investigate these dependencies and prioritize the functionality that unlocks the greatest practical compatibility.
3.1 SIMD type semantics
Review and improve support for:

* SIMD type construction.
* Vector element types.
* Lane counts.
* Type sizes and alignment.
* Vector literals.
* Lane extraction and insertion.
* Shuffles and swizzles.
* Vector conversions.
* SIMD values inside aggregates.
* SIMD operations involving polymorphic types.

Ensure the frontend, OIR and native backend represent these operations consistently.
3.2 SIMD intrinsics
Review the 38 missing `simd_*` intrinsics reported by M7.
Implement as many as can be supported correctly within this milestone, prioritizing:

* Intrinsics used by the official standard library.
* Frequently used arithmetic operations.
* Comparison operations.
* Bitwise operations.
* Lane manipulation.
* Reduction operations.
* Conversion operations.
* Load and store operations where applicable.

Use the official compiler as the language behavior reference.
Maintain an explicit SIMD support matrix listing:

* Supported intrinsics.
* Supported element types and vector widths.
* Remaining unsupported cases.
* Relevant tests.

Do not silently approximate unsupported SIMD semantics.
3.3 Native ARM64 implementation
Use native ARM64 SIMD instructions where appropriate and supported by the target.
Investigate:

* Instruction selection.
* Vector register allocation.
* Vector spills and reloads.
* Stack alignment.
* Register preservation across calls.
* Interaction with scalar floating-point registers.
* Correct handling of vector operations under register pressure.

Avoid implementing SIMD as unnecessarily expensive scalar sequences where a straightforward native instruction exists.
However, correctness takes precedence over native instruction efficiency.
3.4 C interoperability and ABI
Implement SIMD parameters and return values across foreign `"c"` procedure boundaries.
Consult authoritative ARM64 and Darwin ABI documentation and compare with Apple Clang.
Test:

* C calling Vili-generated procedures.
* Vili calling C-generated procedures.
* SIMD arguments and return values.
* Mixed scalar and SIMD arguments.
* SIMD-containing aggregates.
* Register exhaustion and stack-passed values.
* Alignment requirements.
* Register preservation.
* Relevant homogeneous vector aggregate behavior.

Use small C interoperability fixtures compiled with the installed Apple Clang toolchain.
Do not assume that matching internal Odin calls proves foreign ABI correctness.
Explicitly diagnose unsupported vector widths or foreign calling conventions.
3.5 SIMD compatibility objectives
Aim to:

* Resolve the major SIMD-related standard library blockers.
* Substantially reduce the remaining unsupported SIMD intrinsics.
* Preserve compatibility with existing scalar code.
* Maintain the native-only release architecture.
* Avoid materially increasing compilation latency.

Re-run the standard library survey after SIMD implementation.
Do not claim that all 29 affected directories will pass until they have actually been checked, since fixing the first blocker may expose additional missing functionality.
4. Improve the test runner and evaluation infrastructure
Address the known `vili test` limitations exposed during M7.
Investigate and implement appropriate improvements for:

* Tracking allocator support.
* Leak detection.
* Panic behavior and test isolation.
* Correct passing and failing test counts.
* Runtime working-directory handling.
* Test asset discovery.
* Runtime configuration.
* Accurate reporting of environmental failures.

Compare behavior against official Odin rather than assuming every difference is a compiler defect.
Review the 375-target upstream evaluation harness.
Correct any remaining inaccurate classifications caused by:

* Missing test assets.
* Incorrect working directories.
* Missing executable paths.
* Failure-count parsing.
* Environmental errors.
* Whole-run termination after one failing test.

Preserve historical data while making the new results directly understandable.
Report per-target changes rather than comparing incompatible aggregate categories.
5. Strengthen compiler invariants
M7 documented 13 compiler invariants that are assumed but not automatically checked.
Review each of these invariants.
Where feasible:

* Enforce them through the verifier.
* Add assertions in appropriate development configurations.
* Introduce negative verifier tests.
* Add targeted differential tests.
* Document the precise enforcement mechanism.

Prioritize:

* Verification of optimized OIR.
* Indirect-call signatures.
* Memory operation validity.
* Atomic operation validity and ordering.
* `alloca` constraints.
* Type layout and alignment.
* Register allocation assumptions.
* Stack-slot lifetime correctness.
* SIMD representation and ABI invariants.

Reverify `oir::opt` output in debug builds.
Do not add expensive production-path checks without measuring their cost.
For invariants that cannot reasonably be enforced during M7.5, document why, their risk level and the planned verification approach.
6. Resolve maintainability findings
Review all 17 findings recorded in the M7 maintainability review, including the partially resolved item.
Investigate:

* Duplicate implementation logic.
* Unnecessarily complicated compiler code.
* Dead code.
* Stale comments.
* Unjustified abstractions.
* Weak error handling.
* Unchecked assumptions.
* Unnecessary unsafe Rust.
* Excessive copying and allocation.
* Overly large or tightly coupled functions.
* Project-specific workarounds.

Resolve actionable findings while preserving correctness and performance.
Do not undertake unrelated architectural rewrites.
Record each finding's status:

* Resolved.
* Partially resolved.
* Deferred with a concrete justification.

Prioritize maintainability improvements that make Vili easier for external compiler developers to understand, audit and contribute to.
7. Complete codebase line-count audit
Vili's repository or local development tree has reportedly reached approximately 1.3 million lines.
Investigate this figure thoroughly.
The objective is to establish exactly how much of Vili consists of actual compiler implementation and how much consists of testing, generated workloads, research evidence, documentation and third-party material.
Create a reproducible codebase census rather than relying on an unexplained aggregate line count.
7.1 Define the measurement scope
Measure separately:

1. The tracked files at the alpha.2 revision.
2. The accepted M7 source tree.
3. The final M7.5 publishable source tree.
4. Relevant untracked development files and local artifacts, where useful to explain the reported total.

Do not conflate Git-tracked source code with local build directories, caches or downloaded dependencies.
Account for submodules, symlinks, binary files and generated artifacts correctly.
Record the exact revision or working-tree state associated with every total.
7.2 Compiler implementation breakdown
Break original production compiler code into meaningful components:

* Lexer.
* Parser.
* Abstract syntax representation.
* Semantic checker.
* Type system.
* Compile-time evaluator.
* Polymorphism.
* Frontend lowering.
* OIR representation.
* OIR verifier.
* OIR optimizer.
* Native ARM64 instruction selection.
* Register allocation.
* Native instruction encoding.
* Mach-O object generation.
* ABI implementation.
* Runtime integration.
* CLI and build orchestration.
* Other production compiler components.

Determine the categories from the actual repository architecture.
Do not invent component boundaries that the implementation does not have.
Identify optional development components separately, including:

* Cranelift backend integration.
* OIR interpreter.
* Differential-testing executables.
* Other development-only tooling.

7.3 Non-production code breakdown
Count separately:

* Rust unit and integration tests.
* Checked-in Odin regression programs.
* Programmatically generated test cases.
* Random test generators and fuzzers.
* Generated C and Odin benchmark workloads.
* Benchmark scripts and measurement infrastructure.
* CI scripts and workflows.
* Release and packaging scripts.
* Research reports.
* Architecture and development documentation.
* Raw benchmark results.
* Raw verification logs.
* Other experimental evidence.
* Bundled upstream Odin runtime and standard library.
* Vendored third-party source code.
* Configuration files and manifests.
* Other files.

Use mutually exclusive categories for the primary totals, so files are not accidentally counted twice.
Where a file belongs to multiple conceptual categories, document the classification rule.
Do not describe AI-assisted code as manually authored.
Distinguish original implementation from automatically generated material and external upstream code, not code supposedly written by humans versus AI.
7.4 Measurement methodology
Report:

* File count.
* Physical text lines.
* Source lines of code, where reliably measurable.
* Comments and blank lines, where the selected tool supports them.
* File sizes where useful.
* Language breakdown.
* Percentage of the repository represented by each category.

Explain the distinction between physical lines and actual source lines of code.
Use an existing installed tool or implement a small reproducible census script. Do not install new dependencies solely for line counting without approval.
Create a machine-readable report and a human-readable summary.
Ensure the category totals reconcile with the overall count.
7.5 Public codebase census documentation
Create `docs/CODEBASE-CENSUS.md`.
Include:

* Measurement date and revision.
* Exact counting methodology.
* Production compiler source size.
* Breakdown by compiler component.
* Testing and verification infrastructure size.
* Generated test and benchmark material.
* Research documentation and raw evidence.
* Third-party and upstream material.
* Tracked versus untracked totals.
* Important measurement limitations.
* Reproduction commands.

Include a clear table of category totals and percentages.
Link the document from README.md and RESEARCH.md.
If the originally reported 1.3 million lines were misleading, correct that claim explicitly.
Do not inflate Vili's implementation size by counting generated programs or raw experimental output as compiler code.
Do not delete useful research evidence simply to reduce the reported line count.
The codebase census is an inventory and measurement exercise, not a claim that every line has been individually reviewed for correctness.
8. Strengthen independent reproducibility
Review and verify the workflows introduced during M7:

* VERIFYING.md.
* REVIEW-GUIDE.md.
* RESEARCH.md.
* Quick verification profile.
* Comprehensive verification profile.
* Real-world project reproduction scripts.
* Benchmark reproduction scripts.

Test them from a genuinely clean checkout or clean export using documented dependencies.
Ensure an external developer can reproduce the reported results without access to private files, original development paths or undocumented local modifications.
Document the use of mirrors, external dependencies and any network requirements.
Ensure significant public technical claims link to actual evidence.
Preserve the explicit disclosure that Vili is developed with substantial AI assistance.
Do not present internal AI reviews or reviews by different AI models as independent human validation.
9. Expand practical compatibility verification
Repeat the real-world project evaluations:

* OLS.
* odin-http.
* markdown-preview test packages.
* karl2d, to determine its current blockers.

Preserve the previously achieved results:

* OLS: 1081/1081 tests and matching scripted LSP responses.
* odin-http: matching behavior for the verified minimal example.
* markdown-preview: six test packages and 281 passing tests.

Where practical, exercise additional odin-http examples and broader functional scenarios.
Repeat the complete standard library survey.
Aim to improve meaningfully on M7's 202 successfully checked directories.
Record newly supported packages, remaining blockers and any behavioral differences.
Do not modify the upstream projects or standard library to artificially achieve compatibility.
10. Preserve performance
M7 successfully preserved alpha.2's performance to within approximately 1% in compiler instruction counts on its representative workloads.
Ensure M7.5 retains these advantages.
Compare:

* Alpha.2.
* M7.
* M7.5.
* Official Odin `-o:none`.
* Official Odin `-o:minimal`.

Measure:

* Compilation time.
* Instructions retired.
* Peak RSS.
* Native code generation overhead.
* Generated executable performance.
* Machine code size.
* Real-world project build performance.

Repeat the 12 representative runtime workloads where meaningful, including wall-clock measurements.
Add representative SIMD benchmarks and compare equivalent C workloads against Apple Clang where appropriate.
Use the established methodology, preferably on AC power.
Repeat unusually noisy measurement batches.
Pay particular attention to preserving the existing real-world results:

* OLS: approximately 445 ms compilation and 134 MiB peak RSS.
* odin-http minimal example: approximately 184 ms compilation and 56 MiB peak RSS.

These are baseline measurements, not rigid release thresholds.
Clearly explain any performance trade-offs introduced by improved correctness or compatibility.
Do not begin a broad optimization milestone.
11. Complete verification
Run targeted tests throughout development.
Expand the existing structure-aware fuzzer to cover SIMD, new type behavior and the corrected frontend semantics.
Strengthen concurrency tests where practical.
Before publishing alpha.3, run the complete verification suite against the exact final release candidate.
Include:

* Formatting and Clippy.
* Rust tests in every supported feature configuration.
* Complete differential corpus.
* Official Odin differential generators.
* Native-baseline comparisons.
* Cranelift comparisons.
* OIR interpreter comparisons where applicable.
* Forced home-sharing tests.
* Far-branch stress tests.
* ABI tests.
* SIMD C interoperability tests.
* Layout verification.
* Structure-aware fuzzing.
* Mutation fuzzing.
* Instruction encoding verification.
* Standard library smoke tests.
* Full standard library survey.
* Upstream 375-target sweep.
* Real-world project tests.

Ensure the forced-home-sharing verification covers the final corpus rather than an earlier subset.
Reconcile the M7 report's corpus count discrepancies.
Record precisely which source revision was tested.
If release-blocking fixes modify the candidate after verification, reverify the affected components and run the complete final profile before publication.
Do not weaken existing tests or classify failed tests as successful.
12. Final audit — maximum 30 minutes
Conduct a comprehensive, risk-based final audit of M7.5, including documenting its findings, within a maximum of 30 minutes of wall-clock time.
Parallel read-only reviewers may be used where beneficial.
Prioritize:

* SIMD semantics and foreign ABI correctness.
* Atomic operations and memory ordering.
* Visibility enforcement.
* Constant-expression correctness.
* Dynamic arrays.
* Structure-of-arrays behavior.
* Compiler invariants.
* OIR verification.
* Native backend register allocation.
* Memory layout.
* Test runner correctness.
* Silent miscompilations.
* Compiler crashes and hangs.
* Benchmark fairness.
* Codebase census accuracy.
* Public documentation accuracy.
* Repository privacy and licensing.

Record:

* Actual elapsed time.
* Areas examined.
* Checks performed.
* Findings and severity.
* Areas not examined.
* Corrective actions.

Resolve confirmed release-blocking issues and reverify affected components.
Pay particular attention to code modified after earlier audits.
Do not claim that a time-limited AI-assisted audit establishes complete correctness.
13. Documentation
Update:

* README.md.
* RESEARCH.md.
* VERIFYING.md.
* REVIEW-GUIDE.md.
* CHANGELOG.md.
* ROADMAP.md.
* docs/CODEBASE-CENSUS.md.
* docs/INVARIANTS.md.
* docs/DECISIONS.md.
* Native backend documentation.
* Compatibility matrix.
* Known limitations.
* Benchmark methodology.
* Installation instructions.
* Alpha.3 release notes.

Clearly communicate:

* Current real-world project support.
* Standard library coverage.
* SIMD support.
* Actual compiler source size.
* Remaining unsupported language features.
* Existing correctness limitations.
* Performance advantages and methodological caveats.
* AI-assisted development disclosure.

Avoid excessive marketing language.
Do not claim Vili is a complete replacement for official Odin.
14. Scope boundaries
M7.5 is a compatibility and assurance milestone, with SIMD as its principal new language feature.
Do not begin:

* Incremental compilation.
* Broad parallel compilation.
* Persistent compilation caching.
* A full global optimizer.
* Comprehensive Objective-C interoperability.
* Matrix implementation.
* Additional platform support.
* A custom linker.
* Major unrelated architectural redesigns.

Static and shared library output modes may remain deferred unless a small, correct implementation is necessary for the selected compatibility work.
Continue using Vili's original native ARM64 backend.
Do not introduce LLVM as a native backend dependency.
Keep Cranelift optional for development and verification.
15. Final M7.5 report
Produce a complete M7.5 report containing:

1. Initial baseline.
2. Correctness issues resolved.
3. SIMD implementation and ABI verification.
4. Remaining unsupported SIMD functionality.
5. Standard library compatibility improvements.
6. Real-world project results.
7. Upstream test results.
8. Test runner improvements.
9. Compiler invariants enforced.
10. Maintainability findings resolved.
11. Complete codebase census.
12. Compilation performance.
13. Generated executable performance.
14. Memory consumption.
15. Independent reproducibility results.
16. Complete verification results.
17. Final audit findings.
18. Remaining limitations.
19. Release readiness.
20. Recommendations for M8 and later milestones.

Store reproducible scripts and sanitized raw results under the appropriate M7.5 directory.
Preserve all historical evidence.
16. Commit M7 and M7.5
Once implementation, verification and the final audit are complete:

* Review the complete diff.
* Sanitize new research evidence.
* Scan for accidental secrets and personal machine information.
* Exclude private files, caches and generated build artifacts.
* Commit the completed M7 and M7.5 work using meaningful commits.
* Preserve existing public Git history.
* Update version metadata to `0.1.0-alpha.3`.
* Push to the existing GitHub repository.
* Verify all relevant GitHub Actions workflows, including the new differential and release jobs.

Do not force-push or rewrite public Git history.
Resolve CI failures before publication.
17. Publish v0.1.0-alpha.3
Build the release archive from the final committed revision using the existing release infrastructure.
Requirements:

* Native Apple Silicon macOS executable.
* Native-only release without LLVM or Cranelift dependencies.
* Unmodified, pinned upstream Odin runtime and standard library.
* Apache 2.0 license.
* Applicable third-party notices.
* Correct version and Git revision reporting.
* Updated documentation.
* SHA-256 checksums.
* Clean-directory installation verification.

Expected archive:
`vili-0.1.0-alpha.3-arm64-macos.tar.gz`
Verify the installed release can build and exercise the supported real-world projects.
Once the final checks and GitHub Actions pass:

* Create the `v0.1.0-alpha.3` Git tag.
* Publish the GitHub release as a pre-release.
* Upload the release archive and checksum file.
* Include concise, technically accurate release notes.
* Verify the downloadable assets against their local checksums.

Do not publish if a known release-blocking correctness, privacy or licensing issue remains.
18. Completion
Provide:

* Final M7.5 report.
* Codebase census summary.
* Actual production compiler source line count.
* SIMD compatibility summary.
* Standard library compatibility results.
* Real-world project results.
* Performance assessment.
* Verification and audit results.
* Commit hashes.
* GitHub Actions status.
* Published alpha.3 release URL.
* Remaining limitations.

Stop after completing M7.5 and publishing alpha.3.
Do not begin M8 without my explicit instructions.
Prioritize correctness, maintainability, practical compatibility and independently verifiable engineering evidence over feature counts or development speed.
