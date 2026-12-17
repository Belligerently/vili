# M5.5 final release hardening: report

Date: 2026-12-16. Brief: `m5.5/HARDENING-BRIEF.md`. Nothing has been committed, pushed or published. The repository is still private.

## Verdict: READY WITH LIMITATIONS

Vili 0.1.0-alpha.1 is ready as an **alpha** for Apple Silicon macOS, with the limitations listed in `docs/release/KNOWN-LIMITATIONS.md`. Three conditions:

- **The licence must be chosen first.** The archive contains no licence of Vili's own (R-60).
- **The evidence paths must be decided** before the repository becomes public (R-75).
- **Vili compiles a subset of Odin.** Most real projects stop at a named unsupported feature (`[dynamic; N]`, `#soa`, `#load`, atomics, …). None of the evaluations found wrong output among the programs Vili does build.

This is not a proof of correctness. The audit was limited to 30 minutes, and the tests cover what they cover.

## 1. Issues resolved

| Issue | Fix | Regression tests (all checked against the official compiler) |
|---|---|---|
| **R-73 missing diagnostics** (5 kinds) | Duplicate constant `switch` cases of every kind; global `when` cycles (ambiguous, contradictory, unique); upstream's 100-level nesting limit, reported at the official position; `return` after `or_break`/`or_continue`/`or_else`; one-variant `#no_nil` unions | `reject/m55h_duplicate_case_*` (5), `m55h_when_cycle_*` (3), `m55h_nesting_limit_*` (2), `m55h_missing_return_or_break*` (3), `m55h_no_nil_*` (2); `run/328`, `run/329`; `runtime/117`, `118`; `parser.rs` and `limits.rs` updated to the official limit |
| **R-72 wrong rejections**: 9 of 14 fixed | `using` fields in struct literals; `$T` in default values; multi-value calls filling struct literals; cycles through procedure bodies; implicit selectors with polymorphic records; untyped constants to complex and quaternion types; constant broadcast to enumerated arrays of `distinct` types; `foreign` blocks naming a library declared in a later `when`; `^Derived` for `$T/^Base` through `using`. Two of the nine now stop at an explicit `[unsupported]`. | `runtime/119`–`125`, `127`; `run/330`, `331`; `reject/m55h_struct_literal_multi_*` (3), `m55h_using_literal_*` (2), `m55h_union_broadcast_ambiguous`, `m55h_poly_using_subtype_unrelated`, `m55h_foreign_lib_alias_not_lib`, `m55h_distinct_constraint_*` (2) |
| **`ODIN_TEST`** is false under `vili test` | `vili test` builds a test entry point like upstream's, with `ODIN_TEST` true | `cli.rs` `odin_test_is_true_under_test` |
| **R-76** `@(extra_linker_flags)` ignored | Passed to the linker, split at whitespace with no shell; shell quoting refused as `[unsupported]` | `cli.rs` `extra_linker_flags_reach_the_linker` |
| **Audit F-1** (data loss) | `-out:` naming a source file or a linked object is refused, as the official compiler does | `cli.rs` `output_never_overwrites_an_input` |
| **Audit F-2** | Relative `foreign import` paths resolve against the declaring file's directory; they are passed as `./PATH`, so they are never read as clang options | `cli.rs` `foreign_paths_are_relative_to_the_declaring_file` (with a decoy library) |
| **Audit F-3** (silent wrong value) | Raw strings in CRLF files no longer keep `\r` | `runtime/126_m55h_crlf_raw_strings` (kept CRLF by `.gitattributes`) |
| **Audit F-4** | Array literals with too few values, and bare elements in enumerated array literals, are rejected; empty literals are still accepted | `reject/m55h_array_literal_too_few`, `m55h_enum_array_literal_*` (2); `runtime/128_m55h_empty_array_literals` |
| **Audit F-12** | `release/build.sh` refuses to delete a directory that is not earlier release output | checked by hand |
| `--timings -` wrote a file named `-` | Now writes to standard output | (CLI help) |
| CI ordering | The pinned Odin libraries are fetched before the tests that need them | the workflow, run locally from a clean export (`m5.5/scripts/ci_local.py`) |
| Documentation | README speed claim now 1.05–1.63×; the `@(disabled)` miscompilation found in M5.5 is now named, not "no evaluation found…"; SECURITY, notices and provenance wording; 4 broken links | link check: 0 broken in 56 Markdown files |

**Total new tests.** 44 corpus programs (`tests/odin/*/m55h_*` and the runtime and run tests above) and 4 CLI tests. The corpus now has 450 programs.

**Found by my own verification** (each fixed with a test above):
- the `distinct` regression, found by real-world run 5;
- the empty-literal regression of the F-4 fix, found by the standard-library survey;
- a 6 ms-per-build slowdown from the F-1 fix, found by the benchmark counts.

## 2. Remaining limitations, and why they are acceptable for an alpha

None of these produces wrong code. Each is a refusal with a diagnostic, an accepted invalid program, or a documented difference.

- **Unsupported language features**, each reported as `[unsupported]`: `[dynamic; N]`, `#soa`, `#load`, matrices, `bit_field`, atomics intrinsics, Objective-C, `asm`, dynamic literals and others. These are what stop the real projects.
- **5 wrong rejections from `tests/issues`:**
  - 7260 (comparing constant literals);
  - `type_info_variant_shim`;
  - 7430 and 7502 (local types used before their declaration);
  - 7566.
- **3 more wrong rejections found by the audit:**
  - multi-value calls in array literals;
  - a union with several array variants that fit a constant;
  - `'\uD800'`.
- **Missing diagnostics still known:**
  - non-constant indexing of constant arrays;
  - unhandled enumerated-array cases without `#partial`;
  - `T(7) / 2` defaults;
  - non-`.odin` input files.
- **One error per run** (official: up to 36).
- **Limits:**
  - procedures of about 1 MiB of code are refused (no long-branch fallback);
  - no stack probing for frames over a page;
  - types up to 2 GiB.
- **`vili test`** stops at a panicking test (exit 133).
- **Reproducibility** is verified on this machine only.

These are acceptable for an alpha that says what it does not support: every gap is either refused explicitly or listed.

## 3. Verification

| Check | Result |
|---|---|
| `m3/verify.sh` on the final sources (fmt; Clippy and tests in every configuration; native-only binary; corpus; generators; ABI; OIR; encoder; unwind; fuzz; layout; oirmem; sem; bench-check) | **status 0**, 30 of 30 steps ok (22:08–22:22; logs `m5.5/results/suites/verify-hardening/`) |
| Corpus | 450/450 (run, abi, reject, unsupported, runtime) |
| Random and differential | gen 2100/2100; oir 500/500; oirmem 200/200; layout 300/300 (27,105 probes); sem 300/300; fuzz 60,000 inputs with 0 failures; encoder 3 × about 28,700 instructions against `llvm-mc` with 0 failures |
| Standard library: whole-package check of 272 `core` directories | identical to step 6: 74 complete, 0 wrong rejections, 0 internal errors |
| Real-world run 6 (375 targets) | 0 wrong outputs, crashes or link failures; 0 missing diagnostics (was 5); 5 wrong rejections (was 14); 48 upstream test packages pass (was 41); **no target worse than run 4** |
| Native backend without LLVM or Cranelift | the release binary links only `libSystem`; backends `native` and `native-baseline`; cranelift refused |
| CI workflow, run locally from a clean export | **all steps passed** (fmt, Clippy and tests in 3 configurations, native-only dependency graph, native and runtime smoke tests) |
| Installed archive, in a minimal environment | `version`, `run`, `build`, `test` (`ODIN_TEST` true), `check` all work; output overwrite refused |
| Hangs | none: every corpus, generator and real-world run finished within its timeout |

## 4. Performance

**Compiler.** Medians of 5 runs of the release-candidate benchmark programs, on the release candidate, against the previous RC's recorded `summary.json`:

| Program | previous RC (M instr) | final RC (M instr) | change | peak RSS previous → final (MiB) | official -o:none / final |
|---|---:|---:|---:|---:|---:|
| H1 | 658 | 676 | +2.7% | 41.5 → 41.5 | 7.7× |
| p01 | 689 | 695 | +1.0% | 41.5 → 41.5 | 7.7× |
| p02 | 673 | 691 | +2.8% | 41.5 → 41.4 | 7.7× |
| p03 | 855 | 871 | +1.8% | 46.5 → 46.0 | 7.8× |
| p04 | 660 | 678 | +2.6% | 41.6 → 41.5 | 7.7× |
| p06 | 675 | 721 | +6.8% | 41.7 → 41.6 | 7.6× |
| p08 | 656 | 677 | +3.2% | 41.5 → 41.5 | 7.7× |
| p09 | 746 | 768 | +2.9% | 42.6 → 42.3 | 7.8× |
| p10 | 663 | 682 | +2.9% | 41.4 → 41.4 | 7.8× |
| p11 | 688 | 704 | +2.3% | 41.7 → 41.5 | 7.8× |
| p12 | 682 | 699 | +2.6% | 41.4 → 41.5 | 7.7× |

**Compiler instructions: +2.9% on average** (+1.0% to +6.8%), about 1–2 ms per build. This is the cost of the new checks: `when`-cycle search, duplicate-case and termination analysis, and nesting depth tracking. Vili still uses 7.6–7.8× fewer instructions than official `-o:none`. Results: `m5.5/results/bench-hardening/official/summary.json`. The recorded RC results are untouched.

- **Peak memory** is unchanged (41–46 MiB; official 290–323 MiB).
- **Generated code:** H1, p08, p10 and p12 produce identical machine code. The other seven differ by one 16-byte copy of `context.allocator` per `make`/`delete` call, from the per-instance default-argument fix (R-72, 4578). Executable sizes are identical.
- **Run time:** retired instructions on the run-time workloads RS1–RS3 changed by −0.07%, +0.05% and +0.47%. No wall-clock matrix was repeated, as the brief asked.

## 5. Privacy

See `PRIVACY-REVIEW.md` (P-1 to P-10).

- **Paths.** 1,425 evidence files record this machine's home path; 1,126 of them are already committed. The originals are unchanged. Sanitized copies are prepared in `work/sanitized-evidence/` (manifest with both checksums).
- **No secrets.** There are no credentials, e-mail addresses, host names or binaries in the repository.
- **The release archive** contains no evidence. Each build scans it for private paths and names.

## 6. Final audit

`FINAL-AUDIT.md`: 2026-12-16 21:14:02 to 21:24:20, **10 minutes 18 seconds**. Coverage:
- six parallel reviewers covering 15 areas;
- 80 or more differential probe programs.

Findings:
- **4 release-blocking defects** (F-1 to F-3, F-12) and one set of missing diagnostics (F-4), all fixed with tests;
- **documentation overstatements**, corrected;
- **10 non-blocking findings**, documented.

The unexamined areas are listed. Two of the audit's fixes introduced defects of their own; the verification afterwards found and fixed both (see that document).

## 7. Release archive

| File | SHA-256 |
|---|---|
| `vili-0.1.0-alpha.1-arm64-macos.tar.gz` (7,049,295 bytes, 2,091 entries) | `81b115b91277571b305e633e4e54ee51d400404138572eb4631f30197430b7ec` |
| `vili-0.1.0-alpha.1-arm64-macos/bin/vili` | `736320dcf10dbfeb87a9f7b29eb10b44fbbbd9b3910b7618c949d945e875cb36` |

These replace the earlier RC: archive `1f3772c3…`, binary `0a952aa6…`. The version string records the source as `934026588b21+uncommitted-<hash>`, because the work is not committed.

`release/build.sh` builds it twice from clean and compares; two runs of that script gave identical `SHA256SUMS`. Only `libSystem` is linked. The archive contains `NOTICES.txt`, the Odin zlib licence for the bundled libraries, `PROVENANCE.md`, and the release documents. Local only: `work/release/`.

## 8. Decisions for you

1. **Licence** (R-60): required before any public release.
2. **Evidence paths** (R-75): before making the repository public, either keep the evidence as recorded, or use the sanitized copies. The 1,126 committed files would also need the Git history rewritten. Not done without your approval.
3. **Repository housekeeping:**
   - remove the stray committed file `-` (P-4)?
   - should commit authorship keep your real name (P-5)?
4. **Commit** the M5 and M5.5 work (all uncommitted), and **push** so that CI can run on GitHub (`workflow_dispatch`).
5. Standing items: R-61 (upstream reproducers), R-62 (2 GiB limit), R-63 (M7/M9 design), R-64 (nightly fuzzing), R-65 (re-check observed semantics on each upstream pin).
