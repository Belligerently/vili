# M7 final audit

- **Time limit:** 30 minutes of wall-clock time, writing included (M7 brief).
- **Started:** 23:51:07 on 2026-12-19. **Findings and this record written:** by 00:01:26 on 2026-12-20, about 10 minutes.
- The fixes and their re-verification came during and after the audit, and are recorded here too.

**This is an internal, AI-assisted audit.** It is not an independent review and not a human review. A 30-minute audit cannot guarantee correctness: it samples the riskiest M7 changes and reports what it examined and what it did not.

**Format.** Three read-only reviewer agents ran in parallel, each with its own area and a 15-minute budget. They were told to:
- confirm every claimed defect with a program run by both compilers, or mark it as suspected;
- edit nothing and rebuild nothing.

They were given the code, not the author's conclusions. In addition, the author:
- ran the full verification profile (`scripts/verify.sh full`) from a fresh copy;
- scanned every publishable file for private data.

| Reviewer | Area |
|---|---|
| A | Native backend changes: atomics (all operations, sizes and orderings), `alloca` and the x28 frame base, fences and the cycle counter, `oir::opt` |
| B | Lowering of the M7 features: `bit_field`, `#soa`, array arithmetic and swizzles, big-endian enums and bit_sets, `expand_values`, dynamic array and map literals |
| C | Checker changes: accepted-invalid programs (atomic alignment, `#load` paths, constant folding, `#partial`, group resolution, `expand_values`, untyped conversions) and wrong rejections |

## Findings

| # | Severity | Finding | Status |
|---|---|---|---|
| 1 | **Release-blocking (silent miscompile)** | C. `soa_zip` with named arguments accepted the hint's struct when the names matched its fields in *any* order. The columns stay in argument order, so each column sat under the wrong field and type, and the program printed garbage. Official's checker accepts the same program; its LLVM backend then fails an assertion, so official builds nothing. | **Fixed.** The hint is taken only when the names come in its field order. Otherwise the result is the anonymous struct, and assigning it to `#soa[]S` is a type error. Test `soa_zip_hint_needs_field_order` (`crates/vili/tests/cli.rs`): no corpus test is possible, because official accepts the program at check time. |
| 2 | **Release-blocking (CI)** | Full profile, `frontend_only` step. The unit test `deepest_recursion_fits_the_stack` overflowed its 128 MiB stack in unoptimized builds. The interpreter's `exec` frame grew with M7's atomics and `alloca`, from about 2.1 KiB to about 7 KiB unoptimized. CI's native-only job runs this test unoptimized, so CI would have failed. | **Fixed.** `INTERP_STACK` is 256 MiB. Measured needs: 128–136 MiB unoptimized, 12–16 MiB optimized. Only touched pages become resident. The comment records the measurement. |
| 3 | Medium (compile failure, not wrong code) | A. `intrinsics.alloca(0, align)` with a constant 0 size failed in native fast mode with an encoding error. The zero register went into `add` (immediate), where register 31 means sp. | **Fixed** (`use_g_nz`). Test runtime/198 (native and native-baseline; Cranelift refuses `alloca`). |
| 4 | Low (missing diagnostic) | C. The atomic alignment check looked through `cast` and `auto_cast` but not `transmute`. Upstream's `Ast_TypeCast` covers both. A misaligned `atomic_load(transmute(^u32)&x[1])` was accepted. It ran correctly on this Mac, since M-series cores tolerate unaligned atomics. | **Fixed.** Test reject/m7_atomic_transmute_misaligned matches official. |
| 5 | Low (missing diagnostic) | C. Indexing a constant `#partial` enumerated array at an element its literal leaves out is accepted: Vili gives the zero value, while official reports "Cannot index a constant 'K' with index 0". | Open; recorded in KNOWN-LIMITATIONS. |
| 6 | Low (gap) | B. `for &v in` over an `#soa` array, and `#soa` pointers, are refused with `[unsupported]`. | Open; a clean refusal, recorded in KNOWN-LIMITATIONS. |
| 7 | Privacy | Author. Every publishable file was searched for the home path, the host name, the user's name and the email address. Benchmark raw files had contained the repository path; they were scrubbed and the harness now scrubs its own output. | **Clean** after the fix. |

## Examined and found correct

Each reviewer's programs gave output identical to official on the native backend, and on Cranelift where it supports the feature. The programs are kept in the session scratch directory, not committed.

- **Atomics:**
  - add, sub, and, nand, or, xor, exchange, strong and weak CAS, load and store;
  - sizes 1, 2, 4 and 8, signed and unsigned, every ordering;
  - float, pointer and bool atomics;
  - register pressure around atomics;
  - a 4-thread contention test.
- **Fences and counters:** the `dmb` and `isb` choices; the `mrs` encodings, which `otool` disassembles correctly.
- **`alloca`:** alignments 16 to 4096, in loops, in recursion, with stack arguments, and under register pressure. The x28 prologue and epilogue order was checked by reading.
- **`oir::opt`:** only operand traversal changed; atomic slots count as escaped.
- **`bit_field`:** signed, bool and enum fields; fields crossing bytes; backings from `u16` to `u128` and byte arrays; compound assignment through pointers.
- **`#soa`:** fixed, slice and dynamic arrays; `append_soa` and `resize_soa`; `soa_zip` and `soa_unzip` in field order; `#reverse` loops.
- **Array arithmetic and swizzles:** aliasing swizzle assignments, and side effects evaluated once.
- **Big-endian enums and bit_sets:** through casts, maps, `any` and enumerated arrays.
- **`expand_values`:** self-assignment, and an rvalue argument evaluated once.
- **Dynamic literals:** evaluation order, repeated map keys.
- **Checker:** atomic alignment through packed and over-aligned paths; `#load` path forms; constant folding of endian types and enum arithmetic; group resolution (the new diagnosis runs only after no member matched).

## Not examined

- Weak-memory behaviour beyond one contention test, such as litmus tests.
- Compact unwind when only the (x27, x28) pair is saved.
- `alloca` in a function whose frame needs the far-offset path.
- Most of `check/intrinsics.rs` (about 900 new lines) beyond atomics.
- The diffs of `poly.rs`, `decl.rs`, `convert.rs`, `maps.rs` and `orexpr.rs`.
- The or-else multi-value lowering and the type-assertion changes.
- `[dynamic; N]T`.
- Documentation claims, beyond what the author checked while writing them.
- Release packaging: M7 does not release.

## Re-verification after the fixes

These checks ran after all four fixes:

- the full corpus;
- `cargo test --release --workspace`;
- clippy in the three CI configurations;
- the unoptimized frontend-only and native-only test builds.

The M7 report, section 11, has the results.

## Note added after the audit (2026-12-20)

The audit above is unchanged. After it, the 375-target sweep of upstream tests and projects
found two more silent miscompilations:
- `string16` constants were built from UTF-8;
- after a `return` in a nested block, later code used the caller's `context`.

Both predate M7. The sweep also found:
- one M7 regression: nested struct broadcast was refused;
- one wrong rejection: `#+private file` was not honoured.

None of these was in the code paths the reviewers examined. All four are fixed and tested
([M7 report §7](M7-report.md)). This is a reminder of the audit's limits: in the time
allowed, it examined selected paths and nothing else.
