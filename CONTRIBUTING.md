# Contributing to Vili

Vili is alpha software. **No license has been chosen yet, so outside contributions cannot be accepted for now.** Bug reports are welcome once the project is public; see "Reporting bugs" below. This file also describes how work on the project is done.

## Reporting bugs

A useful report contains:
- `vili --version` and `sw_vers` output;
- the smallest program that shows the problem, and the exact command;
- what Vili did (its full output) and what the official Odin compiler `dev-2026-12` does with the same program.

Wrong output from an executable that Vili built (a *miscompilation*) is the most serious kind of bug: please say so in the title. Report security problems privately instead (see [SECURITY.md](SECURITY.md)). An `[unsupported]` error is a known gap, not a bug (see [docs/release/KNOWN-LIMITATIONS.md](docs/release/KNOWN-LIMITATIONS.md)), but reports of which missing features matter to you are useful.

## Workflow

- Work happens in approved milestones (see [ROADMAP.md](ROADMAP.md)). Changes outside the current milestone's scope need approval first.
- Keep changes small and reviewable. Do not mix behaviour changes with renames or formatting.
- Record decisions and deviations in the milestone's progress log under `docs/`.

## Before committing

Run, from the repository root:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p vili -p oir -p codegen_native --no-default-features --features vili/native
cargo test -p vili -p oir --no-default-features
```

If the change can affect compiler output, also run the differential suite. It needs the official Odin release binary; see [README.md](README.md#testing).

```sh
cargo build --release
./target/release/difftest corpus
bash m2/verify.sh
```

## Correctness rules

- Every supported language feature needs differential coverage against the pinned official compiler (`dev-2026-12`, `709b1cf`). Corpus programs go in `tests/odin/`, and the random generators in `crates/difftest` should be extended to cover the feature.
- Every new machine instruction form must be validated against `llvm-mc` and `clang` (`difftest enc`).
- Anything Vili does not implement must be rejected with an `unsupported` diagnostic. Never compile it on a best-effort basis.
- A bug fix comes with a regression test.
- Backend selection is always explicit: no silent fallback between backends.

## Code rules

- `unsafe` is denied workspace-wide. An exception needs a local `#[allow(unsafe_code)]` with a `SAFETY:` comment, and must be listed in the M2 report. `codegen_native` forbids `unsafe` entirely.
- No LLVM, Cranelift or external assembler on the native backend's production path.
- New dependencies need a reason and a license compatible with the project. Record them in [docs/PROVENANCE.md](docs/PROVENANCE.md).
- Do not copy code from upstream Odin or any other project without checking its license and recording it in `docs/PROVENANCE.md`. Behaviour mirrored from upstream is cited at the implementation site.
- Formatting follows `rustfmt.toml` (max width 160).

## Benchmarks and evidence

- Never edit or delete recorded measurements under any milestone's `results/` directory. Add new runs alongside them.
- A performance claim needs a reproducible command, the raw data, and the configuration it ran under.

## AI assistance

Most of Vili has been written with AI assistance (Claude, via Claude Code). Treat AI-written changes like any other: the tests, the differential checks and review decide whether they are correct.
