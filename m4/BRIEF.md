# M4 brief (received 2026-12-14)

A verbatim copy of the M4 instructions, kept here so the milestone can be checked against them.

---

Vili — M3 Acceptance and M4: Official Runtime Compatibility

Objective
M3 is accepted based on the reported results.
Proceed with M4. The primary objective is to compile and use the pinned official Odin `base:runtime` without modifying its source code.
Vili remains an independent Rust-based Odin compiler, targeting Apple Silicon macOS, with its original native backend as the default.

1. Preserve M3
Review the completed implementation, M3 reports, verification results and outstanding limitations.
Preserve the M3 checkpoint and all benchmark evidence.
Correct the M3 report's comparison that conflates M2's 12.9× backend speedup against Cranelift with end-to-end compilation performance against official Odin.
Do not commit or push changes without explicit approval.

2. Architectural preparation
Address the technical debt that directly obstructs runtime compatibility:
* Make lowering fallible rather than allowing unsupported cases to become internal panics.
* Modularize `lower.rs` where beneficial.
* Investigate the M3B scalar frontend regression, particularly allocations during call lowering.
* Prepare file-relative source spans and stable package identities where appropriate.
Retain the 2 GiB type-size limit for now.
Retain the documented recursive-type divergence unless runtime compatibility requires resolving it.
Do not turn M4 into another broad frontend optimization milestone.

3. Runtime prerequisites
Inspect the pinned upstream runtime and determine its actual compiler requirements.
Implement the necessary language features, including where required:
* Multi-package imports and collections.
* Conditional compilation and platform-specific file selection.
* `when`, `#config` and `#defined`.
* Global initialization and initialization ordering.
* `@(init)` and `@(fini)`.
* Procedure types, procedure values and indirect calls.
* `any` and runtime type information.
* Basic polymorphism.
* `cstring` variables and results.
* Rune iteration.
* Required memory, atomic and platform-specific operations.
Use the actual upstream runtime to determine priorities and dependencies rather than treating this list as exhaustive.
Implement additional language functionality only where justified by the M4 objective.

4. Runtime integration
Compile the original `base:runtime` sources using Vili.
Replace the temporary subset-mode entry point and null context pointer with upstream-compatible runtime initialization.
Implement the required:
* Program startup and shutdown.
* Real Odin context initialization.
* Runtime type information.
* Allocator integration.
* Runtime-backed bounds checks.
* Assertion and panic behavior.
* Global initialization.
* Runtime procedure calls.
Do not substitute a simplified custom runtime, silently stub required functionality or modify upstream source files to manufacture compatibility.
Do not rely on LLVM or Cranelift to generate machine code for the native compilation path.
Continue using Apple's system linker.
Preserve the existing subset mode for regression testing where useful.

5. Correctness and performance
Maintain the established differential testing approach.
Extend the tests as new features are implemented, including:
* Multi-package resolution.
* Runtime initialization.
* Context behavior.
* Procedure values and callbacks.
* Allocator operations.
* Type information.
* Runtime errors and bounds checks.
* Existing scalar and aggregate functionality.
Complete the previously deferred checker semantic-output comparison using the official compiler's `-export-semantics` facility where applicable.
Preserve Cranelift as an independent testing backend. Document any temporary oracle limitations.
Re-run representative M2 and M3 benchmarks and introduce runtime-inclusive comparisons.
Distinguish equivalent compilation work from subset comparisons.
Investigate significant performance regressions, but prioritize correct runtime compatibility over arbitrary speed targets.
Prepare minimal independent reproducers for the reported upstream ABI defects. Do not submit them upstream without approval.

6. M4 acceptance criteria
M4 is successful when:
* Vili compiles the pinned, unmodified official runtime using its native backend.
* A representative Odin program successfully executes with real runtime initialization and context.
* The native-only compiler remains independent of LLVM and Cranelift.
* Runtime-backed operations behave correctly against the official compiler.
* Existing supported functionality continues to pass regression tests.
* Remaining limitations are explicitly documented.
If full runtime compatibility cannot be achieved within the milestone, report the exact blockers rather than declaring premature success.

7. Scope
Do not begin M5 or attempt full `core:` standard library compatibility.
Defer extensive optimizing-backend work, complete incremental compilation, DWARF, additional target platforms and unrelated developer tooling.
Use your engineering judgment regarding architecture, implementation order and testing depth.
Preserve provenance and required license notices.
Do not perform privileged operations, install unapproved system tooling, publish code or change repository visibility.

8. Final report
Produce an M4 report covering:
* Runtime compatibility achieved.
* New language features.
* Architectural changes.
* Runtime initialization and context.
* Testing and correctness results.
* Compilation speed and memory consumption.
* Remaining incompatibilities.
* Deviations and unresolved blockers.
* Recommendations for M5.
Include reproducible evidence and distinguish measurements from estimates.
Stop after M4 for review.
Prioritize compatibility, correctness, simplicity and maintainability.
