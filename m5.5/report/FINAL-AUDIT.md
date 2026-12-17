# M5.5 final hardening: time-limited audit

Started 2026-12-16 21:14:02, ended 21:24:20: **10 minutes 18 seconds** of wall-clock time, including fixing four defects and this write-up. The budget was 30 minutes.

**Method.** Six read-only reviewers ran in parallel, in two waves of 10–12 minutes each. Each covered a group of areas and tested its hypotheses against the pinned official compiler. Meanwhile I ran direct probes. Every finding reported here was reproduced by me before it was accepted or fixed.

**Comparison.** The previous audit (M5.5 step 11) took under 2 minutes. This one used about 10 minutes of wall-clock time, about 13.5 minutes of reviewer time across six parallel reviewers (77–249 s each), and 80 or more differential probe programs.

**This audit does not establish that Vili is correct.** It covered the areas below for a short time each. It found real defects, which suggests more remain.

## Areas examined and checks performed

| Area | Checks | Result |
|---|---|---|
| Lexer, parser | numeric literal forms (`_`, 0x/0o/0b/0z/0h, hex floats, 128-bit), escapes, raw and triple strings, nested and unterminated comments and strings, BOM, `#+` tags, semicolon insertion, **CRLF sources**, nesting limits | **F-3** (CRLF raw strings) fixed; F-8 noted |
| Checker, types, constants | 21 constant-folding cases (division by zero, huge or negative shifts, typed overflow, f16/f32 rounding, `1e400`); huge array counts and sizes; enum overflow; struct literals (multi-value fill, `using` fields, `#raw_union`); **array literals** | **F-4** fixed; F-5, F-7 noted |
| Polymorphism | `InstDefault` per instance; `pointee_subtype` with non-zero `using` offsets; `[^]Derived` to `[^]Base`; polymorphic defaults | F-6 noted (lenient) |
| Global `when` cycles | contradictory and false cycles; 2^k trials | F-5 noted (slow on adversarial input) |
| OIR lowering, verification | complex and quaternion equality in structs and arrays (−0.0, NaN, f16); `using` field offsets; multi-value struct fills; self-referencing literals | no defect |
| Native ARM64: instruction selection, register allocation, encoding | immediate, shift and offset range checks; branch ranges; 3,000 locals; 5,000-case switch; frames up to 2.4 MB; offsets above 64 KiB; 33 values live across a call | no wrong code; F-9 (large procedures) noted |
| ABI, aggregates | 3/12/13-byte structs, HFAs (f16/f32/f64, 4 and 5 members), stack-passed HFAs, i8/u16 extension, variadic `printf` with more than 8 arguments, `div`/`ldiv`, `qsort` callbacks, 13 aggregate Odin arguments, 4-tuple returns | all match official on 3 backends |
| Bounds checks, memory operations | 14 indexing and slicing forms; strings; dynamic arrays; negative indices; division by zero; overlapping `copy`; shifts by 0–200; `min(i64)/-1` | all match official (messages, positions, exit status) |
| Mach-O, linking | relocation types (page/pageoff, GOT, TLV, branch, absolute); compact unwind encoding; thread-local arrays; `system:` libraries; **relative `foreign import` paths**; `extra_linker_flags` | **F-2** fixed; F-10 noted |
| CLI, filesystem safety | **`-out:` naming a source file**; non-`.odin` input; output is a directory; empty, binary and invalid UTF-8 files; missing files; spaces and unicode in paths; missing `clang`; argument and exit-status forwarding; temporary files | **F-1** fixed; F-11 noted |
| Test runner | failing test (exit 1); panicking test; `ODIN_TEST`; cleanups | matches documented behaviour |
| Diagnostics | ten unsupported features (atomics, `#soa`, matrix, `#load`, `asm`, `bit_field`, `[dynamic; N]`, Objective-C, dynamic literals, SIMD) | each gives `[unsupported]` or is implemented (SIMD output matches) |
| Packaging, install | `release/build.sh` output handling; reproducibility; private-data scan; installed archive in a minimal environment | **F-12** fixed; F-13 noted |
| Privacy, provenance | notices wording; registry lookup; PROVENANCE table; Odin licence year | wording fixed (F-14) |
| CI | workflow coverage; step order on a clean checkout | fixed before the audit (the Odin clone came after the tests); validated locally |
| Documentation, benchmark claims | headline benchmark figures against `summary.json`; real-world counts against the TSV; affiliation and "open source" wording; licence statements | **F-15** fixed |

## Findings

**Fixed, with regression tests** (re-verified after each fix):

- **F-1 (release-blocking: data loss).** `vili build|run X -out:<a source file>` replaced the source with the executable. The official compiler refuses. Vili now refuses any output path that is a source file of the program or a `foreign import` object. Test: `cli.rs` `output_never_overwrites_an_input`. Pre-existing (the previous RC had it).
- **F-2 (release-blocking: link failure, or a silently wrong library).** A relative `foreign import "lib.a"` in an *imported* package was resolved against the main input's directory. The program failed to link, or linked a same-named file next to the main file. It is now resolved against the declaring file's directory, as upstream does. Relative paths are passed as `./PATH`, so they are never read as clang options or `@` files. Test: `cli.rs` `foreign_paths_are_relative_to_the_declaring_file`, with a decoy archive. Pre-existing.
- **F-3 (release-blocking: wrong value, silent).** A raw string in a source file with CRLF line ends kept the `\r` (`len` 4 instead of 3). Upstream strips carriage returns from raw strings. Test: `runtime/126_m55h_crlf_raw_strings` (CRLF kept byte-exact by `.gitattributes`). Pre-existing.
- **F-4 (missing diagnostics).** Vili accepted three things the official compiler rejects at the literal: `[4]int{1, 2}`, enumerated array literals with bare elements, and too few of them. Tests: `reject/m55h_array_literal_too_few`, `m55h_enum_array_literal_bare`, `m55h_enum_array_literal_too_few`. Pre-existing.
- **F-12 (could delete user data).** `release/build.sh DIR` ran `rm -rf DIR` on any argument. It now refuses a non-empty directory that is not an earlier release output. Checked by hand.
- **F-14 (provenance wording).** The notices now say "no LLVM or Cranelift code generator". They name the standard library's `compiler_builtins` (Rust implementations of compiler-rt routines), and the crates.io registry lookup fails loudly.
- **F-15 (documentation).** The README said generated code was "comparable" to `-o:none`; it now gives the measured 1.05–1.63×. RELEASE-NOTES and COMPATIBILITY said no evaluation ever found a behavioural difference; they now name the `@(disabled)` miscompilation found and fixed in M5.5. SECURITY now says that `run`/`test` run the built executable. The M5.5 report gained a note pointing to the current state (`ODIN_TEST`, `extra_linker_flags`).

**Not fixed: documented limitations, none producing wrong code:**

- **F-5.** The global `when`-cycle search finds cycles syntactically, so identifiers inside a condition (field names, for example) can form false cycles. Each costs up to 256 re-checks. Adversarial input (32 cycles of 8) takes 4.4 s against the official compiler's 0.06 s. The verdicts were correct.
- **F-6.** A polymorphic default such as `x: T = T(7) / 2` is accepted (sensible values per instance). The official compiler rejects it.
- **F-7.** These are rejected although the official compiler accepts them:
  - a constant converted to a union of arrays where several array variants fit (the official compiler picks the closest);
  - multi-value calls inside array literals (`[5]int{0, 1, three()}`).
- **F-8.** The surrogate rune literal `'\uD800'` is rejected; the official compiler accepts it.
- **F-9.** A procedure of about 1 MiB or more of machine code fails with an explicit encoding error (conditional branches have no long-branch fallback). There is no wrong encoding. The official compiler took more than 3 minutes on the same 40k-line file.
- **F-10.** Frames larger than a page are not stack-probed. Very large frames (the limit is 16 MiB) could jump past the guard page. Not tested.
- **F-11.** A non-`.odin` file is accepted as input; the official compiler refuses. Since F-1, its default output can no longer overwrite it.
- **F-13.** Reproducibility is checked on one machine only. The archive's timestamps use the local time zone, and file modes depend on the umask.
- **F-4b.** Enumerated array literals with `field = value` elements that do not cover every case, without `#partial`, are still accepted. Vili's parser drops `#partial` on literals.
- `vili test` ends the whole run on a panicking test (exit 133; the official runner gives 1 and continues). Already documented.

## What remains unexamined

- Register pressure with spill-slot reuse beyond the probes; outgoing-argument areas over 4 KiB; symbol visibility (weak, private-extern).
- Real exception unwinding through Vili frames; `lldb` (blocked on this machine).
- Union and `bit_field` literals in depth; the `"""` string form beyond reading its code.
- A systematic grep of `unwrap`/`expect`/indexing in `check/` and `types/`.
- Checker recursion depth outside the parser's nesting limits.
- The OIR verifier's own completeness; the interpreter (it cannot run programs that print through `core:fmt`).
- `--keep-obj` edge cases, collection path traversal, `--emit-oir` to special files.
- PROVENANCE §2 (the per-crate table) against `Cargo.lock`; the `macOS 11` minimum claim; whether every integration test skips cleanly without `llvm-mc` or the official binary.
- Fuzzing beyond the fixed-seed runs of `m3/verify.sh`.

Probe programs: written to a local scratch directory and not kept.

After the audit, the whole verification was repeated on the fixed sources (see `HARDENING-REPORT.md`).

## After the audit: two of its fixes needed fixing

The verification after the audit found that two of the audit's own fixes had introduced new defects. Neither reached a published build.

- **The F-4 fix rejected the empty literal `[E]int{}`.** The official compiler accepts it, and so did Vili before the fix. The new count check also applied to literals with no elements. Found by the standard-library survey (`core/unicode/tools/ucd` moved from "unsupported" to "error"). Fixed so the count rules apply only to literals with elements. Test: `runtime/128_m55h_empty_array_literals`. After the fix the survey matches step 6 exactly.
- **The F-1 fix made every build about 6 ms slower** (+15% compiler instructions on every benchmark program). It canonicalized the path of every source file, about 200 runtime and `core` files even for hello world, to compare each with the output path. The benchmark instruction counts found it; the generated code was byte-identical. The check now runs only when the output already exists, and compares device and inode with one `stat` per input.

The run-5 regression (`distinct` copies and `$T/Record`) came from the earlier R-72 work, not from the audit; see `REALWORLD.md`.
