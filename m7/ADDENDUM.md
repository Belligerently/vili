M7 Addendum — Engineering Assurance and Reproducibility

In addition to M7's compatibility objectives, improve Vili's technical credibility, maintainability and independently verifiable correctness.

The objective is not to conceal AI involvement. It is to ensure that Vili meets credible software-engineering standards regardless of how its code was produced.

1. Independent reproducibility

Create a documented verification workflow that an external developer can execute from a fresh clone.

Provide straightforward commands to:

- Build Vili from source.
- Obtain and verify the pinned official Odin compiler.
- Run the regression corpus.
- Run differential tests.
- Reproduce representative benchmarks.
- Build and test a supported real-world project.

Avoid undocumented assumptions about the original development machine.

Provide a quick verification profile and a comprehensive verification profile.

Document hardware requirements, dependencies, expected outputs, approximate execution times and known limitations.

Verify the workflow from a clean checkout.

2. Strengthen correctness testing

Investigate structure-aware differential fuzzing capable of generating valid and semantically interesting Odin programs.

Prioritize:

- Polymorphism.
- Aggregate types.
- Aliasing.
- Control flow.
- Type conversions.
- Dynamic arrays.
- Atomic operations.
- Foreign-function interfaces.
- Compile-time evaluation.
- Native backend register allocation.

Use official Odin as the primary independent language oracle.

Do not count agreement between Vili's native and Cranelift backends as independent proof of frontend correctness, since they share frontend and lowering components.

Generate both valid and intentionally invalid programs.

Where practical, automatically minimize failing inputs to small, readable reproductions.

Preserve failing seeds and add confirmed defects to the regression corpus.

Do not allow fuzzing infrastructure to overshadow M7's primary compatibility work.

3. Compiler invariants and architectural decisions

Document the important correctness invariants of:

- Type checking.
- Type layouts.
- Polymorphic instantiation.
- OIR.
- Native code generation.
- Register allocation.
- Stack allocation.
- ABI handling.

Explain why significant architectural decisions were made, what alternatives were considered and what trade-offs were accepted.

Where practical, enforce critical invariants through assertions, verifiers and tests.

Documentation must reflect the actual implementation, not an idealized description of it.

4. Maintainability review

Review the components substantially modified during M7.

Identify:

- Unnecessarily complicated implementations.
- Duplicate logic.
- Dead or unreachable code.
- Unused abstractions.
- Project-specific workarounds.
- Incorrect or outdated comments.
- Unjustified unsafe Rust.
- Unchecked assumptions.
- Unnecessary allocations.
- Weak error handling.

Simplify confirmed problems without introducing unrelated architectural rewrites.

Prioritize readable, maintainable implementations that external contributors can understand and review.

Document remaining technical debt honestly.

5. Continuous integration

Ensure the repository has automated checks covering:

- Formatting and Clippy.
- Rust unit and integration tests.
- Native-only compiler builds.
- Representative Odin regression tests.
- Standard library smoke tests.
- At least one supported real-world project, where practical.
- Release packaging and installation.

Keep expensive fuzzing and comprehensive verification manually triggered or scheduled where appropriate.

Make verification failures visible and reproducible.

Do not weaken checks merely to obtain passing CI results.

6. Benchmark transparency

Make every major public performance claim traceable to:

- The compiler revision.
- The source workload.
- The benchmark command.
- Compiler flags.
- Hardware and operating system.
- Raw measurements.
- Correctness verification.
- Relevant methodological limitations.

Report unfavorable results alongside favorable ones.

For real-world projects, distinguish full semantic checking, on-demand checking, code generation and linking where measurable.

Do not claim general superiority based solely on synthetic workloads.

7. External review readiness

Prepare a concise technical review guide for experienced compiler developers.

Identify:

- The most important source directories.
- High-risk compiler components.
- Current correctness assumptions.
- Known weaknesses.
- Previously discovered miscompilations.
- Reproduction instructions.
- Areas where external technical review would be especially valuable.

Encourage independent review and reproduction.

Do not present internal AI-assisted audits as independent human reviews.

8. AI transparency

Add a concise disclosure explaining that Vili is developed with substantial AI assistance.

Clarify the roles of project direction, architectural decisions, implementation, automated verification and technical review.

Do not exaggerate the extent of human review.

Establish contribution expectations that apply regardless of whether code was written manually or with AI assistance:

- Contributors should understand and be able to explain their proposed changes.
- Changes need appropriate tests.
- Performance claims require reproducible evidence.
- Correctness and maintainability take precedence over development speed.

Apply these expectations to Vili's own development.

9. Final assessment

Include a section in the M7 report explaining:

- What external developers can independently reproduce.
- Improvements to correctness verification.
- Significant technical debt resolved.
- Remaining assurance gaps.
- Areas that would benefit from independent human review.
- Any unresolved limitations of the testing infrastructure.

Integrate this work into M7 without adding another major milestone or extending the final audit beyond its existing 30-minute limit.
