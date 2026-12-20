# Compiler invariants

Written in M7 from the code as it stood at the end of M7, by Claude (AI-assisted), and checked against the code where it was used to correct other documents; it has had no independent review. Every
statement cites the code that establishes or enforces it. "Enforced" names the mechanism:

- **verifier**: `oir::verify`, run on every module in `crates/vili/src/lib.rs:150`;
- **assert**: a Rust `assert!`/`debug_assert!`/`expect` (a panic);
- **error**: the code returns an `Err` or diagnostic instead of continuing;
- **test**: a named unit or integration test;
- **difftest**: a `crates/difftest` suite compared against an oracle;
- **not enforced**: true by construction today, but nothing fails if it stops being true.

Paths are repository-relative.

## 1. Type checking

| # | Invariant | Established | Enforced |
|---|---|---|---|
| T1 | Lowering reads semantic facts only from the checker's side tables; it never re-derives them. | `crates/vili/src/check/mod.rs:8-10`, `crates/vili/src/lower.rs:3` | Not enforced (a convention). Missing facts surface as `expect` panics (for example 38 `expect("checked layout")` sites in `lower*`), which `lower/guard.rs:49-80` turns into a positioned `[internal-error]` diagnostic. |
| T2 | Unsupported features are refused with an `[unsupported]` diagnostic and do not reach lowering. | `docs/ARCHITECTURE.md:58`; refusals throughout `check/` (for example `check/typeres.rs:384-386`) | `tests/odin/unsupported/` (18 programs; `difftest corpus`). Lowering also has a fallback: `guard::fail` emits `Category::Unsupported` from lowering itself (`lower.rs:213`, `:230`, `:2503`; `lower/stmt.rs:474`). So the "never reach lowering" claim holds only for features the checker knows about. |
| T3 | `--check-all`: if any declaration was left unchecked, the program is not lowered. | `crates/vili/src/lib.rs:135-143` | error |
| T4 | Type identity: identical types have equal `TypeId`s, except procedure types that differ only in parameter or result names; `identical()` compares erased ids. | `types/table.rs:298-311` (hash-consing), `:411-413` | By construction (interning). Unit tests in `types/`. |
| T5 | A `TypeId`'s top byte holds its core class, so classification queries give the same answer for a distinct type and its base. | `types/mod.rs:10-12` | Not enforced beyond construction. |
| T6 | Integer constants are folded exactly (big integers and rationals); a value beyond the supported precision is refused as unsupported, not truncated. | `check/mod.rs:13-15`, `bignum.rs` | Error. `difftest gen`/`sem`; reject corpus. |
| T7 | Typed constant results must be representable in their type. | `check/convert.rs:591-600` (`check_typed_const`) | Error. Reject corpus. |
| T8 | Odin procedure parameters are immutable: assigning to them or taking their address is an error. The Odin ABI relies on this to pass large aggregates by address without a copy (`docs/ABI.md:58`). | `check/stmt.rs:844-846`, `check/aggr.rs:89-95` | Error. Nested places (`p.x = ..`) rely on `Operand::addr` being false for parameters. That propagation is assumed and not separately checked. |
| T9 | Diagnostics match the official compiler in position and category, not wording (decision D10). | `docs/M1-SUBSET.md:110` | `difftest corpus`, reject suite (256 programs) |
| T10 | Atomic operands: lock-free types only (size a power of two ≤ 16); `#packed` fields and addresses known to be under-aligned are refused; orderings are checked. | `check/intrinsics.rs:1495-1660`; `m7/report/WORKLOG.md` "Atomics" | Error. 12 `reject/m7_atomic_*` tests. For a pointer whose target is not known statically, alignment is **assumed** (as upstream). |

## 1a. Lowering: evaluation order (added in M7.5)

| # | Invariant | Established | Enforced |
|---|---|---|---|
| L1 | An assignment evaluates its targets' addresses before its values, as upstream's `lb_build_assign_stmt`. For `a, b = x, y` it evaluates every address left to right, skipping `_`, then every value, then stores. For `x op= y` it evaluates the address, then `y`, then loads, operates and stores. `&&=` and `||=` evaluate the logical expression first, as upstream. | `lower/stmt.rs` (`StmtKind::Assign`) | `difftest corpus`: runtime/235 (indexing, maps, pointers from calls, bit_fields, `#soa`, swizzles, multi-value calls, `or_return`/`or_else`/ternary right-hand sides, aggregate swaps). Until M7.5 Vili evaluated the value first; that was a silent miscompilation from M3 on (CHANGELOG, alpha.3). M7's random generators passed with the old order, so they are not evidence for this invariant. |
| L2 | An address held across the right-hand side's blocks is re-read from a local. OIR values are block-local (V12), so `hold_place` stores the address's base in a local when the block is still open. `unhold_place` reloads it if lowering of the right-hand side moved to another block. | `lower.rs` (`Held`, `hold_place`, `unhold_place`) | Verifier V12: a stale value used in another block is a verification error, not wrong code. |

## 2. Type layouts

| # | Invariant | Established | Enforced |
|---|---|---|---|
| L1 | Size, alignment and offsets follow upstream's darwin_arm64 rules (`type_size_of_internal`, `type_set_offsets_of`, `union_tag_size`). | `types/layout.rs:1-15`, `:96-250` | `layout.rs` unit tests (`structs`, `arrays_unions_bitsets`, `:331-397`). `difftest layout` (official output as the oracle). `difftest abi` checks C `sizeof`/`_Alignof`/`offsetof` against Odin. |
| L2 | Basic types have alignment at most 16 (`MAX_ALIGN`). | `layout.rs:22`, `:97` | By construction |
| L3 | Records (`#align(N)`) have alignment at most 4096. Above that the record is refused as unsupported (upstream has no limit). | `layout.rs:25`; `check/typeres.rs:381-386` | Error. `unsupported/m7_align_above_4096.odin` |
| L4 | Every accepted type is at most `MAX_SIZE` = 2^31−1 bytes, so 32-bit OIR sizes and offsets cannot overflow, and neither can the sum of two of them. | `layout.rs:12-15`, `:27`, `:68-70` | Error (`LayoutError::TooLarge`). Test `size_limit` (`layout.rs:382`); `unsupported/023_local_over_2gib`, `024_pointer_to_type_over_2gib`. |
| L5 | A type whose size depends on itself is rejected; recursion through pointers, slices and procedures is fine. Failures are not memoized as layouts. | `layout.rs:57-72` | Error (`LayoutError::Cycle`). Test `recursion` (`layout.rs:399`). |
| L6 | Union tag size is at most 8; a union with a single pointer-like variant has no tag (nil is its nil state). | `layout.rs:254-271`, `:292-294` | Unit test `arrays_unions_bitsets`; `difftest layout` |
| L7 | Enums and bit_fields lay out as their base or backing type. For an endian enum the layout uses the native `base`; `declared` keeps the base as written (M7). | `layout.rs:160-162`; WORKLOG "Endian-specific types" | `runtime/177_m7_endian_enum`, `182_m7_endian_bit_set` against official |

## 3. Polymorphic instantiation

| # | Invariant | Established | Enforced |
|---|---|---|---|
| P1 | A template (a procedure with `$` parameters) is never body-checked and therefore never lowered. Calls go to instances. | `check/decl.rs:329-332` (`body_checked` skips `poly`); `lower.rs:190`, `:205-207` (only body-checked procedures are emitted) | Not enforced in lowering: `lower.rs` never reads `ProcInfo::poly`, and the guarantee depends on the checker never setting `body_checked` on a template. |
| P2 | One instance per (template, bindings). The cache key is `(pid, format!("{bindings:?}"))`; record templates use the same scheme. | `check/poly.rs:909-912`, `:964`; `check/poly_record.rs:207-210`, `:252` | Not enforced: it **assumes** the `Debug` rendering of `Bindings` is injective. Interned `TypeId`s make type bindings exact. For constant bindings, distinct values with the same `Debug` text would share an instance (`ConstVal` formatting not audited). |
| P3 | An instance is registered before its body is checked, so a recursive call with the same bindings reuses it. | `poly.rs:876-886` (nested), `:961-967` (global: body queued on `work`); `poly_record.rs:250-252` | By construction |
| P4 | Instantiation depth is at most 100 (upstream's limit and message). | `poly.rs:913-917`, `:1055`; `poly_record.rs:213-215` | Error (`too_deep`). Audit items A-03/A-04 (M5.5). |
| P5 | Instance link names are unique: `{link_name}-{proc index}`. | `poly.rs:961` | The verifier's duplicate-symbol check (`verify.rs:64-79`) |
| P6 | Expressions of a template are checked once per instance; their results are keyed by (instance, expression). | `check/mod.rs:326-333` (`inst`, `inst_types`, ...) | Not enforced beyond construction |
| P7 | Two different named types never satisfy each other's specialization; a `distinct` copy satisfies it by value but not behind a pointer. | `poly.rs:806-823` | `difftest m7fuzz` (polymorphism snippets) and the corpus. |
| P8 | Unsupported polymorphic patterns are refused, not mis-matched. | `poly.rs:677`, `:683`, `:753`, `:792` | Error |

## 4. OIR (what `crates/oir/src/verify.rs` actually checks)

A `Verified` module can only be built by `verify()` (`verify.rs:24-43`, private field).
`codegen_native::compile` (`codegen_native/src/lib.rs:19`, `:43`), `codegen_cranelift::compile`
and `interp::Machine::new` (`interp.rs:558`) accept only `&Verified`. Negative tests:
`crates/oir/tests/verify_negative.rs` (`every_broken_invariant_is_rejected`, about 50 cases).

**Module level**
- V1. Symbol names (functions, externs, globals, data **and statics**) are non-empty, NUL-free and unique (`verify.rs:64-79`). The header comment at `:11` omits statics.
- V2. Externs use the C convention (`:80-85`).
- V3. Data alignment is a power of two ≤ 4096 (`:86-90`).
- V4. Global initialisers are truncated to their width (`:91-95`).
- V5. Statics: size ≤ 2^31; alignment a power of two ≤ 4096 (raised from 16 in M7); initialiser not longer than the static; each relocation is 8 bytes inside the static, names an existing item, and never targets a thread-local static (`:96-126`).

**Signatures (`check_sig`, `:137-156`), applied to every function and extern**
- V6. An `Odin`-convention signature ends with a `Ptr` (the context).
- V7. `Ext` appears only on `I8`/`I16` parameters or results.
- V8. Further results (`rets`) need a first result; at most 8 results per register class.
- V9. `sret` implies parameter 0 is a `Ptr`.

**Function level**
- V10. At least one block; slot size ≤ 2^31 and slot alignment a power of two ≤ **16** (`:167-178`).
- V11. The first `params.len()` locals exist and have the parameter types (`:179-187`).
- V12. Every value is defined exactly once, its recorded type equals the instruction's type, and it is used only later in the **same block** (`:188-206`, `:573-593`). Values never cross blocks.
- V13. An instruction with a result has a value id. Only calls may discard theirs (`:588-591`).
- V14. Typing rules per instruction (`:228-572`):
  - `Iconst` is an integer or `Ptr`, truncated to width.
  - `Fconst` is a float; `F32` constants are exactly representable (NaN excepted).
  - `Bin` and `Un` operand types match, int vs float by operator; shift amounts may be any integer type.
  - `Icmp` (int or `Ptr`) and `Fcmp` produce `I8`.
  - Casts have legal from/to pairs (`PtrToInt`/`IntToPtr` only between `Ptr` and `I64`).
  - Pointer operands are `Ptr`; index, length and alloca sizes are `I64`.
  - Stored values have the stored type.
  - `MemCopy`/`MemZero`/`PtrAdd` sizes and scales are ≤ 2^31.
  - Atomics are `I8`..`I64`; no release load, no acquire store, no relaxed fence.
  - `Alloca` alignment is a power of two (no upper bound).
- V15. Calls (`:367-450`):
  - argument count and types match the callee or `m.sigs[sig]`;
  - extern variadic calls have `fixed == params.len()`, and their variadic arguments are `I32`/`I64`/`F64`/`Ptr` (already promoted).
- V16. A call with further results is followed directly by its `CallResult` instructions, `idx` 1, 2, … in order (`:220-227`, `:451-461`, `:595-597`).
- V17. Terminators (`:598-641`):
  - jump and branch targets exist and are never block 0, so the entry block has no predecessors;
  - branch conditions are `I8`;
  - `Ret` matches `sig.ret` and is used only without `rets`;
  - `RetN` is used only with `rets` and matches every result type.

**Not checked by the verifier** (see §9): atomic address alignment (checked by the
interpreter since M7.5), that `Unreachable` is unreachable (`oir/src/lib.rs:592` says
"verified by the frontend"), and memory bounds (dynamic, checked only by the interpreter,
`docs/OIR-MEMORY.md:136-137`). Since M7.5 the verifier also checks the signatures in
`Module::sigs` and CAS failure orderings.

- V18. `oir::opt` output must verify and print the same in the interpreter
  (`oir/src/opt.rs:31-33`). `codegen_native/src/lib.rs` optimizes a copy of each function;
  since M7.5 it verifies that copy before compiling it in debug builds and with
  `VILI_VERIFY_OPT=1` (§9 item 1). Release builds without the variable rely, as before, on
  `crates/oir/tests/opt.rs` and `difftest oir`/`oirmem` (`difftest/src/oirgen.rs`, the
  `oir-opt` row).

## 5. Native code generation (`crates/codegen_native`)

| # | Invariant | Established | Enforced |
|---|---|---|---|
| N1 | The input is verified OIR. Out-of-range ids and ranges are not re-checked (`f.args()` panics on them). | `lib.rs:19`, `:43`; `oir/src/lib.rs:648-652` | Type system (`&Verified`). The `oir::opt` copy is not re-verified (V18). |
| N2 | Each encoded instruction is validated: register class, SP/ZR legality, immediate ranges, scaled-offset alignment. An invalid one is an error, never a silent encoding. | `enc.rs:1-8` | Error (`EncError`, which `Cg::e` turns into a function error, `func.rs:479-489`). `enc.rs` unit tests; `difftest enc` (byte-for-byte against `llvm-mc` and `clang`). |
| N3 | Every relocation sits on the instruction kind it patches, with a zero immediate. | `func.rs:97-120` | Error (`check_relocs`, `func.rs:3129`). Unit test `relocation_targets_are_checked` |
| N4 | Out-of-range conditional branches cause one retry in the far-branch layout. A function beyond ±128 MiB is an error. | `func.rs:2458-2463`, `:3066-3085` | Error. Tests `conditional_branch_range`, `far_branch_runs` (`tests/limits.rs`). `VILI_NATIVE_FAR_BRANCHES=1` corpus run. |
| N5 | Every multi-instruction sequence writes its destination only in its last instruction, so a destination may share a register with an operand. | `func.rs:22-23` | Not enforced (no assertion); covered only indirectly by difftest. |
| N6 | Narrow integers (`I8`/`I16`/`I32`) have unspecified upper bits in registers and are extended only where it matters. | `func.rs:17-19`; `place_g` `:1424-1437` | Not enforced; `difftest oir` (every extension), `gen`, `abi` |
| N7 | Output is deterministic: the same module gives a byte-identical object. | `docs/NATIVE-BACKEND.md:221` | Test `deterministic_macho_objects_in_both_modes` (`tests/object.rs:78`) |
| N8 | The epilogue immediately follows the body. | `func.rs:3086` | `debug_assert_eq!` (debug builds only) |
| N9 | `Unreachable` emits `brk #1`. In Fast mode, blocks ending in it are laid out after all others; block 0 stays first. | `func.rs:2962`, `:2864-2869` | Not enforced; corpus |

## 6. Register allocation

| # | Invariant | Established | Enforced |
|---|---|---|---|
| R1 | Reserved, never allocated: x15, x16, x17 (scratch); x8 (address temporary and indirect-result register); x29, x30; v29–v31; x18 never touched. Pools: x9–x14 and v16–v28 caller-saved; x19–x28 and v8–v15 callee-saved. | `func.rs:25-43` | By construction (masks). `difftest unwind` checks callee-saved preservation. |
| R2 | Values are block-local, so allocation is a linear scan per block. Spill slots are reused per block. | `func.rs:5-8`; `:2876-2878` | Relies on V12 (verifier) |
| R3 | A value live across a call (TLS address computations count as calls) gets a callee-saved register or a slot, never a caller-saved register. | `func.rs:988-1011`, `:766-775` | Not asserted. Test `caller_saved_homes_do_not_hold_values_across_calls` (`tests/limits.rs:220`) |
| R4 | A local's caller-saved home is used only if the local is live across no call. Values that outlive a call do not alias, or coalesce into, a caller-saved home. | `func.rs:2638-2646`, `:2669-2673`, `:1080-1101` | Same test; `shared_homes_*` tests (`tests/limits.rs:334-450`) |
| R5 | Two locals share a home only if their liveness never overlaps. The analysis is bounded (`DA_LIMIT_BITS`); over the bound there is no sharing. | `func.rs:2660-2760` | Tests `shared_homes_respect_aliases`, `..._coalescing`, `..._keep_a_local_read_after_its_coalescing_candidate`; `VILI_NATIVE_SHARE_HOMES=1` testing hook (`lib.rs:50`) |
| R6 | Eviction picks the furthest next use, never an operand of the current instruction, never at slot offsets > 32760, with no reloads. | `func.rs:845-897` | Test `eviction_under_pressure` (`tests/regalloc.rs:60`); corpus `149_register_pressure` |
| R7 | ABI register hints go only to single-use values with no call between definition and use, and never to values defined by a multi-result call. | `func.rs:1015-1063` | Not asserted. M3B defect record (`docs/NATIVE-BACKEND.md:256-258`), `difftest oirmem` |
| R8 | Locals that may be read before being written are zeroed in the prologue. In Fast mode a definite-assignment analysis may narrow the set (bounded). | `func.rs:2596-2636`, `:2848-2859` | `difftest`; M6 report |
| R9 | Baseline mode keeps every value and local in a slot and is the unoptimized reference. | `func.rs:14-16`, `:2643` | Every difftest suite runs `native-baseline` |

## 7. Stack allocation (frames, slots, alignment)

Frame layout (`func.rs:2985-3051`), from high to low addresses:

1. the frame record (`stp x29, x30, [sp,#-16]!; mov x29, sp`);
2. callee-saved pairs at `x29-16k`;
3. spill slots and stack slots, from `sp + outgoing` upward (above the local homes);
4. the outgoing argument area at `sp`.

| # | Invariant | Established | Enforced |
|---|---|---|---|
| S1 | The frame is a multiple of 16 and the outgoing area is rounded to 16, so `sp` stays 16-aligned. | `func.rs:2583`, `:2996` | By construction. Assumes the incoming `sp` is 16-aligned (ABI; **assumed, not checked**). |
| S2 | OIR slots have alignment ≤ 16, so aligning offsets from a 16-aligned `sp` gives the absolute alignment. | `func.rs:2783` | Verifier V10 (`verify.rs:175-177`) |
| S3 | `#align(N)` with N > 16 on the stack: lowering allocates a 16-aligned slot `N - 16` bytes larger and rounds its address up (`(p + N-1) & -N`). Every slot is created by `raw_temp` and addressed by `slot_addr`. Backends see only alignments ≤ 16. | `crates/vili/src/lower.rs:921-947`; WORKLOG "#align(N) above 16" | Structural: `new_slot` and `SlotAddr` occur only there (one call site each in `crates/vili/src`). No assertion stops a future direct `new_slot(.., 32)`; the verifier would reject it. `runtime/174_m7_align_above_16.odin` (all backends against official). |
| S4 | Statics and data with alignment up to 4096 get that alignment in the object (section/symbol alignment passed to `object`). | `macho.rs:120`, `:158` | Verifier V3/V5; runtime/174 |
| S5 | Frames of 16 MiB or more are refused. | `func.rs:455`, `:2786-2789`, `:2969-2972`, `:2997-2999` | Error. Test `frame_limit_is_an_error` (`tests/limits.rs:58`) |
| S6 | Frames larger than 4 KiB are probed page by page before `sp` moves. | `func.rs:2238`, `:3008-3021` | Test `large_frames_are_probed` (`tests/limits.rs:158`) |
| S7 | With `alloca`, slots are addressed from x28, a copy of `sp` taken after the prologue. x28 is removed from the pools and saved. Each `alloca` moves `sp` by the size rounded to 16, aligns the result up for alignments > 16, and leaves the outgoing area below. | `func.rs:2648-2653`, `:2795-2797`, `:2978-2980`, `:3033-3035`, `:1895-1912` | `debug_assert!` (`func.rs:1896`). `runtime/157_m7_alloca.odin`. **No stack probe** for `alloca` (WORKLOG: not checked whether a large size can step over the guard page). |
| S8 | In Fast mode, slots whose address is never taken after `oir::opt` get no frame space. | `func.rs:2779-2782` | `difftest oir` (`oir-opt` row) |

## 8. ABI handling (darwin arm64)

`crates/vili/src/abi.rs` is the only place that maps source signatures to OIR `Sig`s
(`abi.rs:1-3`). Backends assign `Sig::params` with plain scalar rules (`oir/src/lib.rs:126-129`).

| # | Invariant | Established | Enforced |
|---|---|---|---|
| A1 | HFA: 1–4 members of one float type, arrays, nested records and complex/quaternion types included, and no padding. Passed in consecutive v registers or entirely on the stack. | `abi.rs:96-139`, `:226-230`, `:283-299` | Unit test `classification`; `difftest abi`, `layout`; `tests/odin/abi/abi_aggregates.odin` |
| A2 | Other aggregates ≤ 16 bytes go in 1–2 x registers with no even-pair rounding, even at alignment 16; if they don't fit, all go on the stack (16-aligned there when their alignment is 16). | `abi.rs:231-235`, `:283-305` | `abi_aggregates.odin` (`c_a16`, `c_a16_stack`); `docs/ABI.md:32-51` |
| A3 | "Entirely on the stack" is expressed with filler parameters. The filler placement in `abi::Alloc` mirrors the backends' assignment. | `abi.rs:254-306`; backend `codegen_native/src/func.rs:275-305` | **Assumed, not checked**: the two algorithms are duplicated and nothing compares them in code. Covered by `difftest abi`/`layout` and unit test `fillers_and_results`. |
| A4 | Small-integer extension: in `Mode::C` only, `I8`/`I16` scalars (not bit_sets) carry `Sext`/`Zext`. The caller extends arguments (`place_g`), the callee extends results (`Term::Ret`/`RetN`). | `abi.rs:199-209`; `func.rs:1424-1437`, `:1453-1458`, `:2930-2959` | Verifier V7; `abi_extension.odin`; `difftest oir` (every extension) |
| A5 | Indirect results: the address is OIR parameter 0, passed in x8, not consuming x0. The caller writes x8 after all other arguments; the callee moves it out of x8 in the entry block. | `abi.rs:332-335`; `func.rs:287-291`, `:1494-1496`, `:2817-2821` | Verifier V9; unit test `fillers_and_results`; `difftest layout` |
| A6 | Context pointer: an Odin-convention signature has a trailing `Ptr` context. `"contextless"` uses the Odin aggregate rules but `CallConv::C`. | `abi.rs:355`, `:367-368` | Verifier V6 |
| A7 | Several results: a tuple returned like one value when it fits in registers (≤ 16 bytes or HFA). Otherwise all but the last go through trailing out-pointers (Odin convention only). | `abi.rs:318-331`, `:350-354` | `fillers_and_results`; `difftest layout` |
| A8 | Varargs: lowering applies C default promotions (f32 → f64; bool and integers narrower than 32 bits → i32; raw unions of 1/2/4/8 bytes → one integer). The backend puts every variadic argument on the stack in 8-byte slots and sign-extends narrow integers to 64 bits. | `lower/call.rs:300-331`; `func.rs:281-285`, `:1468-1490` | Verifier V15; `difftest oir` (variadics mixing i32/i64/f64); runtime/192. Other structs as `#c_vararg` are refused (`unsupported/m7_struct_c_vararg`). |
| A9 | Large aggregate arguments: `Mode::C` passes the address of a caller-made copy; `Mode::Odin` passes the original (relies on T8). | `docs/ABI.md:58`; `abi.rs:22-31` | `abi_aggregates.odin` (C callee modifies its copy) |
| A10 | Big-endian enums and bit_sets are native in registers and byte-swapped in memory. As `"c"` parameters or results they are refused. | `types/table.rs:475-485`; `lower.rs:1399-1406` | `unsupported/m7_c_proc_big_endian_enum` |

## 9. Invariants that are assumed but not checked

M7 listed 13. M7.5 reviewed each one: what now checks it, or why it stays unchecked.
"Debug builds" means `cargo build` without `--release`. The corpus is run with one in M7.5
(`target/debug/difftest corpus`), and that run found the Cranelift memset bug in item 13.

| # | M7 statement | M7.5 status | Mechanism and test |
|---|---|---|---|
| 1 | `oir::opt` output is not re-verified in production builds. | **Checked** in debug builds; in release builds with `VILI_VERIFY_OPT=1`. | `codegen_native/src/lib.rs` verifies each optimized function with `oir::verify::verify_func_of` before compiling it. The M7.5 corpus (721/721), ols and odin-http pass with it on. |
| 2 | Indirect-call signatures (`Module::sigs`) are never passed to `check_sig`. | **Checked** (always). | `verify_module` runs `check_sig` on every entry of `m.sigs`. Negative tests: `crates/oir/tests/verify_negative.rs` ("odin signature without context", "indirect result not first", "too many integer results"). |
| 3 | The ABI filler algorithm mirrors the backend's assignment, with nothing tying them together. | **Checked** against the native backend: in debug builds on every lowered signature, and in a release unit test. Not checked against Cranelift. | `abi::Alloc` records the location it predicts for each parameter; `check_locations` compares them with `codegen_native::param_locations`. Unit test `abi::tests::filler_placement_matches_the_backend` (4,000 generated signatures; a deliberately broken rule makes it fail). Cranelift assigns registers itself: only `difftest abi` covers it. |
| 4 | Atomic address alignment, and `AtomicRmw`/`AtomicCas` orderings, are not re-checked in OIR. | **Partly checked.** CAS failure orderings that release are refused by the verifier. Alignment is checked dynamically by the interpreter. A compiled program does not check it. RMW orderings are all valid. | Verifier case "cas failure ordering that releases"; interpreter unit test `misaligned_atomics_are_refused`. |
| 5 | `Unreachable` is unreachable: trusted from the frontend. | **Unchanged by design.** The interpreter traps if it is reached (`TrapKind::Unreachable`); compiled code traps (`brk`). | Executing it is a trap, not undefined behaviour, so a frontend mistake shows up as a crash in difftest. |
| 6 | Templates are never lowered only because the checker never marks them checked. | **Checked** (always). | `lower.rs` asserts `!p.poly` before lowering a procedure body. |
| 7 | Polymorphic instance keys assume `format!("{bindings:?}")` is injective. | **Checked** in debug builds. | `Checker::check_instance_key` keeps the bindings behind each key and asserts that a reused key comes from equal bindings (procedures and records). The debug corpus run exercises it. |
| 8 | Destination-written-last (N5) and narrow upper bits (N6) have no assertion. | **Unchanged.** | Asserting either in the backend would need a per-instruction model of register contents, which the single-pass allocator does not keep. Still covered only by execution (difftest, every backend). |
| 9 | Incoming `sp` is 16-aligned (S1). | **Unchanged: an ABI guarantee.** | AAPCS64 and Apple's ABI require it of every caller. A check would cost an instruction in every prologue. |
| 10 | `alloca` has no stack probe (S7). | **Unchanged; a known limitation.** | A large `alloca` (or frame) could step over the guard page. Clang emits `___chkstk_darwin` probes on Apple platforms for large frames; Vili does not. Recorded in `KNOWN-LIMITATIONS.md`. |
| 11 | Checker facts used by lowering (T1) are not validated. | **Unchanged.** | A missing fact is an `[internal-error]` diagnostic (`guard::guarded`), never wrong code. |
| 12 | Loop-depth weights assume back edges in block order. | **Unchanged: affects performance only.** | — |
| 13 | The `alloca` frame-base and epilogue-position assertions are `debug_assert!`s. | **Checked** (always). | Both, and the native backend's cross-block local assertion, are now `assert!`. Running the corpus with a debug build also found that the Cranelift backend passed an `i32` fill byte to `call_memset`, which takes an `i8`. That is invalid Cranelift IR, and only Cranelift's verifier (on in debug builds) reported it. Fixed in `codegen_cranelift/src/lib.rs`. |

M7's text of this section, for comparison, is in git history (`docs/INVARIANTS.md` at `d960501`).
