# M7.5: resolution of the M7 maintainability review

The M7 review (`m7/report/MAINTAINABILITY-REVIEW.md`, an internal AI-assisted review, not an
independent human one) listed 32 findings. At the end of M7, 17 of them were left open as
debt or partly fixed. M7.5 brief item 6 asked for every open item to be fixed or given a
status with a reason. The M7 report is unchanged; this file records what happened next.

Each fix was checked in the same way:

- a release rebuild;
- the differential corpus: 730/730 at the end of this work, including the regression tests
  added for the two defects this work found;
- `cargo test --release --workspace`;
- `cargo fmt --check`;
- clippy in the three configurations CI uses.

"Debt" means the finding is real and left as it is, and no wrong behaviour follows from it
today.

| Finding | M7 status | M7.5 resolution |
|---|---|---|
| MR-01 to MR-06 | Fixed in M7 | Unchanged. |
| MR-07 complex/quaternion runtime names in four tables | Debt | **Fixed.** `TypeId::abs_runtime_proc` and `TypeId::arith_runtime_proc` (`types/mod.rs`) are the one table. The checker requires each procedure through them and lowering calls it through them. The `format!` copy in `lower/numconv.rs` is gone. |
| MR-08 `arrow_args` numeric codes | Debt | **Fixed.** `enum ArrowArg { Value, Deref, AddrOf, ReceiverByAddr }` (`check/mod.rs`). |
| MR-09 atomic memory orders written out twice, raw numbers | Debt | **Fixed.** `const ATOMIC_ORDERS: [(&str, oir::AtomicOrder); 6]` (`check/intrinsics.rs`) declares `intrinsics.Atomic_Memory_Order` and gives each value its OIR ordering. `atomic_order_arg` returns an `oir::AtomicOrder`, and the legality rules for load, store, fences and compare-exchange pairs compare named orderings. The `illegal` closure uses `order_span`. The cache that also holds the `c_va_list` struct is renamed `intrinsic_types`. |
| MR-10 address-less `Place` arms repeated six times | Debt | **Fixed.** `Lower::place_addr` and `Lower::addr_of_place` (`lower.rs`) are used at all six sites. A new place kind needs one edit. |
| MR-11 the `Lower { .. }` initializer written out five times | Debt | **Fixed.** A local `lower_fn!` macro in `lower.rs` builds the one initializer. The five sites differ only in the builder, the signature and the procedure whose instance context they use. A macro rather than `Lower::new` because the initializer borrows several of the function's locals mutably. |
| MR-12 three traversals of `using` fields, one depth-first | Debt; precedence difference suspected, no test | **Partly fixed; a missing diagnostic was found and fixed.** The suspected case was tested: a `bit_field` member promoted at one level and a same-named field promoted from a deeper `using` struct. Official does not choose between them; it rejects the struct. Upstream's `populate_using_entity_scope` adds every promoted name to the struct's scope, so a name may be promoted only once (`'x' is already declared ..., through 'using' from ...`). Vili had no such check and accepted such structs, giving the deeper field precedence. `Checker::using_scope` (`check/typeres.rs`) now builds the scope as upstream does and reports the clash at the same position, the first declaration of the name. That position comes from a new record of each struct's and bit_field's field positions. Reject tests: `m75_using_field_names_collide`, `m75_using_bit_field_name_collides`, `m75_field_after_using_redeclared`. Since a promoted name is now unique in its struct, the depth-first bit_field search and the breadth-first `using_field` cannot disagree. The separate traversals (`using_field`, `using_bit_field_in`, `using_raw_unions`, `implicit_union_candidates`) remain: merging them is debt with no behaviour difference left. |
| MR-13 diverging-expression detection in checker and lowering | Debt | **Fixed.** The checker records diverging `or_else` operands in `Checked::diverging_exprs`. Both lowering paths, single-value and several-value, read that set instead of re-deriving it or testing for an invalid type. |
| MR-14 shape helpers and "numeric" tests | Debt | **Fixed.** `TypeTable::vector_shape` replaces the two matches, and `TypeId::is_numeric_like` replaces the three inline copies and `numeric_like`. `intrinsics.type_is_numeric` keeps its own test on purpose: upstream's rule for that intrinsic also follows enum bases, array elements and endian types. |
| MR-15 atomic alignment defaults | Examined and documented in M7 | Unchanged (see the M7 report). |
| MR-16 float bit reinterpretation, four copies | Debt | **Fixed.** `Lower::bits_as` (`lower/numconv.rs`) is used by `abs` and `byte_swap` of floats and by the atomic bit conversions. OIR still has no bitcast instruction, which would be a format change. |
| MR-17 to MR-20 | Fixed in M7 | Unchanged. |
| MR-21 bit_set complement mask in two widths | Debt | **Fixed.** `TypeTable::bit_set_mask` (`types/table.rs`) is used by constant folding, by lowering and by the wide bit_sets added in M7.5. It follows upstream's `exact_bit_set_all_set_mask`: only the bits a member can set. |
| MR-22 enum base of a bit_field member | Debt | **Fixed.** `TypeTable::enum_base` is used by the checker (`enum_base`), by lowering (`mt`) and by bit_field member reads. |
| MR-23 `#soa` column tables recomputed per access | Debt | **Fixed.** `Lower::soa_columns` caches each `#soa` type's columns (`soa_cols`, shared as an `Rc<[(u32, u32)]>`). |
| MR-24 OIR verifier literals | Partly fixed in M7 | **Fixed.** One `atomic_ty` predicate replaces the four copies, and the alignment limit was named in M7. M7.5 also extended the verifier (`docs/INVARIANTS.md` §9). |
| MR-25 system-register encodings in both backends | Debt | **Fixed.** `oir::aarch64` holds the `mrs CNTVCT_EL0` / `CNTFRQ_EL0` encodings that both backends use. |
| MR-26 fuzzer diagnostic parsing | Debt; first needed a check of the reject suite | **Fixed.** `first_diag` (`crates/difftest/src/main.rs`) skips `Warning:` lines and the fuzzer's `first_pos` calls it. The concern recorded in M7 was checked: the reject suite and every other corpus suite give the same results with the warning skip (730/730). |
| MR-27 | Fixed in M7 | Unchanged. |
| MR-28 dependency list deduplicated by linear search | Debt | **Fixed.** An `FxHashSet` beside the ordered list (`file_deps_seen`). |
| MR-29, MR-30 | Fixed in M7 | Unchanged. |
| MR-31 scattered limits | Debt | **Fixed for the checker.** `check/limits.rs` holds every checker limit, each with its reason and the code that uses it: `MAX_ELEMENT_OPS`, `MAX_EXPAND_VALUES`, `MAX_CONST_INT_BITS`, `MAX_ENUM_CASE_RANGE`, `MAX_USING_DEPTH` (three sites), `MAX_TYPE_CHAIN_STEPS` and `MAX_DISTINCT_STEPS`. The OIR verifier's `MAX_STATIC_ALIGN` stays where it is defined, because the OIR crate does not depend on the checker. |
| MR-32 | No action | No action: no project-specific workaround was found. |

## Defects found while doing this

- **Missing diagnostic (MR-12).** A struct whose `using` fields promote the same name twice, or
  a field declared after a `using` field that already promoted its name, was accepted. Fixed
  as described above.
- **Regression introduced earlier in M7.5, found by the stdlib survey re-run.** The
  `constant_params` fix for `box: Box($T), $f: proc(^T)` collects the polymorphic names the
  parameters declare. `poly_names` did not look inside a specialization, so in `$T/[]$E` it
  missed `E`. As a result `core:slice`'s `sort_by_constant :: proc(data: $T/[]$E, $less:
  proc(i, j: E) -> bool)` was rejected with "Undeclared name: E". `poly_names` now also
  collects the names in a specialization. Test: `runtime/232_m75_poly_name_from_specialization`.
  The binary used for sweep run 1 already had this regression. Run 2 used the fixed binary,
  so its results include the fix.
