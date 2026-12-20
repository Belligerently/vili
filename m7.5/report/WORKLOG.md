# M7.5 work log (raw notes for the report)

Running notes, written as work happens. The M7.5 report is written from these and the
results files; nothing here is a claim until it is checked there.

Started from `d960501` (M7, pushed; CI run 50591356687 green).

## Wrong rejections (the 15 left open by M7) and what they led to

| Target | M7 first error | M7.5 state |
|---|---|---|
| `core/archive/sevenz`, `core/archive/zip` | union compared with a converted variant | fixed |
| `core/compress` | implicit selector typed from context | fixed |
| `core/hash` | `#hash` of a non-literal constant | fixed (now checks; only "no entry point", as a test package) |
| `core/text/edit` | static local with a non-constant initializer | fixed (as above) |
| `core/runtime` (tests/core and tests/issues) | name declared later in the scope | that fixed; then `#soa[dynamic; N]`, `#unroll(N)` over a slice, `#soa` pointers, `soa_copy_from_slice`, 128-bit overflow intrinsics, `#soa` lanes (all fixed, below); now stops at a `using` statement (`#+feature using-stmt`), refused as unsupported |
| `core/fmt` | `#soa` literal with positional elements | that fixed, and `#soa[dynamic; N]`; now stops at complex constants (`7+3i`), then `matrix` (out of scope for M7.5) |
| `tests/internal` (`test_bit_set_array`) | 256-bit bit_set | fixed: 8/8 under `vili test` |
| `test_issue_7566` | constant aggregate polymorphic parameter | fixed (`Binding::Agg`) |
| `test_issue_type_info_variant_shim` | `Type_Info` variant shim | fixed 6/6 |
| `test_issue_7188` | field name form in a struct literal | fixed |
| `test_issue_7260`, `test_issue_2039` | — | only "Undefined entry point" (test packages) |
| `test_issue_7700` | constant `#soa` column selectors, aggregate record params, `$${...}` canonical names | deferred (large); documented |

Scratch copy of `tests/core/runtime` with the two `using` tests removed
(`test_soa_for_in_using`, `test_soa_pointer_using`): 59/59 pass under `vili test`.

## `#soa` pointers and `for &v in` over `#soa` (brief: language bugs)
- New `TypeKind::SoaPointer(soa type)`, core `SoaPointer`: `{data: ^S, index: int}`, 16/8,
  comparable with `==`/`!=`, has nil, `Type_Info_Soa_Pointer`, names `#soa ^S` (display) and
  `#soa^S` (canonical), `#soa ^S` parsed as the `#soa` directive on a pointer type.
- `&s[i]`, `p.f` (read/write within its column), `p^`, `p[j]` for array elements, `for v in p`
  (lanes), passing as a parameter.
- `for &v in s` over any `#soa` array: `v` has the element type and aliases the element in
  place (upstream `EntityFlag_SoaPtrField`), `&v` is an `#soa` pointer, `w := v` copies.
  First version made `v` an `#soa` pointer: `w := v; w.x += 1` then wrote the array
  (caught by comparing against official before it was kept).
- Diagnostics: `#soa ^[]int` (position and wording as upstream); `for &v in f()` of a
  non-addressable `#soa[N]T`.
- Tests: runtime/222, reject m75_soa_pointer_not_soa, m75_soa_for_ref_not_addressable.

## Silent miscompiles found by running upstream tests/core/runtime

Present in the M7 code (`d960501`, which added `#soa`), by inspection of its lowering: the
M7 binary was not rebuilt to reproduce them. alpha.2 had no `#soa` support.

1. `&s[i][j]` (an `#soa` element of an array type) pointed into a temporary copy of the
   element: writes through it were lost.
2. `for &v in s[i]` over such an element iterated a temporary copy: writes lost.
3. `for v in s[i]` read a snapshot: a write to a later lane during the loop was not seen
   (upstream reads each lane as its iteration starts, as for an ordinary array).
4. A gathered `#soa` element left the padding between fields uninitialized; padded structs
   compare bytewise (as upstream `is_type_simple_compare`), so `pop(&soa) == want` could be
   false for equal values.
- Plus an internal error: `soa[i].xy` (multi-lane swizzle of an `#soa` element).
- Fixes: lane places (`soa_lane_addr`: columns at a constant stride, inline or pointer),
  in-place lane loops (`for_in_soa_lanes`), `Place::SoaSwizzle` (gather, update, scatter),
  zeroed padding in `soa_load`.
- Tests: runtime/223 (all four, swizzles, `p[j]`, `for v in p`, `#reverse`, `[0]T` elements).

## `#soa[dynamic; N]T`
- `SoaKind::FixedDynamic = 4` (upstream `Fixed_Capacity_Dynamic`): columns `[N]T` inline, then
  `len: int`; `cap` is the constant `N`; literal checked as `[dynamic; N]T{..}` (fewer
  elements than N; `len` = highest index + 1); poly pattern `#soa[dynamic; $N]$E`; column
  selectors are slices of `len` (inline columns); slicing needs an addressable operand;
  `for` reads `len` live.
- `intrinsics.type_fixed_capacity_dynamic_array_len_offset` (also for `[dynamic; N]T`, which
  M7 listed as not done).
- `{}` literal of any `#soa` type (zero value; base:runtime `make_soa_dynamic_array_len_cap`).
- `intrinsics.soa_copy_from_slice`.
- Tests: runtime/225.

## Other fixes in this stretch
- `#unroll(N)`: the count is now kept and checked (constant integer 1..=1024, upstream's
  messages); with a count, slices, dynamic arrays and `[dynamic; N]T` are allowed; strings and
  enumerated arrays with a count are refused as upstream. Tests: reject m75_unroll_*.
- `value, expected: $T` with `T` bound by the first argument now accepts a second argument
  that broadcasts to `T` (`expect_value(t, soa[i], [2]u16{..})` with `T = [3][2]u16`).
- `overflow_add`/`overflow_sub`/`overflow_mul` on 128-bit integers ended in an internal
  error; now branch-free from 64-bit halves. Test: runtime/224 (grid of edge values, hashed,
  identical to official).

## Earlier in M7.5 (before this log was started; from the session record)
- Type_Info variant shim (type switch and type assertion on `^Type_Info` variants through
  the `variant` field); enum constant parameters (`is_constant_type` includes enums, a
  regression caught by the core:slice / core:mem/virtual corpus).
- Wide and array-backed bit_sets (`bit_set[E; [4]u64]` etc.): operations, comparisons,
  `in`, `card`, `~`, for-in, literals, globals, transmute folding. Tests: runtime/220, 221
  (moved from unsupported/018), unsupported m75_bit_set_array_big_endian, m75_bit_set_u128be,
  CLI test `for_in_array_backed_bit_set_matches_membership`. Official crashes on `for e in s`
  over array-backed sets, so that loop is checked by the CLI test against `in`.
- SIMD: V128 OIR + NEON for 16-byte vectors; all `simd_*` intrinsics; frint rounding; fma;
  crypto intrinsics expanded as scalar code; C ABI for `#simd` (HVA); Apple Clang fixtures
  (abi_simd).
- Diagnostics: privacy, deferred calls in ternaries, target-feature inlining, SIMD shift
  rules, constant parameter validity.
- Census script and docs/CODEBASE-CENSUS.md.

## SIMD, after the intrinsics (support matrix, diagnostics, NEON, benchmarks)
- `docs/SIMD.md`: support matrix. All 71 upstream `simd_*` intrinsics implemented (the other
  `simd_` names in `checker_builtin_procs.hpp` are markers, `simd_vector`, and x86-only).
- Missing diagnostics found while writing the matrix: `#simd` element types upstream
  refuses (endian-specific, 128-bit, enums, pointers) and lengths that are not a power of
  two or exceed 64 were accepted. Now refused with upstream's messages and positions.
  Tests: reject m75_simd_elem_{endian,u128,enum}, m75_simd_len_{not_pow2,too_big}.
- Wrong rejection: `simd_*` intrinsics on `f16` lanes were refused as a type mismatch
  (upstream accepts them). Vili's lane lowering has no f16 arithmetic, so they are now
  refused as `[unsupported]` after the operand checks (data-movement intrinsics and `+ - * /`
  operators on f16 vectors work). Test: unsupported m75_simd_f16_lanes.
- NEON: saturating add/sub (`sqadd`/`uqadd`/`sqsub`/`uqsub`, new OIR `VecOp`s), per-lane
  shifts (`ushl`/`sshl` with upstream's out-of-range rules built from and/cmhi/orr/neg/bic in
  OIR), lane insert (new OIR `VInsert`, `ins`) for 16-byte literals, `dup` for broadcasts,
  `ldr q`/`str q` for copies of 16-byte vectors. Encodings checked against Apple Clang 21
  (`clang -c`, `otool -t`) in `enc.rs` tests. Cranelift: `sadd_sat` etc., per-lane shifts
  lane by lane; interpreter: lane-wise definitions. Tests: runtime/226, 227 (all backends).
- Benchmark `m7.5/bench/simd/run.sh` (five kernels; every build prints the same checksums).
  First run: Vili 1.21x official -o:none overall, 2.63x on clamp+select, 3.56x on
  saturating add. Cause of the worst cases: 16-byte vectors built or copied with narrower
  stores and read back with one `ldr q` (store-forwarding stalls), plus lane-by-lane
  saturating arithmetic. After the changes above: 0.78x official -o:none overall; per
  kernel 0.29x (saxpy), 0.87x (dot), 0.63x (clamp+select), 0.82x (saturating add), 1.35x
  (vector shift + reduce_xor). `-o:speed` and Clang -O2 are 3-10x faster than either.

## `vili test` runner rework
- The generated runner (`loader.rs`, `TEST_RUNNER_TEMPLATE`) forks one process per test.
  A panic, failed assertion or signal fails that test and the run goes on. Signal handlers
  in the child honour `testing.expect_assert` / `expect_signal` with upstream's matching
  rules (`signal_handler_libc.odin`).
- Each test gets a tracking allocator. Leaks and bad frees are reported as warnings, or as
  failures with `ODIN_TEST_FAIL_ON_BAD_MEMORY`. Also implemented: expected failures, seeds,
  `ODIN_TEST_NAMES` (`name` or `package.name`) and `ODIN_TEST_LOG_LEVEL`.
- The runner may call `@(private)` test procedures (`check/scope.rs` `in_test_runner`).
- Tests declared inside `when` blocks are now collected (found by the sweep:
  tests/core/crypto collected none of its tests). `test_procs` walks both branches. A test
  in a branch whose condition is false is emitted as `t when #defined(t) else nil`, and the
  runner skips nil entries. CLI test fixture: `RUNNER_PKG` in `crates/vili/tests/cli.rs`.
  tests/core/crypto now runs 61/61, matching official.

## Smaller fixes
- An empty slice literal `[]T{}` is nil, as upstream (`lower.rs`); runtime/228.
- Cranelift backend: `memset` of an I8 value (dev backend only).
- `check/decl.rs` `constant_params`: a constant parameter whose type uses a name bound by an
  earlier parameter (`box: Box($T), $f: proc(^T)`, `$N: T`) no longer fails at the
  template with "Undeclared name". Runtime/230. Calls with a procedure as a constant
  parameter stay `[unsupported]`, with the M7 reason.
- Global and static `any` variables with a constant initializer (`g: any = 41`) hit an
  internal error. They now get a static holding the value at its default type, plus the
  `any` pointing at it (`lower/statics.rs`). Runtime/229. **KNOWN-LIMITATIONS was wrong
  here:** it said "Global `any` initializers ... holds its value in Vili; official crashes".
  alpha.2 hits an internal error on `g: any = 41`, and official prints 41. To be corrected
  with a note.
- A constant compound literal that stores a non-nil value in an `any` field is not a
  constant upstream: reject/m75_constant_literal_with_any_field. Official accepts a global
  of such a literal but prints garbage for the `any` field (an upstream defect; the case was
  dropped from runtime/229 and is recorded there).
- `infos := INFOS` (a constant slice) reached the static writer and caused an internal
  error. `static_foldable` now checks the constant's expression.
- A field of a constant `#soa` array used where a constant is required (`N ::
  STUFF.n[2]`): refused as `[unsupported]` with a reason (unsupported/m75_const_soa_field).
  It was reported as "not a constant".
- **Library `@(init, private="file")` procedures never ran.** Library packages resolve
  declarations lazily from roots (`@(init)`, `@(fini)`, `@(require)`, `@(export)`). The
  root scan looked at package scopes but not file scopes, so file-private `@(init)`
  procedures were never reached. core:image/jpeg's `init_zigzag_masks` is one, and without
  it progressive JPEG decoding was silently wrong (crc 4272450025 instead of 4111261246).
  Fixed in `check/decl.rs` pass 2. Runtime/231 encodes and decodes a progressive JPEG.

## Invariants (brief item 5)
- `docs/INVARIANTS.md` §9 is now a 13-row status table: enforcement, negative test,
  differential test and documentation for each formerly unchecked invariant.
- OIR verifier: call signatures, compare-exchange failure ordering, atomic types, and a
  per-function entry point (`verify_func_of`). Interpreter: misaligned atomic addresses
  trap. Native backend: optimized OIR is re-verified in debug builds or with
  `VILI_VERIFY_OPT=1`. `param_locations` asserts. ABI `check_locations` with a test over
  4000 random signatures. Polymorphic instances: `instance_bindings` / `check_instance_key`.

## Real-world sweep (375 targets), run 1, and the harness
- Harness fixes (`m7.5/scripts/realworld.sh`, header documents each):
  - tests/issues targets run from `tests/issues/build`, as upstream's script does. Run
    from the repository root they left `pr_7848*.cbor/json` files in `third_party/odin`;
    those were removed and upstream is clean again.
  - `-define:ODIN_TEST_FANCY=false` only when the flags do not already set it (duplicate
    defines made official reject split_globals).
  - Exit 142 is classified `vili-timeout`.
  - Official's output was read through a process substitution twice, so the second read
    (its number of failed tests) always saw nothing and recorded 0. The M7 report put three
    such differences down to the harness missing official's count. The combined output is
    now a file.
  - Each target runs from the root of its repository, and test executables are written to
    that working directory (ols's tests look for `builtin` next to the executable).
- `m7.5/scripts/realworld_compare.py`: per-target comparison of two result files.
- Run 1 (`realworld-m75-run1.tsv`, binary from before the fixes in this section) against
  M7: 123 → 148 targets agree with official. 41 targets changed category.
  - All 5 rejects→unsupported moves are legitimate: each M7 wrong rejection was fixed and
    the target now reaches a genuinely missing feature (`type_enum_is_contiguous`, a `3i`
    complex constant, a `using` statement, matrices).
  - Every other mismatch in run 1 was investigated and is fixed above, now unsupported with
    a correct reason, or a harness problem.
  - soa_column_escape and atomic_access remain `vili-accepts`. Vili has no escape analysis:
    `return &x` and `return a[:]` of a local are accepted where official rejects. Nor does
    it have `-vet-atomic-access`. Both go in KNOWN-LIMITATIONS as missing diagnostics.

## Maintainability items and two defects found while closing them
- See `m7.5/report/MAINTAINABILITY-RESOLUTION.md`. All 17 open items have a status:
  - fixed: MR-07, 08, 09, 10, 11, 13, 14, 16, 21, 22, 23, 24, 25, 26, 28 and 31 (checker
    limits);
  - partly fixed: MR-12.
- MR-12 led to a missing diagnostic. Names promoted by `using` fields must be unique in the
  struct (upstream `populate_using_entity_scope`), and Vili accepted clashes. Three reject
  tests cover it.
- The stdlib survey re-run found a regression from the `constant_params` fix: `$T/[]$E`
  did not declare `E` for later parameters, so core:slice was rejected. Fixed in
  `poly_names`; runtime/232. The sweep-1 binary had this regression.
- Survey check run with the fixed binary (scratch, before the final run): 233 packages
  check with both compilers, against 202 at the end of M7.
- Re-checking the known-limitations list against the current compiler found an internal
  error introduced earlier in M7.5 (`check/constagg.rs`, constant aggregate folding; never
  released). Reading a union element of a constant aggregate (`CS[0].u`, `UA[1]`) attached
  the element's constant to an operand of the union type, and lowering could not make a
  scalar of it. alpha.2 handled these. Such elements are now read from the constant's data
  (runtime/233). Upstream still treats them as constants for one check, so a type assertion
  on one is refused as upstream refuses it; Vili had no constant check on type assertions
  at all (reject/m75_type_assertion_on_constant_union_element).
- The same re-check found these fixed since the M7 list was written: indexing a constant
  `#partial` enumerated array at a missing element (an M7 audit open item), multi-value
  calls inside array literals, constant compound literals holding procedures, and static
  locals initialized from constants.

## Fuzzer extension
- `difftest m7fuzz` has a new snippet kind, `m75types`:
  - `#simd` vectors of every integer lane type through operators and intrinsics: saturating
    arithmetic, per-lane shifts, compare and select, shuffle, lane rotation and reversal,
    extract/replace and reductions;
  - `f32` vectors;
  - a 256-bit bit_set;
  - `#soa` pointers and `for &v in` over `#soa`;
  - `[dynamic; N]`;
  - constant aggregates with union elements.
- It also has four more `--invalid` mistakes: names clashing through `using`, a type
  assertion on a constant union element, a `#simd` length that is not a power of two, and
  `#simd` of `u128`.
- First runs: 20/20 valid and 60/60 invalid programs agree with official.

## Real-world sweep, run 2
- Binary: the snapshot `vili-sweep2`. It predates the constant-union fix and the
  evaluation-order fix below.
- Results (`m7.5/results/realworld/realworld-m75-run2.tsv`): 375 targets; no side-effect
  files; `third_party/odin` and the four corpus repositories clean afterwards.
- Harness defect: `vili: more than one input path` (several input packages, a documented
  refusal) fell through to `vili-rejects` with an empty detail. This affected the three
  `test_pr_7848/pkg_b` check targets.
  - The classifier now treats it as `vili-option`, and a failure without an error line
    records the first line of output (`m7.5/scripts/realworld.sh`, header note).
  - The three targets were re-run with the fixed script
    (`realworld-m75-run2-7848-rerun.tsv`) and substituted into
    `realworld-m75-final.tsv`. The original run-2 file is kept unchanged.
- Against M7's final sweep:
  - agreeing with official: 123 → 154;
  - `vili-rejects` 15 → 0, `vili-ice` 3 → 0, `tests-differ` 5 → 0;
  - `vili-accepts` 2 → 2. test_issue_5105_5569 is now diagnosed. The two still accepted
    are test_issue_soa_column_escape (no escape analysis) and test_issue_atomic_access (no
    atomic-access analysis); both are in KNOWN-LIMITATIONS.
- Against run 1: agreeing 148 → 154; the two run-1 `vili-rejects` are now named unsupported
  features (constant `#soa` field folding; procedures as constant parameters).

## Two intrinsics, then a silent miscompilation (assignment evaluation order)
- `tests/core/compress` stopped at `intrinsics.type_enum_is_contiguous`, then at
  `type_core_type`, both reached by `core:math/rand` `choice_enum`. Both are implemented
  as upstream defines them (`check_builtin.cpp`, `core_type`); runtime/234 and
  reject/m75_type_enum_is_contiguous_not_enum.
- Its tests then ran for the first time: 27 failed against official's 20.
  - The LZ4 test inputs differed: `data[i + int(next(g) % u32(n))] = u8(next(g))`.
  - Official (`lb_build_assign_stmt`) builds every target's address first: index
    expressions, map keys, pointers returned by calls, left to right. Then it evaluates the
    values, then stores. For `op=` it takes the address, then the value, then loads.
  - Vili evaluated the values first. A silent miscompilation for any assignment whose two
    sides both have side effects.
  - The stored M3, M4 and M5 builds give the same wrong result. M3 was the first milestone
    with arrays.
- Fix: `lower/stmt.rs`; `Lower::hold_place` and `unhold_place` in `lower.rs`.
  - The target's place is computed first, and its address is saved to a pooled local.
  - The local is read back only if evaluating the value changed the current block. The
    first attempt used `has_cf`, a heuristic written for target expressions. It misses
    right-hand sides that branch, which crashed PPMd tests (signal 11).
  - Otherwise the local is never read and `oir::opt` removes the save.
- An intermediate version of the multi-target path dropped `keep`, the copy of every value
  before the stores. Aggregate values are references to memory, so `a, b = b, a` on
  structs went wrong. The corpus (735/735) and 60 fuzz programs did not catch it. PPMd did:
  output 3981 bytes, decompression `Size_Mismatch`. A bisect switch (temporary, removed)
  ruled out the `=` and `op=` paths first.
- runtime/235 covers the order for arrays, maps, pointers returned by calls, fields,
  compound assignment, multi-target and multi-value assignment, values that branch
  (ternary, `or_else`, `or_return`), bit_fields, `#soa` and swizzles. It also covers
  aggregate swaps.
- After the fix: corpus 735/735 on every backend and the interpreter; 60/60 fuzz programs;
  `tests/core/compress` agrees with official (279 tests, the same 20 failing with both;
  those read files under `tests/core/assets/` that are not downloaded, for example
  `ZIP/deflate64_vector_7zip.bin`).
- This touches every assignment, so sweep, projects, survey and performance all have to
  be measured again on the release candidate.

## Final survey, first pass, and three more intrinsics
- Survey with the evaluation-order fix (`vili-rc1`):
  - 234 directories check with both compilers;
  - 23 stop at an unsupported feature, 14 fail with both, 1 unsupported where official
    fails too;
  - 0 wrong rejections;
  - all 65 `crypto` directories check. The 32 changes since M7's final survey are all
    directories that became ok.
- `core/simd` stopped at `intrinsics.fused_mul_add`. That is a general intrinsic, not one of
  the 71 `simd_*`. It is implemented now, with upstream's pairwise conversion order for
  untyped operands, so `fused_mul_add(1.5, 2, f64(x))` is a mismatch as upstream. Scalars
  call libc `fma`/`fmaf`; vectors go lane by lane. `sqrt` of float `#simd` vectors too
  (lane by lane). runtime/236 picks inputs where fused and separate rounding differ;
  reject/m75_fused_mul_add_untyped_left_over.
- `core/math/linalg` stopped at `intrinsics.type_elem_type`, implemented as upstream (its
  14 cases are in runtime/234). The package now stops at `outer_product`, a matrix
  intrinsic.
- The survey is re-run on the release candidate below.

## Benchmarks: why `__text` shrank
- The regress run shows M7.5's `__text` at 0.83–0.84× of M7's on the nine M6 workloads
  and 0.97× on RS1–RS3, with the same program instructions.
- Per-symbol sizes of `loops` (M7 against M7.5) explain it. The same 86 functions are
  present; the four that differ by more than a few bytes are runtime procedures written
  with `#simd`:
  - `chacha8rand_refill_simd128`: 7168 → 4152 bytes;
  - `memory_equal`: 1680 → 696;
  - `memory_compare`: 972 → 472;
  - `memory_compare_zero`: 908 → 444.
  M7.5 lowers 16-byte vector operations to NEON instructions instead of lane loops.
- `main`, `write_string`, `write_i64` and `memory_block_dealloc` grew by 4–20 bytes. This is
  consistent with the assignment-order fix holding a target's address in a local.

## Final audit (16:45–16:57) and its fixes
- Record: `m7.5/report/M7.5-AUDIT.md`. Three read-only reviewers (SIMD and native vectors;
  lowering; checker and test runner) and author checks (privacy, dependencies, provenance,
  census, benchmark fairness).
- Fixed, each with a test identical to official:
  - float `simd_reduce_min`/`max` with NaN lanes and signed zeros (`reduce_fminmax`;
    runtime/237). Present in alpha.2 and M7, checked with builds of both;
  - `fused_mul_add` on `f32le`/`f64le` (runtime/237; `f32be` is refused as upstream,
    reject/m75_fused_mul_add_big_endian);
  - `x in s` for bit_sets holding bits outside the declared range: the stored bit is read,
    as upstream's `lb_build_binary_in` (runtime/238). Present in alpha.2;
  - union-typed constants: `UC : U : 7` used in a variable initializer was an internal
    error, and `UC :: U(7)` was refused as not constant. Both are kept as their
    expressions and converted where used (runtime/239); a type assertion on one is refused
    as upstream (reject/m75_type_assertion_on_union_constant). Present in alpha.2;
  - a bare `@(private)` in a `#+private file` file is package-private, as upstream
    (package/008_m75_bare_private_in_private_file_file). Introduced by M7's
    `#+private file` fix, never released; alpha.2 accepted the program.
- Documented in KNOWN-LIMITATIONS: statements after a diverging call are not reported;
  chains of about 35,000 dependent declarations overflow the stack; the bounds check of a
  whole `#soa` element store comes before the value; `switch` on a bit_set; `os.exit` in a
  test under `vili test`.

## M7 corpus count, reconciled
- The M7 report gives 651 (§7 table, §11) and, for the fresh-copy run, 646. The five tests
  between them came from the fixes after M7's final sweep: runtime/199, runtime/200,
  runtime/201, reject/m7_string16_const_index and runtime_package/m7_private_file_tag
  (M7 WORKLOG, "Final upstream sweep (after the audit)"). The fresh copy was taken before
  those fixes. 646 + 5 = 651; no test was lost.

## Final candidate
- After the audit fixes and `cargo fmt`: corpus 743/743 (`difftest corpus`), all three
  clippy configurations clean, fmt clean.
- Spot check of the final binary against rc2 (the binary the benchmarks used), RS1–RS3,
  median of 3 builds: identical `__text`; compiler instructions within 0.6%; generated-code
  instructions within 0.5%.
