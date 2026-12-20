# Vili documentation

## Current documents

These describe Vili as it is now, and are kept up to date.

| Document | Contents |
|---|---|
| [../README.md](../README.md) | Overview, building, usage, testing, performance summary |
| [ARCHITECTURE.md](ARCHITECTURE.md) | How the compiler is organized: pipeline, crates, modules, testing oracles |
| [NATIVE-BACKEND.md](NATIVE-BACKEND.md) | The original AArch64 backend: encoder, register assignment, frames, Mach-O |
| [ABI.md](ABI.md) | Calling conventions (Odin and the Apple arm64 C ABI), including the deliberate differences from the official compiler |
| [OIR-MEMORY.md](OIR-MEMORY.md) | The memory model of Vili's intermediate representation |
| [SIMD.md](SIMD.md) | SIMD support matrix, how vectors are lowered, vector performance |
| [INVARIANTS.md](INVARIANTS.md) | What each compiler stage guarantees, and where it is checked |
| [DECISIONS.md](DECISIONS.md) | Architectural decisions, from the repository's own records |
| [CODEBASE-CENSUS.md](CODEBASE-CENSUS.md) | What the repository's lines are, by category, language and component |
| [../RESEARCH.md](../RESEARCH.md), [../VERIFYING.md](../VERIFYING.md), [../REVIEW-GUIDE.md](../REVIEW-GUIDE.md) | Research record and evidence index; reproducing the results; a guide for reviewers |
| [BENCHMARKS.md](BENCHMARKS.md) | Benchmark methodology and current results |
| [PROVENANCE.md](PROVENANCE.md) | Where every part of the repository comes from, its licence, and what programs built by Vili contain |
| [release/RELEASE-NOTES.md](release/RELEASE-NOTES.md) | Release notes for 0.1.0-alpha.3 |
| [release/INSTALL.md](release/INSTALL.md) | Installing a release archive |
| [release/COMPATIBILITY.md](release/COMPATIBILITY.md) | Measured compatibility: standard library, upstream tests, real projects, command line |
| [release/KNOWN-LIMITATIONS.md](release/KNOWN-LIMITATIONS.md) | Everything known not to work |
| [../CONTRIBUTING.md](../CONTRIBUTING.md), [../SECURITY.md](../SECURITY.md), [../ROADMAP.md](../ROADMAP.md) | Contributing, reporting security problems, milestones |
| [../CHANGELOG.md](../CHANGELOG.md) | Changes per release |

`release/notices.sh` generates the third-party notices from the release build's dependency graph. They are shipped in release archives as `share/doc/vili/THIRD-PARTY-NOTICES.txt`.

## Historical record

Vili was developed in milestones. Each milestone directory keeps its brief, reports, scripts and raw measurements **as recorded at the time**: their numbers and statements describe the compiler at that milestone, not today. Later corrections are added as notes, never by rewriting. Milestones M0–M2 predate the name Vili and use the working name `odinc`.

| Milestone | Reports |
|---|---|
| M0: benchmarks of the official compiler | [m0/report/M0-report.md](../m0/report/M0-report.md) |
| M1: minimal end-to-end compiler | [m1/report/M1-report.md](../m1/report/M1-report.md), [M1-PROGRESS.md](M1-PROGRESS.md), [M1-SUBSET.md](M1-SUBSET.md) |
| M2: original native backend, Gate B | [m2/report/M2-GateB-report.md](../m2/report/M2-GateB-report.md), [M2-PROGRESS.md](M2-PROGRESS.md) |
| M3: type system, memory, ABI | [m3/report/M3A-report.md](../m3/report/M3A-report.md), [m3/report/M3-report.md](../m3/report/M3-report.md), [M3A-PROGRESS.md](M3A-PROGRESS.md), [M3B-PROGRESS.md](M3B-PROGRESS.md) |
| M4: the unmodified `base:runtime` | [m4/report/M4-report.md](../m4/report/M4-report.md), [M4-PROGRESS.md](M4-PROGRESS.md) |
| M5: standard library | [m5/report/M5-report.md](../m5/report/M5-report.md), [m5/report/M5-AUDIT.md](../m5/report/M5-AUDIT.md) |
| M5.5: stabilization, release preparation, final hardening | [m5.5/report/M5.5-COMPLETE-REPORT.md](../m5.5/report/M5.5-COMPLETE-REPORT.md) (complete), with the detailed reports beside it |
| M6: native backend optimization, comparison with official Odin, Cranelift and Apple Clang | [m6/report/M6-report.md](../m6/report/M6-report.md) (with an M6.5 correction note at the top), [m6/report/M6-AUDIT.md](../m6/report/M6-AUDIT.md) |
| M6.5: compile latency, code generation follow-up, alpha 2 | [m6.5/report/M6.5-report.md](../m6.5/report/M6.5-report.md), [m6.5/report/M6.5-AUDIT.md](../m6.5/report/M6.5-AUDIT.md) |
| M7: real-world compatibility, engineering assurance | [m7/report/M7-report.md](../m7/report/M7-report.md), [m7/report/M7-AUDIT.md](../m7/report/M7-AUDIT.md), [m7/report/WORKLOG.md](../m7/report/WORKLOG.md), [m7/report/MAINTAINABILITY-REVIEW.md](../m7/report/MAINTAINABILITY-REVIEW.md) |
| M7.5: compatibility hardening, SIMD, engineering assurance, alpha 3 | [m7.5/report/M7.5-report.md](../m7.5/report/M7.5-report.md), [m7.5/report/M7.5-AUDIT.md](../m7.5/report/M7.5-AUDIT.md), [m7.5/report/WORKLOG.md](../m7.5/report/WORKLOG.md), [m7.5/report/MAINTAINABILITY-RESOLUTION.md](../m7.5/report/MAINTAINABILITY-RESOLUTION.md) |

[INCREMENTAL-READINESS.md](INCREMENTAL-READINESS.md) records design notes for the planned incremental compilation.

The evidence files under each milestone's `results/` directory were sanitized for publication on 2026-12-16 (M6 and M6.5 results were written sanitized, with the home directory shown as `~`). Absolute paths of the development machine became `<repo>`, `<home>` and `<tmp>`, and a machine identifier became `<id>`. Nothing else was changed: `release/sanitize_evidence.py` checks every changed file to prove it. The unsanitized originals are kept privately.
