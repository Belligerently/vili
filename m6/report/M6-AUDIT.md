# M6 final audit

**Window:** started 2026-12-17 12:30:17, on the frozen M6 candidate (code complete; benchmarks
running). Limit: 30 minutes of wall-clock time, writing included. End time and elapsed time
are at the bottom.

**Method.** Three read-only reviewers in parallel, each time-boxed (12–15 minutes), each told
not to build or run anything (a benchmark was running), each given a separate area and a list
of concrete risks to check, and asked for findings with a failing scenario and a severity:

| Reviewer | Area |
|---|---|
| A | `crates/oir/src/opt.rs` (the whole cleanup pass, including `read_before_write`) against the IR definitions, the verifier and the interpreter |
| B | `crates/codegen_native/src/func.rs`, `lib.rs`, `enc.rs` M6 changes: caller-saved homes and liveness, alias/coalesce rules, cold calls, branch relaxation, stack probes, stack-argument addressing, `UMulHi`, two-result C calls, unused slots |
| C | Lowering (`unless` → `unreachable`, checked against every runtime check procedure in the pinned upstream runtime; `UMulHi` for `u128`), `--emit-oir-opt`, difftest changes, whether any test was weakened, and the documentation claims |

I checked one item myself: OIR has no terminator with successors other than `Jump` and `Br`
(`crates/oir/src/lib.rs` `Term`), so both new dataflow analyses see every edge.

## Findings

| # | Severity | Finding | Status |
|---|---|---|---|
| 1 | **Release-blocking (miscompile)** | Found independently by B and C. The cold-call rule (`func.rs`, function pre-pass) treated *every* call in a block ending in `unreachable` as non-returning. A block that ends after a call to a `-> !` procedure (`lower/call.rs`) can contain earlier calls that do return, e.g. `fmt.eprintln(...); os.exit(code)`. In a function with no other calls, locals then got caller-saved homes (x9–x11) and were read clobbered after the returning call (including the context pointer, which is a local). | **Fixed.** Only the last call of such a block is cold, and only if no local is read after it (the block has no successors, so this is safe even if that call returns). Regression test `a_returning_call_before_a_diverging_one_is_not_cold` (`crates/codegen_native/tests/limits.rs`) builds exactly this shape and checks the exit status; it fails without the fix (status 5 instead of 21) and passes with it. |
| 2 | Possible crash (debug builds only) | A: `opt.rs` address folding added two `i64` offsets with `+`; a huge constant index makes it overflow, which panics with overflow checks on. Release builds wrap, and the result is correct modulo 2^64. | **Fixed** (`wrapping_add`). |
| 3 | Nit | A: a comment claimed facts are "disjoint by construction"; they need not be. The code already gives up on overlap. | Comment fixed. |
| 4 | Nit | A: the `dst != src` check in copy expansion compares value ids, not addresses; it only skips a no-op self-copy. | Left as is (harmless). |
| 5 | Nit | B: two doc comments became detached (`is_tls_addr`, `PROBE_MIN`). C: `unless`'s doc carried `runtime_check`'s description and the obsolete "lowering continues after it". C: the `limits.rs` header still said branch overflow is an error. | Fixed. |
| 6 | Nit | B: when branch relaxation retries, the early return skips handing scratch buffers back (allocations only). An out-of-range *unconditional* `b` (±128 MiB) reports "too large for the far-branch layout". | Left; noted as a limitation. |
| 7 | Nit | C: the `ARCHITECTURE.md` line count for `crates/oir` was low (~3,250; actual ~3,480). The `NATIVE-BACKEND.md` status note pointed at the M6 report before it existed. | Count fixed; the report now exists. |
| 8 | Nit | C: the `encval` encoder-fuzz change shifts the random draws, so pre-M6 seeds no longer reproduce the same instruction sequences. | Noted. |
| 9 | Nit | C: `UMulHi` is not in the commutative set, so `umulhi 0, x` is not folded (missed fold only). | Left. |

**Confirmed correct by the reviewers** (summarised): escape analysis covers every way a slot
address can leave the block-local tracking; stale-fact killing on every write to a private
slot; type punning limited to exact types and ptr↔i64; copy expansion correct with overlap;
constant folding uses the interpreter's own evaluators and never folds a trapping division;
constant-local rematerialization excludes parameters and thread-local addresses and relies on
`read_before_write`, which handles same-block reads, loops and entry-block predecessors; the
only `bl`/`blr` emission sites are calls and the TLS thunk, all counted as call points; the
alias/coalesce rules close the "dead local, live value" hole; the stack probe touches every
page top-down before `sub sp` with x16/x17 free; branch relaxation only rewrites label
branches; `umulh` encoding and narrow-width lowering; the two-result C call fix; every caller
of `unless` matches the runtime check's own failure condition, so each failure call really
diverges; no existing test was weakened.

## Coverage and limitations

- Not covered by any reviewer: `assign_args_into`/sret ordering behind the "AT is free"
  comments for stack arguments (covered instead by the `large_stack_argument_areas` execution
  test), the Cranelift `umulhi` mapping beyond a reading, the difftest generators in depth,
  and the bench scripts.
- Reviewers read code; they did not run it. The fixes were verified by the regression test
  above, the unit tests, and the full verification suite run after the audit
  (`m6/results/verification/`).
- A 30-minute audit finds the defects it happens to look for; it does not establish
  correctness. Finding 1 was a real miscompile on error paths that the corpus and the random
  differential tests had not exercised.

## Time

Started 12:30:17, ended 12:36:50: **6 min 33 s** elapsed, within the 30-minute limit. This
includes the three reviews (about 3, 4 and 5 minutes of reviewer time, run in parallel),
the fixes, the regression test, re-running the unit tests and lints, and writing this
record. The full verification suite on the fixed candidate ran after the window.
