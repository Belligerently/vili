# Security policy

Vili is experimental, pre-alpha software. It has not been audited or hardened. Do not use it in security-sensitive settings or on untrusted input that you would not run yourself.

## Reporting a problem

Report suspected vulnerabilities privately to the repository owner through GitHub. Do not open a public issue. Include the input that triggers the problem, the command used, and the observed and expected behaviour.

## What counts as a security issue

- **Compiler crashes or hangs on any input.** The frontend has documented nesting and size limits; going past them must produce a diagnostic, not a crash.
- **Miscompilation.** The produced executable behaves differently from the official Odin compiler's on a program inside the supported subset. This is treated as a correctness bug of the highest priority.
- **Memory-safety bugs in the compiler.** These should not occur:
  - Vili is written in safe Rust. `unsafe` is denied workspace-wide.
  - The only exceptions are a few documented calls into the macOS C library in `crates/vili/src/sys.rs`, and a counting allocator in the `difftest` test harness.

## Scope notes

- `vili build` runs `clang`, which runs Apple `ld`, to link executables. Vili does not download or execute any other external code.
- Programs compiled by Vili run without the Odin runtime (subset mode) and without bounds checks, because the supported subset has no indexing.
