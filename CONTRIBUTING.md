# Contributing to Vili

Thank you for your interest in Vili. It is alpha software: bug reports, in particular reports of miscompilations, are the most valuable contribution right now. Code contributions are welcome too.

By contributing, you agree that your contribution is licensed under the [Apache License, Version 2.0](LICENSE), the licence of the project, as section 5 of that licence describes. There is no separate contributor agreement.

## Reporting bugs

Open an issue using the matching template. A useful report contains:
- the output of `vili version` and of `sw_vers`;
- the smallest program that shows the problem, and the exact command;
- what Vili did (its full output);
- what the official Odin compiler `dev-2026-12` does with the same program.

**Miscompilations come first.** A miscompilation is an executable built by Vili that behaves differently from the official compiler's `-o:none` build of the same program. Use the *Miscompilation* template for these, even when the difference looks small.

An `[unsupported]` error is a known gap, not a bug (see [docs/release/KNOWN-LIMITATIONS.md](docs/release/KNOWN-LIMITATIONS.md)). Reports of which missing features matter to you are still useful: use the *Compatibility issue* template.

Report security problems privately instead (see [SECURITY.md](SECURITY.md)).

## Building and testing

See [README.md](README.md#building-from-source) to build Vili and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for how the compiler is organized. Before opening a pull request, run these from the repository root:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p vili -p oir -p codegen_native --no-default-features --features vili/native
cargo test -p vili -p oir --no-default-features
```

GitHub Actions runs the same checks on every pull request.

If the change can affect compiler output, also run the differential suites. They need the official Odin `dev-2026-12` release binary in `third_party/odin-release/` (see [m0/README.md](m0/README.md)) and, for the encoder check, `llvm-mc`.

```sh
cargo build --release
./target/release/difftest corpus
bash m3/verify.sh          # the full verification suite, about 15 minutes
```

## Pull requests

- **Discuss large changes in an issue first.** Larger features follow the milestones in [ROADMAP.md](ROADMAP.md).
- **Keep changes small and reviewable.** Do not mix behaviour changes with renames or formatting.
- **Describe what changed, why, and how it was tested.**

## Correctness rules

- **Differential coverage.** Every supported language feature needs differential coverage against the pinned official compiler (`dev-2026-12`, `709b1cf`). Corpus programs go in `tests/odin/`. Extend the random generators in `crates/difftest` to cover the feature where possible.
- **Encoder validation.** Every new machine-instruction form must be validated against `llvm-mc` and `clang` (`difftest enc`).
- **Reject what is not implemented.** Anything Vili does not implement must be rejected with an `[unsupported]` diagnostic, never compiled on a best-effort basis.
- **Regression tests.** A bug fix comes with a regression test.
- **No silent fallback.** Backend selection is always explicit; Vili never falls back to another backend silently.

## Code rules

- **`unsafe`.** It is denied workspace-wide. An exception needs a local `#[allow(unsafe_code)]` with a `SAFETY:` comment. `codegen_native` forbids `unsafe` entirely.
- **No external code generators.** No LLVM, Cranelift or external assembler on the native backend's path.
- **Dependencies.** A new dependency needs a reason and a licence compatible with Apache-2.0, and must be recorded in [docs/PROVENANCE.md](docs/PROVENANCE.md).
- **Copied code.** Do not copy code from the official Odin compiler or any other project without checking its licence and recording it in `docs/PROVENANCE.md`. Behaviour reimplemented from the official compiler is cited at the implementation site.
- **Formatting.** Code follows `rustfmt.toml` (maximum width 160).

## Benchmarks and evidence

- **Recorded measurements.** Do not edit or delete recorded measurements under a milestone's `results/` directory. Add new runs alongside them.
- **Performance claims.** A performance claim needs a reproducible command, the raw data and the configuration it ran under (see [docs/BENCHMARKS.md](docs/BENCHMARKS.md)).

## AI assistance

Most of Vili has been written with AI assistance (Claude, through Claude Code); see [README.md](README.md#development-with-ai-assistance) for who does what. The same expectations apply to every change, whether written by hand or with an AI tool, including the project's own:
- **Understand the change.** The author can explain what it does and why it is correct.
- **Tests.** A change comes with tests that would fail without it, and passes the differential suites.
- **Evidence for performance claims.** A reproducible command, the raw data and the configuration (see [docs/BENCHMARKS.md](docs/BENCHMARKS.md)).
- **Correctness and maintainability first.** They take precedence over development speed. A feature that cannot yet be implemented correctly is refused with `[unsupported]`.
- **Honest review claims.** An AI-assisted audit is described as such, never as an independent or human review.
