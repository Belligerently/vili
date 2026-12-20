# M7 maintainability review

This is an AI-assisted internal review, written by an AI coding assistant. It is not an
independent review and not a human review. Findings marked "verified" were checked against
the source (grep for callers or copies, reading the code, or running the release binary).
Findings marked "suspected" were not fully checked and need confirming.

Scope: the M7 working-tree changes against HEAD (`git diff --stat HEAD -- crates`: 56 files,
+5564/-415) and the new, untracked source files: `crates/vili/src/check/load.rs` (606 lines),
`crates/vili/src/check/soa.rs` (209), `crates/vili/src/check/arrayops.rs` (173),
`crates/vili/src/lower/soa.rs` (396), `crates/vili/src/lower/bitfield.rs` (146),
`crates/vili/src/lower/arrayops.rs` (117) and `crates/difftest/src/m7gen.rs` (792). Files were
read in order of change size. Nothing was built or edited; `rustfmt --check` (check-only)
and the existing `target/release/vili` were run against a scratch file outside the repository.

Line numbers are those of the working tree when the review was written; some fixes below moved code. The resolution of each finding is in the table at the end.

## Findings

### High

**MR-01. Unchecked assumption (ICE): `for e in E` over an enum with no fields.**
`crates/vili/src/lower/stmt.rs:793` and `:812`. `for_in_enum` sets `tab = None` when the enum
has no fields but still lowers the loop body, and the body's `tab.expect("a value")` runs
whenever the loop variable is named. A program with `E :: enum {}` and
`for e in E { n += 1; _ = e }` is accepted by `odin check`, and Vili reports
`[internal-error] ... a value [crates/vili/src/lower/stmt.rs:812]` and exits 1.
Fix: when `n == 0`, jump straight to `done` (skip lowering the body), or create the
zero-length static anyway so `tab` is always `Some`. Add the program to the run corpus.
*Verified (reproduced with the release binary; official compiler accepts it).*

**MR-02. Formatting: the M7 changes fail the CI `cargo fmt --check` gate.**
`.github/workflows/ci.yml:70` runs `cargo fmt --all -- --check`. `rustfmt --check` (1.11.0
stable, the repository's `rustfmt.toml`) reports 60 diff hunks in 20 changed or new files,
most in `crates/vili/src/check/intrinsics.rs` (8), `check/load.rs` (6), `check/aggr.rs` (6),
`lower.rs` (5), `check/typeres.rs` (5), `check/soa.rs` (4), `check/arrayops.rs` (4). One
visible example: `crates/vili/src/check/mod.rs:772` (`intrinsic_enums:` indented 12 spaces
among 8-space siblings). Unchanged files report no diffs, so this is not a rustfmt version
difference. Fix: run `cargo fmt --all` before committing (and `cargo clippy -D warnings`,
which this review did not run). *Verified.*

### Medium

**MR-03. Incorrect comments: doc comments displaced by newly inserted functions.**
In seven places a new item was inserted between an existing doc comment and the item it
documents, so the old comment now describes the new item and the old item has none:
- `crates/vili/src/check/intrinsics.rs:8`: "An intrinsic procedure." now sits on `CVaOp`;
  `Intr` is undocumented.
- `crates/vili/src/check/call.rs:242`: "How well the arguments of a group call fit ..." now
  documents `container_arg_mismatch` (`:249`); `group_member_score` (`:307`) has none.
- `crates/vili/src/check/decl.rs:714`: "Resolve a package-level symbol on demand ..." now
  documents `resolve_local_const` (`:718`); `resolve_sym` (`:731`) has none.
- `crates/vili/src/check/poly.rs:597`: "Match type pattern `pat` ..." now documents
  `poly_count` (`:600`); `poly_match` (`:617`) has none.
- `crates/vili/src/lower.rs:2609`: "The several values of a multi-value expression ..." now
  documents `expand_values` (`:2612`); `multi` (`:2639`) has none.
- `crates/vili/src/lower/intr.rs:272`: "`(a op b, overflowed)` ..." now documents
  `scalar_bit_intrinsic` (`:274`); `overflow` (`:307`) has none.
- `crates/vili/src/types/table.rs:471`: "A `bit_set` of more than 64 bits (M5) ..." now
  documents `swapped_in_memory` (`:475`); `is_wide_bit_set` (`:487`) has none.

Two more stack an unrelated doc on top of an existing one: `crates/vili/src/check/stmt.rs:1050`
(two `///` paragraphs, one per function, on one function) and
`crates/vili/src/check/maps.rs:131-136` (`is_map_elem_addr` now also covers `&u.(T)`, so its
name no longer says what it checks). Fix: move each comment back to its item; rename
`is_map_elem_addr` to e.g. `is_two_value_addr_of`. *Verified (diff context shows each old
comment immediately above the inserted item).*

**MR-04. Incorrect comment in `multi`: the `&m[k]` comment is above the `&u.(T)` block.**
`crates/vili/src/lower.rs:2661`. "`&m[k]` with two values ..." precedes the block that matches
`TypeAssert`/`MaybeUnwrap` (`:2663-2677`, whose own inner comment says `&u.(T)`); the `&m[k]`
code is the block at `:2681`. Fix: move the comment down to `:2681`. *Verified.*

**MR-05. Incorrect comment in the native backend: the signal-fence comment sits on `SpinHint`.**
`crates/codegen_native/src/func.rs:1873-1875`. "A signal fence only keeps the compiler from
moving accesses across it ..." is attached to `InstKind::SpinHint => ISB`, which is unrelated.
Fix: move the comment to the signal-fence arm and give `SpinHint` its own line (why `ISB`
rather than `YIELD`, if that was deliberate). *Verified.*

**MR-06. Layering: the checker calls into the lowering module.**
`crates/vili/src/check/convert.rs:35` calls `crate::lower::string_array_elems(s, ...)` to learn
whether a string constant converts to a fixed array, which also builds the element bytes only
for their count. This makes the checker depend on the lowering module for a type rule.
Fix: move
`string_array_elems` (or a count-only `string_array_len`) to `types` or `semantics` and call
it from both. *Verified.*

**MR-07. Duplicate logic: complex/quaternion runtime procedure names in four tables.**
`crates/vili/src/check/builtins.rs:167` (`abs` names), `crates/vili/src/lower.rs:3413` (`abs`
names again), `crates/vili/src/check/expr.rs:1031-1060` (`numeric_runtime`, e.g. `:1043`
`"quo_complex32"`) and `crates/vili/src/lower/numconv.rs:248`
(`format!("quo_complex{bits}")`). The checker uses the names to require the runtime
procedure, lowering to call it; a renamed or added procedure has to change in two places
each, in two styles (literal table and `format!`). Fix: one function in `semantics.rs`
(`complex_runtime_proc(op, core) -> Option<&'static str>`) used by both phases. *Verified.*

**MR-08. Unused abstraction / magic values: `arrow_args: FxHashMap<u64, u8>`.**
`crates/vili/src/check/mod.rs:443`; written at `crates/vili/src/check/aggr.rs:141-158`
(0 = `x`, 1 = `x^`, 2 = `&x`, 3 = receiver by address, keyed on a different node for 3),
read at `crates/vili/src/lower.rs:2014` (`== Some(&3)`) and `:2464` (`unwrap_or(0)`, then
1/2). The meaning of each number exists only in a comment in the checker. Fix: a
`#[repr(u8)] enum ArrowArg { Value, Deref, AddrOf, ReceiverByAddr }` in `check/mod.rs`; the
map type changes, nothing else. *Verified.*

**MR-09. Duplicate logic / magic values: atomic memory orders.**
`crates/vili/src/check/intrinsics.rs:367` and `:1484` both spell out the
`Atomic_Memory_Order` table (`("Relaxed", 0) ... ("Seq_Cst", 5)`); at `:367` it is computed
only to test `is_some()` and the name is then compared again at `:372`. Legality checks use
raw numbers (`:1701` `matches!(v, 1 | 2 | 4)`, the `0..=5` contract at `:1494`), while OIR
has `oir::AtomicOrder`. The `illegal` closure (`:1685`) re-derives the span that
`order_span` (`:1408`) already computes. Also `c_va_list` is cached in `intrinsic_enums`
(`:1419`, `:1427`) though it is a struct. Fix: one `const ORDERS: [(&str, AtomicOrder); 6]`
used by both sites, compare against named constants, use `order_span` in `illegal`, and
rename the cache to `intrinsic_types`. *Verified.*

**MR-10. Duplicate logic: `Place` arms that have no address, repeated six times.**
`Place::Discard | Place::Map { .. } | Place::Swizzle { .. } | Place::Soa { .. } |
Place::BitField { .. } => unreachable!/None` appears at `crates/vili/src/lower.rs:2452`,
`:2473`, `:2589`, `crates/vili/src/lower/maps.rs:132`, `crates/vili/src/lower/stmt.rs:920` and
`crates/vili/src/lower/typeinfo.rs:23`. M7 added `Swizzle`, `Soa` and `BitField` to every
one; the next place kind will need the same six edits. Fix: `impl Place { fn addr(&self) ->
Option<...> }` (or `fn has_addr`) and call it at the six sites. *Verified.*

**MR-11. Duplicate logic: the `Lower { .. }` initializer is written out five times.**
`crates/vili/src/lower.rs:370`, `:413`, `:464`, `:503`, `:550` (each with
`over_aligned: FxHashMap::default()` and, from M7, `arrow_cache: FxHashMap::default()`). Every
new field of `Lower` must be added five times. Fix: `Lower::new(ck, tt, ...)` returning the
default state, with the call sites overriding the one or two fields that differ. *Verified.*

**MR-12. Duplicate logic: three traversals of `using` fields, one depth-first.**
`crates/vili/src/check/aggr.rs:398` (`using_raw_unions`, breadth first, 16 levels),
`:435` (`using_bit_field_in`, recursive depth first, `depth > 16`), `:674` (another
`depth > 16` cut-off) and the existing `using_field` at `:923` (breadth first). Upstream's
selector lookup is breadth first; a depth-first search can find a promoted `bit_field` field
at a deeper level before a same-named field at a shallower one, and then disagree with
`using_field`. Fix: make `using_field` return the path (it already has `UsingPath`) and derive
the raw-union and bit_field information from that path instead of searching again.
*Duplication verified; the precedence difference is suspected (no test program written).*

**MR-13. Duplicate logic: diverging-expression detection in checker and lowering.**
`crates/vili/src/check/orexpr.rs:144` (`is_diverging`) and
`crates/vili/src/lower/orexpr.rs:152-157` (re-derives it from `procs[p].diverging` and
`Intr::Trap`), while the single-value `or_else` path uses `ty(y) == INVALID` (`:117`). Three
tests for one property can disagree (e.g. a future diverging builtin). Fix: the checker
records diverging right operands in a set on `Checked`, and lowering reads it. *Verified.*

**MR-14. Duplicate logic: array/`#simd` shape helpers and "numeric" tests.**
`crates/vili/src/check/arrayops.rs:23` (`vector_like`) and
`crates/vili/src/lower/arrayops.rs:10` (`vector_parts`) are the same match on `TypeKind`. The
notion "numeric, including `f16` and complex" is written inline at
`crates/vili/src/check/arrayops.rs:117` and `:152`, separately as `numeric_like` at
`crates/vili/src/check/expr.rs:1061`, and again for `type_is_numeric` at
`crates/vili/src/check/intrinsics.rs:947`, next to `TypeId::is_numeric`. Fix: a
`TypeTable::vector_shape(t)` used by both phases, and one `is_numeric_like(t)` predicate.
*Verified.*

**MR-15. Weak error handling: atomic address alignment check defaults on failure.**
`crates/vili/src/check/intrinsics.rs:1614` (`layout(..).map(|l| l.align).unwrap_or(1)`),
`:1632` (`field_offsets(..).ok()...unwrap_or(0)`), `:1643` (`unwrap_or(0)`) and `:1645`
(`k.to_i128().unwrap_or(0)`). If a layout cannot be computed (e.g. a type still being
declared) the check silently assumes alignment 1 / offset 0 and may report or miss a
misaligned atomic. Fix: propagate the layout error (the surrounding function already returns
`PResult`), or skip the alignment diagnosis explicitly when layout is unknown. *Suspected
(no failing program found; the defaults are reachable only if layout fails).*

**MR-16. Duplicate logic: float bit reinterpretation through a stack slot, four copies.**
`crates/vili/src/lower.rs:3447-3453` (`abs` of a float), `crates/vili/src/lower/intr.rs:281`
(`byte_swap` of a float), `:431` (`to_atomic_bits`) and the matching `from_atomic_bits`.
Each allocates a temporary, stores as one type and loads as the other, with its own comment
that OIR has no bitcast. Fix: one `fn bitcast_via_slot(&mut self, v, from: Ty, to: Ty) ->
ValueId` in `lower/numconv.rs` (and later, a real `Bitcast` cast op in OIR). *Verified.*

**MR-17. Duplicate logic: `swapped_in_memory` wrappers with an inaccurate doc.**
`crates/vili/src/check/convert.rs:580-581` and `crates/vili/src/lower.rs:1397-1399` both say
"an enum with a big-endian base", but they delegate to
`crates/vili/src/types/table.rs:475`, which also covers bit_sets with big-endian
underlying types. Fix: delete both wrappers and call `self.out.tt.swapped_in_memory` /
`self.tt.swapped_in_memory`, or correct the comment. *Verified.*

### Low

**MR-18. Dead code: bindings kept only to silence warnings.**
`crates/vili/src/check/intrinsics.rs:1671-1672` (`let writes = ...; let _ = writes;` with a
note that `@(rodata)` is not tracked), `crates/vili/src/check/builtins.rs:444`
(`let _ = o;`: `o` comes from a `find` whose result is only needed as a condition),
`crates/vili/src/lower/intr.rs:225` (`let _ = soa;`). `intrinsic_call` takes `_e`
(`crates/vili/src/check/intrinsics.rs:391`) but uses it (e.g. `:437`, `:494`), so the
underscore is misleading. Fix: delete the bindings (keep the `@(rodata)` note as a plain
comment), use `.is_some()` / `let (_, cols)`, rename `_e` to `e`. *Verified.*

**MR-19. Unused abstraction: `innermost_elem` is a public wrapper around a private copy.**
`crates/vili/src/lower/arrayops.rs:19-29`: `innermost_elem` only calls `innermost`; the one
outside caller is `crates/vili/src/lower/stmt.rs:315`. Fix: keep one function. *Verified.*

**MR-20. Duplicate logic: "Too few/Too many arguments" span at the closing parenthesis.**
Built inline at `crates/vili/src/check/builtins.rs:347`, `crates/vili/src/check/soa.rs:114`,
`:187` and `crates/vili/src/check/intrinsics.rs:437`, while
`crates/vili/src/check/load.rs:80` already has a helper (with an extra `.max(span.lo)`
guard the others lack). Fix: move the helper to `check/mod.rs` and use it everywhere.
*Verified.*

**MR-21. Duplicate logic: the bit_set complement mask.**
`crates/vili/src/check/expr.rs:964` (constant folding, `i128`) and
`crates/vili/src/lower.rs:1138` (`u64`) compute the same "all bits of the set" mask in two
integer widths. Fix: one `bit_set_full_mask(bits) -> u128` in `types`. *Verified.*

**MR-22. Duplicate logic: the enum base type of a bit_field member.**
`crates/vili/src/lower/bitfield.rs:78-85` re-derives an enum's base through `base_kind`;
the checker has `enum_base` (used at `crates/vili/src/check/arrayops.rs:116`), and the
"core of the backing" expression `tt.base(b.backing).unwrap_or(b.backing)` is repeated in
`check/convert.rs` and in `lower.rs` conversions. Fix: a `TypeTable::enum_base` shared by
both phases. *Verified for bitfield.rs; the convert.rs copies were seen in the diff.*

**MR-23. Unnecessary allocations: `#soa` column tables recomputed per access.**
`crates/vili/src/lower/soa.rs:77-94` (`soa_columns`) builds two `Vec`s and calls
`field_offsets` on every element load, store and field access (`:121`, `:139`, `:150`);
`soa_len`, `soa_cap` and `soa_col_addr` each call `field_offsets(..).expect(..)` again.
This is compile-time cost per expression, not run time, and is small today. Fix: cache the
column table per `#soa` type in `Lower` (as `arrow_cache` does). *Verified (code read);
impact not measured.*

**MR-24. Duplicate logic: OIR verifier literals.**
`crates/oir/src/verify.rs:87` and `:102` both hard-code the 4096 alignment limit (Vili has
`MAX_RECORD_ALIGN = 4096`; the existing `valid_align` at `:133` is used only at `:175`), and
the "atomic of an integer type" check is repeated for load, store, rmw and cas (`:521`,
`:531`, `:542`, `:550`). Fix: a `const MAX_ALIGN: u32 = 4096` and a `check_atomic_ty`
helper. *Verified.*

**MR-25. Duplicate logic: system-register encodings in both backends.**
`crates/codegen_cranelift/src/lib.rs:97` hard-codes `0xd53b_e040` / `0xd53b_e000` (`mrs
CNTVCT_EL0` / `CNTFRQ_EL0`), duplicating `crates/codegen_native/src/enc.rs:690`. Fix: export
the two constants from `enc.rs` (or a shared `aarch64` module) and name them. *Verified.*

**MR-26. Duplicate logic: diagnostic position parsing in the fuzzer.**
`crates/difftest/src/m7gen.rs:654` (`first_pos`) re-implements
`crates/difftest/src/main.rs:199` (`first_diag`), adding only the skip of `Warning:` lines.
Fix: give `first_diag` the warning skip and call it from `m7gen.rs`. *Verified.*

**MR-27. Unchecked assumption: `raw_os_error() == Some(20)` in `#load_directory`.**
`crates/vili/src/check/load.rs:474` tests for ENOTDIR by number, which is right on macOS and
Linux but undocumented. Fix: `err.kind() == io::ErrorKind::NotADirectory` (stable since Rust
1.83), or a named constant with a comment. *Verified (code read).*

**MR-28. Unnecessary allocation: dependency list deduplicated by linear search.**
`crates/vili/src/check/load.rs:150-155` (`note_dep`) does `Vec::contains` before each push,
so a program with many `#load`s is quadratic, and a `String` is built even for duplicates.
Fix: an `FxHashSet` beside the `Vec` (order is kept for `-export-dependencies`). *Verified;
impact small.*

**MR-29. Weak error handling: constant values truncated to 0 on overflow.**
`crates/vili/src/check/expr.rs:966` (bit_set complement fold), `:596`, `:641`, and
`crates/vili/src/check/stmt.rs:489` (enum case ranges) use `to_i128().unwrap_or(0)`. A
constant that does not fit `i128` silently becomes 0 instead of a diagnostic. Earlier checks
probably bound these values (bit_set and enum ranges are small), which would make the
fallbacks unreachable. Fix: `expect("checked range")` with the invariant named, or a
diagnostic. *Suspected (bounds not traced for every site).*

**MR-30. Inconsistent table: `expand_values` still listed as unsupported.**
`crates/vili/src/check/mod.rs:541` keeps `"expand_values"` in `UNSUPPORTED_BUILTINS`, while
M7 implements `**x` through `expand_values` lowering (`crates/vili/src/lower.rs:2612`). If the
builtin-call form is still intentionally refused, the entry is right but deserves a comment;
otherwise it is stale. *Suspected.*

**MR-31. Scattered arbitrary limits.**
`MAX_ELEMENT_OPS = 4096` (`crates/vili/src/check/arrayops.rs:19`), `using` depth 16
(`crates/vili/src/check/aggr.rs:401`, `:437`, `:674`), plus `expand_values` 4096, enum case
ranges 65536, `type_is_numeric` steps < 64 and polymorphic distinctness steps < 16 (seen in
the diff). Each limit is reasonable but named or documented in only some places. Fix:
collect them as named constants in one place with the reason for each value. *Verified
for the first two; others from the diff.*

**MR-32. Project-specific workaround check: none found.**
Comments naming ols, odin-http, cbor and karl2d in the M7 diff (e.g. the `^string` index in
`check/aggr.rs`, named variadics in `check/args.rs`, proc-group unpacking and `using`
tie-breaks in `check/call.rs`, `auto_cast` and enum arithmetic in `check/expr.rs`,
proc-type identity in `check/poly.rs`, the empty-string data pointer in `lower.rs`) each
describe a general upstream rule that the project exposed, not a special case keyed on the
project. No code tests for a project name or path. The `core:runtime` to `base:runtime`
mapping in `crates/vili/src/check/load.rs:116-119` mirrors upstream. Suggestion: keep the
project name as provenance but lead each comment with the upstream function it follows, as
most already do. *Verified by reading each site.*

## Technical debt summary

- Largest changed files (lines): `crates/vili/src/lower.rs` 3561,
  `crates/codegen_native/src/func.rs` 3264, `crates/vili/src/parser.rs` 2939,
  `crates/vili/src/check/decl.rs` 1800, `crates/vili/src/check/intrinsics.rs` 1759,
  `crates/vili/src/check/stmt.rs` 1520, `crates/vili/src/check/aggr.rs` 1495,
  `crates/vili/src/check/mod.rs` 1235, `crates/oir/src/opt.rs` 1148,
  `crates/vili/src/lower/stmt.rs` 1094, `crates/vili/src/check/poly.rs` 1067,
  `crates/vili/src/check/expr.rs` 1063, `crates/codegen_native/src/enc.rs` 1060.
- New M7 modules are small and focused (117 to 606 lines); most M7 growth landed in the
  already-large `lower.rs`, `check/intrinsics.rs`, `check/aggr.rs` and `check/decl.rs`.
- Areas with the most special cases: `check/intrinsics.rs` (atomics orderings, `c_va_*`,
  type-query intrinsics), `check/aggr.rs` (`using` traversal, bit_field promotion,
  dynamic literals, selector calls), `lower.rs` (multi-value forms, `Place` kinds,
  complex/quaternion arithmetic), `check/call.rs` (proc-group scoring with several
  tie-breaks), and `codegen_native/src/func.rs` (atomics, `alloca` with the x28 frame
  base).
- Recurring pattern: logic needed by both checker and lowering is written twice (runtime
  procedure names, shapes, diverging detection, masks) instead of living in `types` or
  `semantics`.
- `unsafe`: none added in the changed or new files (grep).
- Formatting: 60 `rustfmt --check` hunks in 20 files (MR-02).

## Resolution (end of step 5)

Fixed findings were checked by rebuilding and by running the workspace tests, clippy (all
three CI configurations) and the differential corpus. "Debt" means the finding is real and
left as it is: no wrong behaviour follows from it today.

| Finding | Resolution |
|---|---|
| MR-01 | **Fixed.** An empty enum gets an 8-byte zero table; test run/345. |
| MR-02 | **Fixed.** `cargo fmt --all`; `cargo fmt --check` is clean. |
| MR-03 | **Fixed.** The displaced doc comments are back on their functions. |
| MR-04, MR-05 | **Fixed.** Comments moved to the blocks they describe. The SpinHint comment now says `isb`, as upstream emits on arm64. |
| MR-06 | **Fixed.** `utf16_units` and `string_array_elems` moved to `types`. |
| MR-07 | Debt. The complex/quaternion runtime names are still in four tables. |
| MR-08 | Debt. `arrow_args` still uses numeric codes. |
| MR-09, MR-10, MR-11, MR-12, MR-13, MR-14 | Debt (duplicate logic). |
| MR-15 | **Examined, documented.** The defaults are not reached: the operand's layouts are known once it is checked. They could only change whether the misalignment diagnostic is given, never the code. A comment on `atomic_address_alignment` records this. |
| MR-16 | Debt. There are still four copies of the float bit reinterpretation through a stack slot. The better fix is an OIR bitcast, which is a format change. |
| MR-17 | **Fixed** (comment). Both wrappers now say that bit_sets are covered too. |
| MR-18 | **Fixed.** The silencing bindings are gone. `_e` in `intrinsic_call` is kept: renaming it would shadow inner bindings. |
| MR-19 | **Fixed.** One `innermost`. |
| MR-20 | **Fixed.** One `close_paren` helper in `check/mod.rs`, used by every builtin and directive arity error, including the new `expand_values` one. |
| MR-21, MR-22, MR-23 | Debt. |
| MR-24 | **Partly fixed.** The verifier names its static alignment limit. The repeated atomic-type check is debt. |
| MR-25 | Debt. |
| MR-26 | Debt. Making the corpus's `first_diag` skip warnings would change how the reject suite reads official's output; that needs its own check. |
| MR-27 | **Fixed.** `ErrorKind::NotADirectory`. |
| MR-28 | Debt (impact small). |
| MR-29 | **Fixed.** The bit_set and enum-range fallbacks were unreachable: bit_sets above 64 bits are refused before folding, and 128-bit enum bases are invalid. They are now `expect`s naming that invariant. Tracing them turned up two further problems, both fixed. A 128-bit enum base was refused as `[unsupported]`; it is now the upstream error. The constant `count_*` fold truncated `u128` constants above `i128::MAX` to 0; it now uses `BigInt::to_bits128`. |
| MR-30 | **Fixed.** `expand_values(x)` is implemented; tests runtime/196 and reject/m7_expand_values_arg_count. |
| MR-31 | Debt (limits are documented where they are defined). |
| MR-32 | No action: no project-specific workaround was found. |
