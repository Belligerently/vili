# M5.5 Final Release Hardening (owner's brief, received 2026-12-16 20:09 EST)

Saved verbatim from the owner's message.

M5.5 is accepted in principle. Before releasing v0.1.0-alpha.1, perform a final, focused stabilization pass addressing the remaining issues identified in the M5.5 report.
This is not M6 or a new feature-development milestone. Keep the changes targeted, avoid unnecessary architectural modifications, and preserve Vili's existing performance advantages.

## 1. Correctness and compatibility

* Fix the five remaining missing diagnostics (R-73) where Vili incorrectly accepts invalid Odin programs.
* Investigate and fix the 14 remaining incorrect rejections (R-72) wherever they can be resolved without implementing substantial new language features.
* Correct `ODIN_TEST` behavior under `vili test` to match the official Odin compiler.
* Implement `@(extra_linker_flags=...)` handling (R-76), or explicitly reject unsupported uses rather than silently ignoring them.
* Add regression tests for every corrected defect.
* Verify behavior against the pinned official Odin compiler.

Do not introduce major language features such as atomics, fixed-capacity dynamic arrays, SIMD or `#soa` during this pass.

## 2. Repository and privacy

Prepare the repository for eventual public visibility.

* Investigate the 1,381 evidence files containing local machine paths (R-75).
* Preserve original benchmark and verification evidence privately while preparing sanitized copies for public distribution where appropriate.
* Check tracked and untracked files for accidental exposure of credentials, usernames, email addresses, absolute personal paths, machine identifiers and private development configuration.
* Review `.gitignore` and ensure generated binaries, caches, checkpoints, temporary files and private evidence are excluded where appropriate.
* Fix all broken internal documentation links.
* Review the repository structure and ensure it is suitable for outside contributors.
* Do not delete original research evidence or rewrite Git history without approval.

## 3. CI and release preparation

* Review the GitHub Actions workflow for correctness, reproducibility and reasonable execution costs.
* Ensure CI covers formatting, Clippy, Rust tests, native-only builds and basic Odin compilation and execution.
* Verify the release build script and staged installation procedure.
* Verify third-party notices and upstream Odin provenance.
* Rebuild the release candidate after any source changes.
* Recheck reproducibility, archive checksums and native-only dependencies.
* Leave the license decision pending until I explicitly select one.

Do not push, publish, change repository visibility or create a GitHub release without my approval. If remote CI verification requires pushing changes, prepare and validate the workflow locally, then request approval.

## 4. Regression verification

Run the existing comprehensive verification suite against the final candidate.
Confirm that:

* All previously passing tests continue to pass.
* No known silent miscompilations remain.
* No previously resolved compiler crashes or hangs recur.
* Unsupported language features produce explicit diagnostics.
* The native backend continues to work independently of LLVM and Cranelift.
* Compilation performance and peak memory consumption have not materially regressed.

Use existing verification scripts wherever possible. Do not repeat the entire historical benchmark matrix unnecessarily.

## 5. Comprehensive final audit — maximum 30 minutes

After implementation and regression verification, conduct a fresh, risk-based audit of the final release candidate.
The audit, including writing its findings, must take no longer than 30 minutes of wall-clock time.
The previous M5.5 audit lasted less than two minutes and omitted several important compiler components. This audit should be substantially broader while respecting the time limit.
Examine:

* Lexer and parser.
* Semantic checker and type system.
* Polymorphic instantiation.
* OIR lowering and verification.
* Native ARM64 instruction selection and register allocation.
* ABI compliance and aggregate handling.
* Bounds checks and memory operations.
* Mach-O object generation and linking.
* CLI argument handling and filesystem safety.
* Test runner correctness.
* Error and unsupported-feature diagnostics.
* Release packaging and installation.
* Repository privacy and third-party provenance.
* CI configuration.
* Public documentation and benchmark claims.

Prioritize silent miscompilations, incorrect execution, compiler crashes, hangs, destructive filesystem behavior and misleading release claims.
Record which areas were examined, what checks were performed, what was found, what remains unexamined and the actual elapsed time.
Do not claim that a time-limited audit establishes complete correctness.
If the audit discovers a release-blocking issue, stop the release process, fix it with a regression test, and reverify the affected areas. Do not conceal findings to meet the time limit.

## 6. Final deliverables

Produce a concise final release-readiness report containing:

* Issues resolved and corresponding regression tests.
* Remaining limitations and why they are acceptable for an experimental alpha.
* Verification results.
* Any measurable performance changes.
* Repository privacy findings.
* Final audit results and duration.
* Release archive details and checksums.
* Outstanding decisions requiring my approval.
* A final verdict: READY, READY WITH LIMITATIONS, or NOT READY.

The objective is a credible, clean and honest first public release of Vili, not complete Odin compatibility.
Stop after completing this pass. Do not begin M6, commit, push, publish, or make the repository public without my explicit approval.
