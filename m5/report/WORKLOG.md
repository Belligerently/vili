# M5 working log (raw notes for the M5 report)

Running record of compiler changes, miscompiles found and deviations, kept while the
work happens (so the report does not depend on memory).

## Miscompiles / wrong behaviour found in earlier milestones

| ID | Found while | Description | Fix | Regression test |
|----|-------------|-------------|-----|-----------------|
| MC-1 | core:fmt hello (reflect.odin) | integer -> boolean conversion truncated instead of `!= 0` (`bool(256)` was false; official: true). Boolean -> integer of a `b8`..`b64` holding a non-0/1 bit pattern likewise. | `lower/ops.rs` `convert`: `icmp ne 0` + zext (upstream `lb_emit_conv`) | tests/odin/runtime/031_bool_conversions.odin |
| MC-2 | core:fmt hello (fmt.odin) | default import name was the imported package's declared name, not the last path element (`import "core:math/bits"` must declare `bits`; package is `math_bits`). Rejection, not a miscompile. | `check/decl.rs` import name = last element of the directory path (upstream `path_to_entity_name`) | runtime_package/002_import_name_from_path |

## Miscompiles / divergences found in M5's own new code (fixed before the end of M5)

| ID | Found by | Description | Fix | Regression test |
|----|----------|-------------|-----|-----------------|
| MC-3 | new difftest 032 | A scalar global of an endian-specific type (`be_global: u32be = 0x0a0b0c0d`) was initialised in native byte order (read back byte-swapped). | `lower.rs` `const_bits_of`: endian-aware bits for scalar OIR globals and static scalars | tests/odin/runtime/032_reverse_logical_endian.odin |
| MC-4 | corpus 026 (cranelift) | An `f32` signalling-NaN constant (`f32(0h7F80_0001)`) became quiet (`0x7FC00001`): `Fconst` carries an f64 the backends narrow in hardware. Official keeps the exact bits. Native backend happened to be right only through a different path. | `lower.rs` `constant`: an f32 NaN is materialised from its exact bits (`floatbits::f64_to_f32`) | tests/odin/runtime/026_hex_float_nan_payloads.odin |
| MC-5 | corpus 026/027 (both backends) | Internal error "integral constant" lowering an `f16` (or `f16le/be`) constant: `f16` is an `I16` in OIR. | `lower.rs` `constant`: f16 constants as their binary16 bits | tests/odin/runtime/027_f16_endian_conversions.odin |
| D-1 | corpus 025 | `f == g` with `f: P1`, `g: P2` (procedure types differing only in parameter names) refused ("Mismatched types"), then `==` on procedure values refused entirely. Official accepts both; `<` on procedures refused by both (same message). | `check/expr.rs`: unify mutually assignable procedure/pointer types; procedures comparable with `==`/`!=` | tests/odin/runtime/025_proc_type_identity.odin |
| D-2 | new test 031 (oracle disagreed with the test) | `b32(i64(1))` (typed integer constant cast to a boolean) accepted; official refuses (only boolean constants are representable as booleans). Conversely `b8(true)` / `b16(b8(true))` were refused; official accepts. | `check/convert.rs`: any boolean to any boolean; `b8`..`b64` constant targets go through representability | reject/m5_cast_int_constant_to_boolean.odin; runtime/031 |
| D-3 | new test 034 | Constant float cast to an enum (`Flag(f64(2))`) refused; official accepts (integral value). | `check/convert.rs` `represent`: (Float, Enum) | runtime/034 |
| D-4 | new test 034 | Basic constant cast to an array / `#simd` type (`(#simd[4]u8)(u8(1))`, `([3]f32)(1.5)`) refused. Official: allowed; the `#simd` result stays constant, the array result is a run-time value ("is not a compile-time known constant" as a constant's value). | `check/convert.rs` cast; `lower.rs` `conversion` broadcasts | runtime/034; reject/m5_array_cast_is_not_constant.odin |
| D-5 | new test 034 | More than two `for in` identifiers: Vili gave a syntax error at the second name; iterator calls were not limited to one fewer than their results. Official: "Expected a maximum of N identifier(s)" at the first one too many (checker). | `parser.rs` parses any number; `check/stmt.rs` limit | reject/m5_for_in_too_many_identifiers.odin, reject/m5_iterator_for_too_many_identifiers.odin |
| D-6 | new test 034 | `intrinsics.reverse_bits` unsupported; `count_*` refused booleans, enums and bit_sets (upstream: any integer-like type). | `check/intrinsics.rs`; `lower/wide.rs` `reverse_bits` (mask-and-shift per byte + `Bswap`, 128-bit by halves) | runtime/034, runtime/035 |
| MC-6 | p11_strings_builder (`strings.contains`) | Default values of named results (`-> (hash: u32 = 0, pow: u32 = 1)`) were silently ignored: `pow` started at 0, so every substring search of two or more bytes failed. | named-result defaults stored at entry (upstream `lb_begin_procedure_body`); a grouped default (`-> (a, b: int = 1)`) refused as upstream | runtime/036_named_result_defaults.odin; reject/m5_grouped_result_default.odin |
| MC-7 | p06_file_io (every `core:os` call reported an error) | `#shared_nil` unions: storing a variant whose value is nil (`General_Error.None` into `Error`) kept the variant's tag, so the union compared unequal to `nil`. Upstream `lb_emit_store_union_variant` makes the whole union nil at run time. | `lower/unions.rs` `make_union_ex`: the tag is multiplied by `variant != nil` for run-time stores; constant paths keep the tag, as upstream | runtime/039_shared_nil_unions.odin |
| MC-8 | p10_errors (crash in fmt) | A union value stored into another union of which it is a variant took the variant-to-union path with the wrong source type: corrupt tag. | `lower.rs` `coerce`: union -> enclosing union goes through `make_union` | runtime/041_union_as_variant.odin |
| ICE-1 | p08_packages | A package global whose address is taken only from another package (`&g.counter`, any-boxing `g.counter`) was not marked address-taken: internal error while lowering. | `check` `note_addr_taken` covers package selectors (AddrOf, slicing, any-boxing) | runtime_package/001_cross_package_state |
| ICE-2 | test 039 (pre-dates M5's union work: reproduced on the build before it) | A global of union type initialised with a constant variant: internal error "Union is not a scalar type". | `lower/statics.rs` writes the variant and the tag (`union_tag`); the checker routes non-constant variant values to run-time initialisation | runtime/039_shared_nil_unions.odin |
| D-7 | test 039 (suspected, not confirmed) | Native and native-baseline disagreed on `Inner(Gen.None)` on an intermediate build; suspected cause: the old MC-8 path read beyond the source temporary. It disappeared once constant conversions to unions matched upstream (tag kept); all three backends now equal official. | as MC-8 plus the constant-conversion change | runtime/039 |
| D-8 | p09_callbacks | `rawptr(proc_value)` (in `append_elem` for a `[dynamic]Handler`) refused; procedure <-> `rawptr` and procedure <-> procedure casts are allowed upstream. | `types/table.rs` `convertible` | runtime/044_procedure_casts_and_groups.odin |
| D-9 | p09_callbacks | A procedure group whose candidates take `less: proc(i, j: E) -> bool` refused every call (the parameter was matched as a polymorphic pattern by exact type, so `proc(a, b: string)` failed on parameter names); a procedure literal argument was declared twice when a group described it per candidate (internal error). Ranking: a variadic element now ranks just below a direct argument in polymorphic candidates (`append(&hs, h)` was ambiguous). | `check/poly.rs` non-polymorphic parameters bind nothing; `check/aggr.rs` a literal is checked once; `group_fit` scores scaled as `group_member_score` | runtime/044 |
| D-10 | p04_generics | Names of polymorphic record instances printed `Fixed(3)` / `Stack(int)`; official `Fixed($N=3)` / `Stack($T=int)` (upstream `write_type_to_string` of the parameter tuple, constants as exact values: `$F=3.0/2`, `$C=1` for an enum, `$Q=120` for a rune, long strings shortened). An untyped float argument is bound as its exact value (`1.0/10`, not the rounded f64), also in the canonical name. Enum record arguments by implicit selector (`.Green`) refused. | `check/poly_record.rs` | runtime/046_poly_instances_and_inference.odin |

## Features added for the core:fmt hello world (in order)

1. `intrinsics.type_is_superset_of` (upstream semantics: enums by member name+value, unions by variant prefix).
2. `intrinsics.constant_log2` (bit length of the magnitude minus one, as `big_int_log2`).
3. Aliases of built-in procedures/intrinsics and of procedures/groups (`log2 :: intrinsics.constant_log2`).
4. Enumerated arrays `[Enum]T` and `#sparse [Enum]T` (type, layout, canonical name, type info `Type_Info_Enumerated_Array`, `len`, literals with enum indices).
5. Comparisons of `rawptr` with other pointers (`out.data == b`).
6. `switch` on pointers, multi-pointers, `rawptr` and procedure values.
7. Procedure-group calls with named arguments, `..spread`, variadic members (per-member matching, upstream `assign_score_function` ordering for variadic elements).
8. `map[typeid]T` / procedure keys (fixed-size hasher).
9. `any{data, id}` compound literals.
10. `x.?` on single-variant unions (incl. `v, ok := x.?`, `or_else`).
11. Ranged array-literal elements `lo..=hi = v` / `lo..<hi = v` (and constant global tables).
12. Slicing a named string / slice type keeps the named type (upstream).
13. 128-bit integer `count_ones/zeros`, `count_trailing/leading_zeros`, `byte_swap`.
14. `bit_set`s of up to 128 bits: types, layout, copies, transmutes and `for in`; other operations on >64-bit sets give an explicit unsupported diagnostic.
15. `for e in bit_set` for every bit_set size (upstream lowering: snapshot masked set, lowest member first).
16. All boolean types (`b8`..`b64`) convert to/from integers.
17. `cstring16` casts (`rawptr`, `^u16`, `[^]u16`) and `cstring16 -> string16` (`runtime.cstring16_to_string16`); `[]u16 -> string16`.
18. `for a, b in next(&it)` iterator loops (last result boolean; upstream `lb_build_range_tuple`).
19. Polymorphic procedures declared inside procedure bodies (templates capturing the enclosing constants; instantiated per call).
20. Slicing / iterating through `^string`.
21. Endian-specific integer and 32/64-bit float arithmetic and comparisons (operate in the native type, upstream semantics); endian constants (big-endian byte order, statics too).
22. `&&=` / `||=` (upstream `lb_build_assign_stmt`: short-circuit value of `x && y`, then the target's address is evaluated and stored; target evaluated twice as upstream).
23. `#reverse for` over arrays, slices, dynamic arrays and strings (`runtime.string_decode_last_rune`); upstream diagnostics for maps / iterator calls; bit_sets: explicit unsupported.
24. Runtime helper lookup also searches the runtime's `@(private="file")` declarations (Vili's f16 lowering calls `f16_to_f32`, which upstream's LLVM path does not need).
25. `string16`: indexing (`u16`), slicing, constants (UTF-16 encoded data with a terminating 0 unit; `cstring16` constants), statics.
26. Procedure-group resolution checks untyped constant arguments of polymorphic parameters against the instantiated parameter type (`copy(buf[:], "µ")` is not `copy_slice`).
27. Enum values as indices (upstream `check_index_value`).
28. `abs` of 128-bit integers.
29. Implicit selector expressions with a union hint (the one enum variant declaring the member; upstream `attempt_implicit_selector_expr`).
30. Enum casts to/from enums, floats and booleans (upstream `core_type` of an enum is its integer base).
31. Multi-value `return f()` and `or_return` accept assignable (not only identical) types (`io.Error` -> `os.Error` union, `Allocator_Error` -> `os.Error`).
32. A block's constants, types and procedures are checked before its other statements (upstream `check_scope_decls`): use before declaration in a block works; constants cannot see the block's variables (as upstream).
33. A procedure value matches a union variant whose base type is its type (upstream `check_distance_between_types`).
34. Scalar constants of array / `#simd` type (broadcast), in code and statics.
35. Type information records `Type_Info_Complex`, `Type_Info_Quaternion`, `Type_Info_Enumerated_Array`.
36. Foreign procedures declared more than once (same link name, same machine signature) share one extern (upstream shares one LLVM declaration); differing signatures: explicit internal diagnostic.
37. Enumerated arrays `[Enum]T` / `#sparse[Enum]T`: indexing (constant, variable, through pointers; the minimum is subtracted in the enum's type before widening, as upstream `lb_build_addr`), aggregate ABI and HFA classification. `unsupported/016_enumerated_array.odin` removed (now supported, covered by runtime/033); `unsupported/028_multiple_constant_declaration.odin` added in its place.
38. `for x in Enum.A..=Enum.C` ranges over enum values.
39. Regression tests added for the hello-world features: runtime/031–035, reject/m5_* (5).

Result (2026-12-15): `work/m5/hello/hello.odin` (unmodified `core:fmt` hello world) compiles,
links and runs; stdout, stderr and exit code identical to official `-o:none`.
Binary 522,856 B (official -o:none 485,352 B).

### After the hello world: practical programs (p01-p12)

40. Parameter defaults checked at declaration, in the declaring package's scope (`amode: Flags = F_OK` in core:sys/posix).
41. Typed `#c_vararg ..T` (each argument converted to T, then the C promotions; bit_set -> its integer). Elements other than integers, booleans, f32/f64, cstrings, pointers, enums and bit_sets: explicit unsupported.
42. Foreign redeclaration of one link name with incompatible signatures refused (upstream `are_signatures_similar_enough`); compatible ones share one extern.
43. Multi-result calls as arguments (`f(g())` with `g` returning several values), at any position including variadic; each tuple call evaluated once.
44. Comparison of a union with one of its variants (the variant converted to the union).
45. `unreachable()` (= `intrinsics.trap()`, diverging).
46. Type predicates: `type_is_comparable`, `type_is_simple_compare`, `type_is_endian_platform/little/big`, `type_is_any`, `type_is_bit_set`, `type_is_cstring(16)`, `type_is_string16`, `type_is_dynamic_array`, `type_is_enumerated_array`, `type_is_map`, `type_is_multi_pointer`, `type_is_typeid`, `type_is_simd_vector`, `type_is_named`, `type_is_complex`, `type_is_quaternion`, `type_is_matrix`, `type_is_rune`; `type_integer_to_unsigned` / `type_integer_to_signed` (type-valued). `simple_compare` covers endian integers (affects typeinfo flags and equality procedures).
47. `when` statements: termination follows the constant-chosen branch; constants declared in a `when` inside a procedure are collected with the block's constants.
48. Polymorphic inference: implicit-selector / untyped-compound arguments take the parameter's type as hint (`.Ordered` for `$KIND: Sort_Kind`); `..$T` inferred from the variadic arguments (or a `..spread` slice's element); `proc(T) -> $U` patterns.
49. Procedure <-> `rawptr` and procedure <-> procedure casts.
50. LLVM intrinsics declared as foreign procedures (`foreign _ { @(link_name="llvm.sin.f64") ... }`, `default_calling_convention="none"`): the scalar f32/f64 math intrinsics that LLVM itself lowers to a libm call or to one exactly rounded instruction call the equal libm function (`sin`, `sinf`, `fma` for `fmuladd`, `fmax` for `maxnum`, ...). Every other `llvm.*` name (f16 and vector forms, bit operations, target intrinsics) is refused with an explicit diagnostic when a program reaches its declaration.
52. Any name for the initial package (Vili required `package main` since M1; found classifying upstream `tests/issues`, most of which use other names). Package names must be unique in a program, reported at the later package's first `package` clause as upstream (`Duplicate declaration of 'package fmt'`); before, a root package named like an imported one reached the OIR verifier (internal error "duplicate symbol", not a miscompile). `ODIN_BUILD_PROJECT_NAME` is the initial package's directory name (was ""). Tests: runtime/047_package_not_named_main, reject/m5_duplicate_package_name.
53. Library packages are the non-initial packages of `base:`, `core:` and `vendor:` (as ON-DEMAND-CHECKING.md states); before, every package under the Odin root was one, including the initial package, so 21 upstream `tests/issues` programs were refused with "Undefined entry point procedure 'main'" (found by the real-world classification; a wrong rejection, not a miscompile). Test: crates/vili/tests/init_package.rs (an initial package under the root is checked completely, including an error in an unused procedure).
54. A package-level type alias used inside its own value (`Node_Ptr :: ^Node` with `Node :: struct { next: Node_Ptr }`, an alias of a struct naming it through a pointer, `Table :: map[string]Value` with `Value :: union{^Table, ...}`) is re-resolved in its own scope when reached while in progress; a real cycle (`A :: B; B :: A`, `P :: ^P`, a struct containing itself through an alias) is still refused. Before, "Cyclic reference" was reported for upstream tests/issues 5043, 5097, 5097-2 and 7037 (a common C-binding pattern). Test: runtime/048_recursive_type_aliases. Deviation: `P :: ^P` is reported at 2:1, official at 2:7 ("Invalid type usage"), unchanged from M4.
55. Untyped constant into a union: the variant with the least upstream distance (1 default type, 2 same family, 3 another family that represents it), ambiguous when tied (upstream `convert_to_typed`). Before, only the default type's variant was taken, so `v: union{^Table, ^List, i64} = 5` was refused. Tests: runtime/049_untyped_constant_union_variants, reject/m5_union_untyped_ambiguous.
56. `foreign _ { ... }` in a procedure body; a foreign declaration whose link name an emitted procedure of the program defines calls that procedure (same machine signature required, else an explicit unsupported diagnostic). Before: "Undeclared name: _", then the OIR verifier's "duplicate symbol" internal error (tests/issues 7798). Test: runtime/050_foreign_declaration_of_local_export.
57. `for init; x in y` / `for init; k, v in m` (upstream `parse_for_stmt`), kept as a block holding the initial statement and the range loop (core:encoding/json `unparse.odin`, karl2d). Before: syntax error "Expected ';', got ','".
58. A newline before a record's `where` clause (upstream `skip_possible_newline_for_literal` includes `where`; core:container/handle_map).
59. File-scope `when` blocks whose condition names a constant declared by a later-decided `when` (an `else when` branch of an earlier chain) are decided after it; a failed package-level resolution leaves the symbol pending so it can be retried. Before: "Undeclared name" (karl2d's audio and render backend choosers). Undeclared names are still reported once no `when` can be decided.
60. `#all_or_none` structs: type identity, type names, canonical names, type-info flag bit 2, and the literal check at the last element ("All or none of the fields must be assigned ..."). Before: unsupported.
61. Procedure assignability through offset-zero `using` subtypes (upstream `check_proc_params_assignable`): `proc(^Derived) -> bool` to `proc(^Base) -> bool` when `Derived`'s `using` field at offset 0 is `Base`. Deviation: only a first field (or any field of a `#raw_union`) counts as offset 0; upstream also accepts a `using` field after empty fields (Vili refuses that, never miscompiles).
62. Non-polymorphic procedures in constant compound literals (`BACKEND :: Interface{init = core_init, ...}`). Before: "Expected a constant value for this constant declaration".
Tests (57–62): runtime/051_for_init_range_where_when, runtime/052_all_or_none_and_procedure_subtypes, reject/m5_all_or_none_missing_field.
51. Regression tests: runtime/037-046, runtime_package/001, reject/m5_foreign_redeclaration_different_types, reject/m5_multi_result_argument_type, reject/m5_integer_to_signed_uintptr, unsupported/031_endian_enum_base, unsupported/032_llvm_intrinsic_unmapped.

Harness (step 7): `m5/scripts/classify_programs.sh` classifies existing programs against official (bash 3.2's `set -u` treats an empty array as unbound; the first run stopped after one target and was discarded).

Harness: a new `runtime_package/` suite (multi-package programs with base:runtime). Pre-existing harness defect fixed: `official_build_dir` keyed its cache on top-level files only, so an edit inside an imported subpackage reused a stale official build; the key now covers every file below the directory.

## Deviations (documented)

- `#type_assert` / `#no_type_assert` accepted; Vili keeps the type-assertion check (upstream removes it under `#no_type_assert`).
- `f16` arithmetic, endian-type arithmetic and complex/quaternion arithmetic: explicit unsupported diagnostics; conversions supported.
- `__ODIN_LLVM_F16_SUPPORTED` is false in Vili (f16 handled through runtime helpers).
- i128 -> f32/f16 conversions refused (no `__floattisf` in base:runtime).
- Operations other than copy/transmute/`for in` on bit_sets wider than 64 bits: explicit unsupported diagnostic.
- Forward references *among* a block's constants (`A :: B + 1; B :: 2` inside a procedure) are not resolved (upstream resolves them lazily); uses of block constants from the block's statements before their declaration work.
- `f16` endian types (`f16le`/`f16be`) and 128-bit endian integers: arithmetic still refused (explicit diagnostic).
- Explicit cast of an untyped constant to a `#simd` type (`simd.u8x16(0xff)`) is refused; typed-constant broadcast form works.
- Read-only string16 data is emitted with 1-byte alignment (AArch64 loads need none).
- Shifts of endian-specific integers: not yet (falls to the integer path's checks).
- Two-variable interval loops (`for v, i in 0..<3`, accepted by official): explicit unsupported diagnostic (since M1).
- SIMD reductions (`intrinsics.simd_reduce_*`) and most other SIMD intrinsics: explicit unsupported diagnostic (SIMD breadth is M8).
- `enum u16be` / `bit_set[...; u32be]` (endian-specific base or underlying types): explicit unsupported (Vili previously gave a wrong type error).
- Atomics (`intrinsics.atomic_*`, used by `core:sync`): explicit unsupported; real atomics are the M6 LSE work. Blocks p07_memory.
- `#soa` types: explicit unsupported (M8). Blocks p05_reflection (`reflect.struct_fields_zipped` returns `#soa[]Struct_Field`).
- Multi-result call arguments: every tuple-valued argument call is evaluated before the call's other arguments (upstream evaluates arguments left to right). Differs only when another argument has side effects that the tuple call observes.
- A multi-result call in a `#c_vararg` position: explicit unsupported.
- `#shared_nil` unions: a wide (> 64-bit) bit_set variant is never treated as nil; the payload bytes of a nil `any`/slice variant are not zeroed (only the tag is).
- LLVM math intrinsics mapped to libm: `llvm.maxnum`/`minnum` -> `fmax`/`fmin` (same NaN handling; signed-zero choice as the libm implementation).

## Test corrections (not weakening)

- `parser::tests::unsupported_is_not_syntax` used `0h1` as "valid Odin outside Vili's support". The
  official compiler rejects it ("Syntax Error: Invalid hexadecimal float, expected 4, 8, or 16
  digits, got 1"), and since the M5 f16 literal work Vili does too. The test now uses a construct
  the official compiler accepts (`A, B :: 1, 2`, still unsupported by Vili), and a new test
  `hex_float_digit_count_is_syntax` pins the oracle's behaviour for `0h1`.
