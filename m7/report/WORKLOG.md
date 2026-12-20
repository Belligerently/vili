# M7 work log (raw notes for the report)

Running notes, written as work happens. The M7 report is written from these and the
results files; nothing here is a claim until it is checked there.

## Language features and fixes

### `[dynamic; N]T` (fixed-capacity dynamic arrays)
- New `TypeKind::FixedDynArray { cap, elem }`, core `FixedDynArray`.
- Layout follows upstream `type_size_of_internal`: data `[cap]elem` at 0, `len: int` at the
  data size rounded up to 8, the whole aligned to max(8, align(elem)).
- Canonical name `[dynamic;N]T` (upstream `write_type_to_canonical_string`), display name
  `[dynamic; N]T`.
- `Type_Info_Fixed_Capacity_Dynamic_Array` {elem, elem_size, capacity, len_offset}.
- Checked: indexing (addressable as the array is; run-time check against `len`, no
  compile-time range), slicing (addressable only; upstream's message), `len` (value),
  `cap` (constant, also of the type), `for` by value / by reference / `#reverse` (in place,
  `len` re-read each iteration), literals (positional and indexed, at most N; `len` is the
  highest index set plus one), polymorphic patterns `$T/[dynamic; $N]$E` (the runtime's
  `append`/`pop`/`inject_at`/... groups), `raw_data(&a)`, `type_is_fixed_capacity_dynamic_array`.
- Not comparable (upstream `is_type_comparable`), no nil value.
- Globals with a literal initializer are initialised at startup, not as static data.
- Not done: `#soa[dynamic; N]T` (`#soa` is unsupported), `type_fixed_capacity_dynamic_array_len_offset`.
- Tests: runtime/132, reject m7_fixed_dyn_* (4).

### Enum arithmetic (wrong rejection found by odin-http after nbio got further)
- Upstream `is_type_numeric` takes an enum's base type: `+ - * /` and unary `+ -` apply to
  enums; `& | ~ &~` too (core type); `%`/`%%` do not. Vili rejected all of them on enums.
  Pre-existing in alpha.2; hidden in REALWORLD because `core:nbio` stopped first.
- Tests: runtime/133, reject m7_enum_mod.

### `intrinsics.type_has_field`, `type_field_type`, `type_merge`
- Field lookup: structs (direct, then `using` breadth first) and `any`; types with no fields
  answer false. Arrays, #simd, dynamic arrays, maps, complex/quaternion (which upstream gives
  fields) are refused as unsupported rather than answered.
- `type_merge`: first union's variants, then the second's not identical to one of them;
  kinds must match; larger `#align`.
- Diagnostic difference: for a non-union argument of `type_merge` at a declaration, upstream's
  first error (by position) is a follow-on "Invalid declaration value" at the declaration;
  Vili reports the cause at the argument (upstream's second error). Not covered by a reject
  test for that reason.
- Tests: runtime/134, reject m7_type_field_type_missing, m7_type_has_field_not_constant.

### Order-independent block constants (odin-http cookie.odin)
- Upstream `check_scope_decls` makes a block's `::` declarations order-independent: a nested
  procedure's signature may name a type declared later in the block, a constant a later
  constant. Vili hoisted them ahead of the block's other statements but checked them in
  source order ("Vili does not yet resolve forward references among them").
- Now: each single-name `N :: v` of a block is declared first as `SymKind::LocalPending` and
  checked when first named (in its block's scopes, its procedure bodies deferred to that
  block's end) or in order. Cycles report "Cyclic reference" at the first, as upstream's
  first error position. Multi-name lists, attributed declarations and `when` blocks keep
  the previous in-order handling.
- Tests: runtime/135, reject m7_block_const_cycle, m7_block_const_variable. Full corpus
  468/468 after the change.

### Indexing through `^string` / `^string16` (odin-http cookie.odin)
- Upstream dereferences any pointer before indexing (`type_deref`); Vili only did so for
  arrays, slices, dynamic arrays and maps, rejecting `cookies[i]` on `cookies: ^string`.
  Wrong rejection present in alpha.2. Lowering already handled it (M5, for slicing).
- Test: runtime/136.

### Composite map keys (odin-http handlers.odin `map[net.Address]int`)
- Vili refused map keys other than integers, booleans, enums, bit_sets, pointers, procs,
  typeids, floats and strings. Upstream accepts any comparable key; its hasher
  (`lb_hasher_proc_for_type`) hashes simple-compare types bytewise and otherwise threads the
  seed through each struct field's, the held union variant's (nil: the seed) or each array
  element's own hasher.
- Now: `KeyHash::Composite` generates that hasher; equality reuses the M5 generated equality
  procedures. Raw hash values checked equal to official's with `type_hasher_proc`.
- Map iteration order depends on the map's data address (`map_seed_from_map_data`) and
  differs between runs of the same official binary, so tests print order-independent results.
- Test: runtime/137.
- Upstream observation (not a Vili difference; not reported upstream): a nil union key
  hashes to the map's seed unchanged, and when the seed's top bit is set the runtime's
  `map_hash_is_valid` treats the entry as a tombstone, so `for k, v in m` skips it while
  `m[nil]` still finds it. The official binary shows it in about half its runs; Vili's
  output matches for each run since the hash is the same. The test avoids iterating a nil key.

### Iterating over an enum type (odin-http http.odin `for r in Method`)
- Was refused as unsupported. Now checked as upstream `check_range_stmt` (enum types only,
  "Cannot iterate over the type" otherwise; not by reference; type info added) and lowered
  as `lb_build_range_enum`: the field values in declaration order, duplicates included,
  from a constant `i64` table, the second variable the index.
- `#reverse for e in E` is a syntax error in both compilers at this pin, so the
  "#reverse for is not supported for enum types" check is unreachable here.
- Tests: runtime/138, reject m7_iterate_non_enum_type, m7_iterate_enum_by_ref.

### Procedure-type specializations (odin-http `nbio.send_poly`)
- `cb: $C/proc(op: ^Operation, p: T)` failed: the specialization was compared by interned
  type id, and procedure types interned with different parameter names are different ids
  (as upstream's typeids are). Now compared by type identity for procedure types
  (upstream `are_types_identical` ignores names).
- Known diagnostic difference: for a callback whose parameter type contradicts an earlier
  argument (`call(3, proc(^Op, string))`), upstream's first error is at the earlier
  argument ("Cannot convert '3' to 'string'"), Vili's at the callback ("Cannot determine
  polymorphic type"). Both reject.
- Test: runtime/139.
- Reclassified: `unsupported/021_enum_type_iteration.odin` asserted Vili's refusal of this
  feature; it was moved to `run/332_m7_enum_type_iteration.odin` and now compares output
  with official (extended to print values and indexes). No other test was reclassified.

### `auto_cast` (odin-http server.odin)
- Was refused at every use. Now as upstream: the operand checked with the expected type
  and, when there is one, cast to it by the explicit-cast rules (`conversion`); otherwise
  the operand unchanged. Lowered as a conversion.
- Related fix: the right operand of a binary expression whose left operand is untyped now
  receives the outer type hint (upstream `check_binary_expr` with `use_lhs_as_type_hint`,
  the form every binary expression uses); Vili passed none, so
  `r: i16 = 3 + auto_cast n` was rejected.
- Not done: upstream's polymorphic-argument scoring of `auto_cast` arguments
  (`MAXIMUM_TYPE_DISTANCE` in `check_distance_between_types`, for procedure groups).
- Tests: runtime/140, reject m7_auto_cast_invalid. Corpus 479/479.

### Atomics (odin-http `core:sync`; `atomic_thread_fence` alone blocked 37 stdlib packages)
- OIR: `AtomicLoad`, `AtomicStore`, `AtomicRmw {Add, Sub, And, Nand, Or, Xor, Xchg}`,
  `AtomicCas` (success and failure orderings), `Fence {order, thread}` on I8..I64, with the
  six Odin orderings (`oir::AtomicOrder`). The verifier rejects release loads, acquire
  stores and relaxed fences. The optimizer never forwards across or removes them: they
  escape their slots and have effects. The interpreter runs them single-threaded.
- Native backend (ARMv8.1 LSE; every Apple M-series CPU has it): `ldar`/`stlr` for
  non-relaxed loads and stores, plain `ldr`/`str` for relaxed; `ldadd`/`ldclr`/`ldset`/
  `ldeor`/`swp` with the A/L suffixes the ordering asks for (`sub` = `ldadd` of the
  negation, `and` = `ldclr` of the complement); `nand`, which LSE lacks, is a `cas` loop;
  `cas` for compare-exchange (acquire if either ordering acquires, release if success
  releases); `dmb ishld` for acquire fences, `dmb ish` otherwise; signal fences emit
  nothing. Encodings checked bit-for-bit against `clang -march=armv8.1-a` (unit test).
- Cranelift: its `atomic_*` instructions with `has_lse` on; all sequentially consistent
  (Cranelift has no weaker orderings), which is stronger than asked and correct.
- Checker, following upstream `check_builtin_procedure`: pointer argument (not a
  multi-pointer); valid atomic types (integer, float, boolean, pointer-like, enum,
  bit_set); lock-free (size a power of two ≤ 16, aligned to its size); a field of a
  `#packed` struct and addresses taken in place that are known to be less aligned than
  the size (`check_atomic_address_alignment`) are rejected; constant
  `Atomic_Memory_Order` arguments; illegal orderings for loads, stores and fences; the
  compare-exchange success/failure pairing table; integer-like, platform-endian types
  for arithmetic; comparable types for compare-exchange, which is `#optional_ok`
  `(T, bool)`. Floats are compared and exchanged by their bits.
- Not done:
  - 16-byte atomics (`u128`, `complex128`), which official accepts on arm64, are
    refused with an explicit "not supported by Vili yet" diagnostic.
  - Upstream's `@(rodata)` write check: Vili does not track `@(rodata)` on variables yet.
  - A variable's own `@(align)` is not used to raise its known alignment.
  - Upstream's warning when a local's address is only taken by atomics is not emitted.
  - A weak compare-exchange never fails spuriously, which the semantics allow.
- `intrinsics.cpu_relax` (spin loops in `core:sync`): `isb` on arm64, as upstream; no-op
  in Cranelift and the interpreter. New OIR instruction `SpinHint`.
- Intrinsic arity errors are now reported at the closing parenthesis with upstream's
  "Too few/Too many arguments for 'X', expected N, got M" (was the callee).
- Multithreaded check: 8 threads × 200k iterations of seq_cst and relaxed counters, a
  compare-exchange spinlock guarding a plain counter, a compare-exchange max loop,
  release/acquire message passing and `core:sync` Mutex/Wait_Group. It matched official
  in 10/10 runs on native, native-baseline and Cranelift. Control: the same program with
  a plain `+=` counter lost ~30% of increments (1.11–1.15M of 1.6M), so the test detects
  missing atomicity. The ordering tests show only what this hardware exhibited in these
  runs; they do not prove that weaker orderings are placed correctly in every case.
- Diagnostics: 24 invalid uses compared with official; 22 match position and message. The
  other two differ only after an error: for compare-exchange on a struct, official's first
  error is a follow-on assignment-count error. The other was the arity position, now
  fixed.
- Tests: runtime/141 (all operations, widths and kinds), runtime/142 (threads), 12 reject
  tests `m7_atomic_*`.

### Constants in statement-level `when` branches (core:nbio impl_posix.odin)
- The chosen branch now goes through the block pre-declaration pass (upstream
  `check_collect_entities_from_when_stmt` collects its entities into the enclosing scope),
  so `return sendfile_exec_native(op)` above the procedure's declaration resolves.
- Test: runtime/143.

### `or_else` with a diverging right operand (core:net socket_posix.odin)
- `x or_else panic(...)` was rejected: the guard meant to exempt diverging calls tested
  for a value-producing operand, so it never applied. Now as upstream (`Addressing_NoValue`
  and `is_diverging_expr`); lowered as an unreachable end of the failing branch.
- Test: runtime/144 (type assertion, map index, a procedure's ok value; the last one
  exits through a `-> !` procedure with status 3).

### `offset_of_by_string`; `offset_of` is a `uintptr` (core:container/pool)
- `offset_of_by_string(T, "field")`, including fields promoted through `using`
  (core:nbio's `_pool_link` inside `using _: struct #raw_union {...}`); a field reached
  through a `using` pointer is rejected as upstream ("embedded via a pointer").
- Wrong acceptance fixed: `offset_of` gave an untyped integer, so `x: int = offset_of(S, b)`
  was accepted; upstream's result is a typed `uintptr` constant. Both forms are now.
- Not done: upstream's "did you mean" suggestion.
- Tests: runtime/145, reject m7_offset_of_uintptr, m7_offset_of_by_string_missing.

### `[?]T` literals with indexed elements (core:log `Level_Headers`)
- Length = highest index set plus one (ranges included), upstream
  `is_to_be_determined_array_count`. Was an explicit refusal.
- Test: runtime/146.

### odin-http builds and serves (project milestone)
- `examples/minimal` builds unmodified and passes a curl-based functional check against
  official's build; see m7/results/projects/odin-http.md. Both builds hang at shutdown
  after a concurrent burst (reproduces with official; not a Vili defect).

### Dynamic array and map literals (`#+feature dynamic-literals`; ols)
- Positional, indexed and ranged elements, nested literals, struct and enum keys, a repeated
  map key (the last value wins, as upstream), element evaluation order, globals (initialised
  at startup) and literals inside `"c"` procedures. Allocated with `context.allocator`.
- Without the feature tag the literal is rejected as upstream.
- Reclassified because it is now implemented (not to improve a metric):
  `unsupported/m55_dynamic_literals.odin` → `runtime/148_m7_dynamic_literals_m55.odin`,
  and `unsupported/021_enum_type_iteration.odin` → `run/332_m7_enum_type_iteration.odin`
  (see the enum-type iteration entry). Both files are unchanged apart from the move.
- Tests: runtime/147, runtime/148.

### Smaller ols blockers (tests 149–154)
- Procedure group: among members with the same score, the one reached through fewer `using`
  levels wins (upstream distance `4 + level`; ols `clone_type`). runtime/149.
- `&m[k]` with two values: the element's address and whether it is not nil (upstream
  `Addressing_OptionalOkPtr`), also with `or_break`/`or_continue`/`or_else`. runtime/150.
- A named argument for a variadic parameter is the slice itself (`cons(elems = {a, b})`);
  Vili took it as one element, a wrong result rather than a rejection. runtime/151.
- Type switch on a pointer to a union or `any` switches on the pointee (upstream
  `type_deref`). runtime/152.
- `i128`/`u128` → `f32`/`f16` through `f64` (rounding twice, as upstream's `floattidf` path);
  was refused. runtime/153.
- `complex()`/`quaternion()` builtins and run-time f16, complex and quaternion arithmetic
  (per component; complex `/` and quaternion `*` `/` through the runtime). runtime/154.

### `#soa` (ols core:encoding/cbor)
- Layout as upstream: a fixed `#soa[N]T` is a struct of `[N]F` columns; `#soa[]T` is a
  struct of `[^]F` column pointers plus `len`; `#soa[dynamic]T` adds `cap` and the
  allocator. Never a different layout: forms Vili cannot lay out exactly are refused.
- Supported: indexing (element load/store, field access through the element), `len`/`cap`,
  `for` by value (also `#reverse`; `len` re-read each iteration for dynamic/pointer
  operands), slicing (fixed arrays need an addressable operand, as upstream), access
  through a pointer, nil comparison, typeid and value printing (soa type info: `soa_kind`,
  `soa_len`, `soa_base_type`), `append_soa`/`make_soa`/`delete_soa`/`clear_soa` (the
  runtime's own procedures), `$T/#soa[]$E` polymorphic patterns,
  `intrinsics.type_soa_field_sizes`, `soa_zip` (named, positional, hint type) and
  `soa_unzip`.
- Still refused with an explicit `[unsupported]` diagnostic: `#soa` pointers (`#soa ^`),
  `for &v in soa`, `#soa[dynamic; N]`, `#soa_split`, soa compound literals.
- Tests: runtime/155 (fixed), 156 (dynamic/slice), 158 (zip/unzip); reject m7_soa_zip_*.

### `intrinsics.alloca` (ols core:encoding/cbor)
- New OIR instruction `alloca {size}, align {align}` (result: pointer; never removed by the
  optimizer). Native backend: a procedure that uses it addresses its frame through x28 (a
  callee-saved frame base set after the prologue), and each `alloca` moves `sp` down by the
  size rounded to 16, then aligns the result up for alignments above 16. Memory lives until
  the procedure returns, as upstream (LLVM `alloca` in the entry frame).
- No stack probe. Checked against official's `-o:none` build of runtime/157: its
  `sum_buf` moves `sp` directly (`mov x8, sp` ... `mov sp, x8`), with no `__chkstk_darwin`
  call or probing loop, and addresses its frame through a callee-saved base (`mov x19, sp`)
  as Vili does with x28. Not checked: whether a very large size can step over the guard page
  in either build.
- The Cranelift backend refuses procedures using it ("not supported by the Cranelift
  backend"); the OIR interpreter supports it (allocations released on return).
- Checker: upstream's errors (size and alignment non-negative, alignment a constant power
  of 2 or 0, at most 1<<29). Result type `[^]u8`.
- difftest: new `// vili-backends: a, b` header for runtime tests; the other backends must
  refuse the program. Used only by runtime/157.
- Tests: runtime/157, reject m7_alloca_align_*.

### Two-value `&u.(T)` / `&u.?` (ols cbor `&err^.(T)`)
- The variant's address (nil when the union does not hold it) and whether it does; no
  failure report. Test: runtime/159.

### Procedure groups and multi-value arguments (ols cbor `err_conv`, `_encode_uint`)
- A call with several results expands into one argument per result in any position of a
  group call (was: only as the sole argument, and not at all for groups at first).
- A member whose parameters beyond the expanded results have no default does not match
  (polymorphic members too), so `err_conv(_decode_tiny_simple(add))` is no longer ambiguous.
- Tests: runtime/160, 162, 165.

### `x->f(args)` selector calls (ols)
- `x->f(a)` is `x.f(x, a)` with `x` evaluated once; the first argument is `x`, `x^` or `&x`
  as the procedure's first parameter wants (upstream). Errors as upstream for a non-procedure
  field or one without parameters.
- Tests: runtime/161, reject m7_arrow_not_procedure.

### Enum ranges in `case` (core:odin/tokenizer `is_operator`)
- `case .A ..= .B:` / `..<` on enum tags; every value in the range counts as seen, so
  duplicates and unhandled-case checks match upstream `add_to_seen_map`. Was refused.
  Ranges of more than 65536 values are refused (a bound Vili sets; upstream has none).
- Tests: runtime/163, reject m7_enum_case_range_duplicate.

### `intrinsics.prefetch_*`, `likely`, `unlikely` (core:slice, core:encoding/base64)
- Checked to upstream's rules. They are hints with no observable effect: prefetch evaluates
  its address and emits no instruction; likely/unlikely give their boolean and no branch
  weight. The generated code differs from official's (no PRFM / branch layout hint); the
  observable behaviour does not.
- Tests: runtime/166, reject m7_prefetch_locality_range, m7_likely_not_boolean.

### Foreign variables (ols core:sys/posix `environ`)
- `foreign lib { name: T }` declares an external symbol (with `@(link_name)` /
  `link_prefix` / `link_suffix`); reads, writes and `&name` go through its GOT address.
  Declarations of the same symbol in several packages share one extern.
- Refused: thread-local foreign variables.
- Test: runtime/164.

### Empty string constants have a nil data pointer (miscompilation; found by ols)
- Vili gave `""` a pointer into the constant data; upstream gives a `string`/`string16`
  constant of length 0 a null data pointer (`lb_const_value`). ols stores such constants and
  later `delete`s them: with Vili's pointer, `free` aborted at shutdown ("pointer being freed
  was not allocated"). Fixed for expression constants, global initializers, static
  aggregates and location strings; `cstring` keeps a real pointer, as upstream.
- Pre-existing since M4 (string constants); not caught by the corpus because no test
  compared `raw_data("")` or freed an empty literal.
- Test: runtime/167.

### `**x` (expand_values) (ols src/testing helpers)
- A struct's fields or a fixed array's elements as several values; one value for one field.
  In assignments, declarations, returns and call arguments; the operand is evaluated once and
  the values are copied before assignment (`w.col, w.line = **w` swaps).
- Errors at the operator as upstream; arrays over 4096 elements refused (Vili bound).
- Reclassified because it is now implemented: `unsupported/m55_expand_values.odin` →
  `run/333_m7_expand_values_m55.odin` (one comment line added saying so).
- Full corpus after this session's changes: 541 passed, 1 failed; the failure was this file
  still expecting a refusal, before the move.
- Tests: runtime/168, reject m7_expand_values_not_struct.

### ols builds, serves LSP and passes its test suite (project milestone)
- `vili build third_party/corpus/ols/src -collection:src=...` succeeds unmodified.
- LSP check (m7/scripts/ols_lsp/run.sh): both builds driven with the same session
  (initialize, didOpen, hover on local/core/builtin symbols, definition into core,
  completion, signature help, references, document symbols, formatting, semantic tokens,
  shutdown/exit). Normalized responses are identical in 3 of 3 runs, and the official
  build's three runs are identical to one another. References and document symbols come
  back in a varying order from both builds (map iteration), so the driver sorts them.
- ols tests (`tests/`, 1081 `@(test)` procedures): official `odin test` 1081/1081;
  `vili test` 1081 passed, 0 failed. Vili's runner is sequential and counts errors logged
  through `context.logger`; it has no tracking allocator (so
  `ODIN_TEST_FAIL_ON_BAD_MEMORY` checks nothing), no per-test panic recovery and no
  timeouts. Equal counts, weaker runner.
- Needs `OLS_BUILTIN_FOLDER` (or the `builtin` folder next to the binary) for both builds.

### Compile-time file access: `#load`, `#exists`, `#load_directory`, `#load_hash`, `#hash`, `#location`
- New `check/load.rs`; semantics follow `check_builtin.cpp` (`cache_load_file_directive`,
  `check_load_directive`, `check_load_directory_directive`, `check_hash_kind`) and
  `parser.cpp` `determine_path_from_string`.
- Paths: relative to the directory of the file holding the directive; `collection:path`
  (`base`/`core`/`vendor`/`shared` and `-collection:`; `system` refused, unknown collection
  is an error); absolute paths. `.`/`..` removed lexically (upstream `path_spelled`), so a
  path may leave the package and the project, as upstream without `-sandbox-root`. NUL bytes
  and upstream's illegal path characters are refused with upstream's messages.
- `#load`: `[]u8` by default; the type hint when it is a string or a slice of a load-safe
  type; a second argument checked by `is_valid_type_for_load`. Typed slices: count = bytes /
  size_of(elem); data aligned to max(align_of(elem), 16) (`[]u8` byte-aligned); empty data
  has a null pointer. New `oir::Data.align` (verified: power of two <= 4096; Mach-O section
  alignment and Cranelift `set_align` honour it).
- `#load(..) or_else y` (upstream edge case): no error for a missing file; `y` must be a
  constant (a constant compound literal counts, `nil` does not) or diverge; `#load or_else
  #load` does not check the second when the first succeeds.
- `#exists`: untyped bool constant; true for a directory, as upstream.
- `#load_directory`: regular files directly in the directory, sorted by name,
  subdirectories skipped (with upstream's warning when that leaves nothing; Vili gained a
  warning channel for it). Symlinked files are followed. Lowered to a static
  `[N]Load_Directory_File` per expression.
- `#load_hash`/`#hash`: adler32, crc32, crc64, fnv32/64, fnv32a/64a, murmur32/64, bit-for-
  bit with gb.h/common.cpp. Checked: crc32 table = standard reflected 0xEDB88320; gb's
  crc64 table is the MSB-first ECMA-182 table used with a reflected update (not CRC-64/XZ),
  reproduced so; all nine kinds compared with official on fixed inputs including tails of
  1..7 bytes.
- `#location()`/`#location(entity)`: the directive's position, or the entity's declaration
  with its enclosing procedure ("" for package level).
- Filesystem safety (Vili-specific, documented divergences): one open handle per file
  (type and size from `fstat` of that handle, then read from it); only regular files are
  read (a FIFO or device is refused `[unsupported]` instead of blocking); files over 256 MiB
  are refused `[unsupported]`; each path is read once per compilation (cache), so one
  program never sees two contents for one path. `-sandbox-root` is refused explicitly
  (confinement is not implemented); without it upstream is unconfined too.
- Dependency tracking: `Checked::file_deps` records every access (path, Exists/Contents/
  Directory, present or not), absent probes included, for future incremental compilation.
  `-export-dependencies:make|json` + `-export-dependencies-file:` write upstream's formats
  (absolute executable target, 80-column make wrapping, upstream escaping; JSON
  `source_files`/`load_files`, existing paths only, as upstream). On a sample program the
  JSON's load list equals official's and the 245 source files match after replacing the two
  Odin roots. Refused for `check`, as upstream.
- Other fixes found on the way:
  - `vili run -out:name` with a bare file name looked the program up on PATH (driver bug).
  - Array broadcast in assignment applied to composite values (`x: [3]u8 = #load(..)` named
    the element type in its error); now only values assignable to the element broadcast,
    as upstream's `check_is_assignable_to_with_score`.
  - Expression text of a directive call now includes its arguments (diagnostics).
  - An import's name is the last element of the path as written, not of the symlink-
    resolved directory (`import "alias"` where alias -> pkg declared `pkg` and reported a
    redeclaration; upstream tests/issues/test_paths_identity).
- Upstream tests/issues checked by hand: test_issue_7564 and test_issue_8177 run;
  test_paths_identity (main, loaddir with a symlinked file, r4) runs; test_paths_directives,
  test_issue_8455: Vili's first error equals official's first, but Vili reports one error,
  so upstream's error counts (2 and 3) are not met; test_paths_load_directory_subdirs: the
  warning matches.
- Tests: runtime_package/m7_load_directives (all three backends), runtime_package/
  m7_import_name_symlink; reject m7_load_missing_file, m7_load_directory_as_file,
  m7_load_invalid_type, m7_load_not_constant, m7_exists_arity, m7_load_or_else_nil,
  m7_load_unknown_collection, m7_location_type, m7_location_not_entity,
  m7_hash_invalid_kind, m7_load_directory_missing, m7_load_hash_arity. Error cases were
  first compared with official over 20 scratch programs (position and message); four
  differences were fixed (arity at the closing parenthesis, `#location(a, b)` order, the
  broadcast message).
- Full corpus after this work: 556 passed, 0 failed.

### `or_else` with several values (markdown-preview layout)
- `a, b = f() or_else (g() or_return)`: the left side's values before its last, or the
  default's, which must have exactly those types (upstream's two messages), or diverge.
- Observed official defect (not reported upstream, per the brief): with a plain call as the
  default and a failing left side, official dev-2026-12 returns the left side's (zero)
  values at -o:none and prints uninitialized memory at -o:speed (a string with a garbage
  length; scratch program `next(-1) or_else pair()`). Vili returns the default's values,
  which is what the checker's typing (result = the default when not ok) describes. Because
  official is the oracle, that case is not in the corpus; runtime/169 covers the success
  path and the `or_return` default, which official gets right.
- Tests: runtime/169, reject m7_or_else_multi_mismatch, m7_or_else_multi_single.

### markdown-preview: partial
- `vili check` of the core's packages: text, svg, formula clean; document and layout need
  `#simd[$N]$E` polymorphic patterns (core:simd); history needs array arithmetic.
- m7/scripts/markdown_preview/run_tests.sh mirrors the project's markdown-core/test.sh
  (md4c compiled to a static library in a temp dir; the repository's prebuilt
  pkg/ratex/lib/libmdcore_math.a linked). text 3/3, svg 8/8, formula 10/10 with both
  compilers (formula embeds 20 fonts with `#load` and calls the Rust library through C).
- Environmental: both compilers split `-extra-linker-flags` at spaces, and this checkout's
  path contains one, so the script copies the prebuilt library into its temp directory.
- The app itself (`build.sh`: `-build-mode:static`, Metal shaders, Xcode) is not attempted:
  static libraries are a separate build-mode item.

### Array programming (markdown-preview history, karl2d)
- `check/arrayops.rs`, `lower/arrayops.rs`: `+ - * / % %% & | ~ &~` and unary `- + ~` on
  fixed arrays, enumerated arrays and `#simd` vectors, element by element at every depth
  of nesting; compound assignment (`body.pos += body.vel * 2`, `grid[i] *= 3`).
- Rules from upstream `check_binary_array_expr`/`check_binary_op`/`check_unary_op`:
  - A scalar is broadcast to fixed arrays and `#simd` vectors only, never to an enumerated
    array (`e * 10` is a conversion error in official).
  - An untyped operand converts to the array type. A typed operand must be assignable to
    an element type, otherwise there is a mismatch at the operator.
  - `&&`/`||`/`&&=` give "Array programming is not allowed ..."; `!` is refused on arrays.
  - `/` and `%` are refused on `#simd` integer vectors; `&~` needs integer or bit_set
    elements.
- Lowering is straight-line per element, bounded by the checker at 4096 scalar operations
  per expression. More is refused as unsupported, as are 128-bit, endian-specific, complex
  and quaternion element types and bit_sets over 64 bits.
- Found while comparing: official's `~` on a boolean is a bitwise not of the whole value
  (`LLVMBuildNot` on the `i8`), so `~true` is the byte 254 and still true, at every -o
  level. Vili has implemented `~b` as `!b` since M5.5, which printed `false`. Vili now
  matches official at run time. A typed constant `~bool(true)` crashes official
  (llvm_backend_expr.cpp:4741 assertion), so constant folding has no oracle and keeps
  Vili's earlier result.
- Official crashes on `transmute(u8)(~b)` ("Invalid unary expression for lb_build_addr");
  the tests use variables instead.
- 24 error programs compared with official: 20 match position and message; 4 differ in
  wording only (conversion messages and the text of a compound assignment).
- Tests: runtime/170; run/340 and run/341 (moved from unsupported/029 and 030, M5's
  refusals); 11 rejects m7_array_*.

### `#simd[$N]$E` polymorphic pattern (markdown-preview document, layout)
- `poly_match` handles `#simd[$N]$E` like an array pattern (core:simd `to_array`). The
  length/count binding shared by arrays, `[dynamic; $N]`, `#soa[$N]` and `#simd` is now a
  single helper, `poly_count`.

### markdown-preview: all six test packages
- Tests with Vili and with official through m7/scripts/markdown_preview/run_tests.sh:
  text 3/3, svg 8/8, formula 10/10, history 13/13, document 160/160, layout 87/87. Every
  package exits with status 0 under both compilers.
- Not built: the library itself (`markdown-core/build.sh`). Its root package imports the
  Metal renderer, which needs Objective-C interop (`@(objc_class)` in
  vendor:darwin/QuartzCore). M7 defers Objective-C, as the brief allows.

### `bit_field` (37 standard library packages refused before)
- New type kind `TypeKind::BitField` (core tag `Core::BitField`). The layout is the backing
  type's. `Type_Info_Bit_Field` records the backing type and the field names, types, bit
  sizes, bit offsets and tags. The canonical name follows upstream.
- The checker follows upstream `check_bit_field_type`:
  - the backing is an integer or an array of integers;
  - fields are integers, enums or booleans of at most 8 bytes;
  - widths are constant, from 1 to 64, and at most the field type's size;
  - names are unique, and the total fits the backing.
  Big-endian fields or backings are refused as unsupported.
- Literals are `field = value` only. A constant that does not fit the field's width is an
  error, in a literal or an assignment. `&x.f` is refused as upstream.
- Lowering, in `lower/bitfield.rs`, follows upstream `lb_copy_bits` and `lb_addr_load`.
  - A read masks an unsigned or boolean field and sign-extends a signed one.
  - A write changes only the field's bits.
  - A backing of 1, 2, 4 or 8 bytes is read and written as one word. Other backings (byte
    arrays, `u128`) are read and written byte by byte.
  - bit_field values are memory aggregates, so copies, parameters and `==` reuse the
    struct paths.
- Also implemented:
  - `using _: bit_field T {..}` inside a struct (core:sys/darwin `mach_msg_port_descriptor_t`);
  - `intrinsics.type_is_bit_field`, `type_field_bit_offset` and `type_field_bit_size`;
  - `#load(.., []T)` of bit_fields (load-safe as their backing; core:rexcode tables);
  - conversions. A bit_field converts to and from its backing's core type. An
    integer-backed bit_field also converts to and from any integer or float type through
    its backing value, since upstream's `core_type` unwraps bit_fields.
- Wrong rejection fixed on the way: `~` on a bit_set (`FEATURES_ALL :: ~Feature_Set{}` in
  core:rexcode). Vili's checker refused it for every bit_set, although the lowering supported
  it. It is now the complement within the set's range, folded for constants.
- Accepted-invalid program fixed on the way: a variable index into a constant
  (`A :: [3]int{..}; A[i]`, a constant string or a `#load`ed slice). Official reports
  "Cannot index a constant 'A' with a variable index" at the constant. Vili now does the
  same; before, it accepted the program.
- Official defect found while comparing (not reported upstream): a constant index into a
  `#load(.., []T)` constant with a multi-byte `T` returns byte `i` of the data, not
  element `i`. With the bytes `12 34 56 78 ff 01 02 03`, `W :: #load("data.bin", []u16)`:
  - official prints 18 (0x12) for `W[0]` and 120 (0x78) for `W[3]`;
  - through a variable (`s := W; s[0]`) it prints 13330 and 770;
  - the result is the same at -o:none, minimal and speed.
  Vili gives 13330 and 770 in both forms. The tests avoid the constant-index form.
- Tests: runtime/173 (matches official on native, cranelift and native-baseline).
  Rejects: 12 m7_bit_field_*, m7_const_var_index and m7_string_const_index.
- Stdlib survey after `bit_field`: 160 packages check cleanly under both compilers
  (`ok/ok`; 135 before, 74 at the start of M7). No package is now rejected by Vili while
  official accepts it (2 before). The new constant-index check rejected nothing in the
  survey. Saved as m7/results/stdlib/survey-after-bit-field.tsv.
- unsupported/028 used `bit_field` as its unsupported feature, so it now compiles. Moved
  to run/342 with a note, like 029 and 030.

### `#align(N)` above 16 (22 standard library packages refused before)
- Records may now have `#align` up to 4096. Upstream has no limit; above 4096 is refused
  as unsupported (unsupported/m7_align_above_4096). Basic types keep the platform maximum
  of 16.
- OIR stack slots stay aligned to at most 16, so the backends are unchanged. The lowering
  over-allocates an over-aligned slot by `N - 16` bytes and rounds its address up
  (`slot_addr`). Every stack slot is created and addressed through those two helpers.
  The interpreter's pointer encoding makes the rounding a no-op there. Statics may be
  aligned up to 4096 (verifier rule changed); both object writers already pass the
  alignment on. The heap and dynamic arrays use `align_of` through the runtime.
- Checked against official (runtime/174, all three backends; -o:minimal too):
  - locals and temporaries, by-value parameters, recursion;
  - globals, `new`, dynamic arrays;
  - unions and nested fields;
  - `#align(128)`.
- Wrong rejections this uncovered in the newly reachable packages, all fixed:
  - A non-constant untyped shift amount (`x >> (0 if c else 1)`, core:compress/lzma and
    xz). Upstream gives it the shifted operand's type, so it is accepted for an unsigned
    or untyped operand and refused for a signed one (reject/m7_shift_ternary_signed).
    Found alongside it: `fmt.println(1 << n)` was refused ("cannot convert to
    non-integer type 'any'"). An `any` context now takes the default type, as upstream.
  - An untyped compound literal argument in a procedure-group call (core:archive
    `extract_current(it, to, {password = ..})`). It is now deferred like an implicit
    selector and matched against each member's parameter type (upstream
    `arg_is_deferrable_untyped_expr`).
  - A struct literal naming a field of a `using` bit_field (core:rexcode `Instruction{
    length = ..}`), including through `using` struct fields.
- Unsupported feature lifted: struct literals naming fields reached through a `using`
  `#raw_union`, refused since M5.5 with no recorded reason (core:rexcode arm32 and arm64).
  They now follow upstream `check_compound_literal_field_values`: a field reached through
  `using` marks every field of each `#raw_union` on its path as initialized by it. Naming
  one of those later gets upstream's error, "Field 'b' is already initialized due to a
  previously assigned struct #raw_union field 'a'". Four error cases match official's
  position and wording. Valid literals match at run time, stored in element order
  (runtime/176).
- Official defect found while comparing (not reported upstream): a constant struct literal
  loses the fields of a `using` bit_field field. `A{lo = 3}` prints `lo = 0` at -o:none
  and -o:speed. The same literal with a non-constant value is right, and so is one whose
  path crosses a `#raw_union`, which makes the literal non-constant. Upstream's check
  has `// is_constant = false;` commented out for bit_field paths, which fits. Vili
  builds these literals at run time and stores the fields as written. runtime/175 uses
  non-constant values there.
- Tests: runtime/174, 175, 176; rejects m7_shift_ternary_signed and
  m7_raw_union_literal_{reinit,bit_field_then_field}; unsupported/m7_align_above_4096.

## Endian-specific types: enums, bit_sets, integer operations

- Enums with an endian-specific base (`enum u32be`, `enum u16le`; refused since M5)
  - 12 stdlib packages stopped at this, among them core:image (`PNG_Chunk_Type :: enum
    u32be`), core:net, core:debug/pe and core:odin/doc-format.
  - Values are native in registers and kept in the base's byte order in memory.
  - The conversion happens at the memory boundaries (`load_mem`, `store_mem`, `mem_of`),
    in static and global initializers, and in scalar globals turned into statics.
  - `EnumType` gained a `declared` field: the base as written. Type names, canonical
    names, type info and `type_is_endian_*` use it; arithmetic uses the native `base`.
  - Little-endian bases need no swap on arm64. Big-endian ones are swapped
    (`TypeTable::swapped_in_memory`).
  - Two uses are refused as unsupported rather than miscompiled:
    - atomics on such values, which would see swapped bits (unsupported/m7_atomic_big_endian_enum);
    - parameters and results of "c" procedures, which upstream passes in the base's byte
      order (unsupported/m7_c_proc_big_endian_enum).
  - Enums now cast to and from endian-specific integers, as upstream allows.
- bit_sets with an endian-specific underlying type (`bit_set[E; u16le]`, also refused since
  M5) work the same way. Their memory images match official byte for byte.
- Endian-specific integers in more places:
  - `switch` tags, including case ranges, and `for` ranges, compared and iterated natively;
  - `min`/`max`/`clamp`;
  - shifts of untyped constants taking an endian type from context (core:image/bmp);
  - the `count_*`, `byte_swap` and `reverse_bits` intrinsics (core:compress/bzip2).
- Official behaviour matched, though inconsistent (not reported upstream):
  - At run time, `count_*`/`reverse_bits` of a big-endian integer work on its stored bits,
    and the result is read back in that byte order. `count_leading_zeros(u32be(1<<20))`
    prints 318767104, which is 19 byte-swapped. The same call on a constant folds by
    value and prints 11. Vili matches both (runtime/179).
  - The runtime's `card` uses `count_ones(transmute(Backing)s)`, so `card` of a two-element
    `bit_set[E; u16be]` is 512 in both compilers.
- Official defect not matched: iterating a `bit_set[E; u16be]` with `for e in s` does not
  terminate in the official build (dev-2026-12). It printed `%!(BAD ENUM VALUE=2048)`
  until stopped. Vili visits the elements once. runtime/182 leaves the loop out.
- Other wrong rejections uncovered in the same packages:
  - 128-bit `min`/`max`/`clamp` (core:net): chosen in memory.
  - Slicing and indexing through a pointer to a multi-pointer, `destination[8:]` with
    `destination: ^[^]u8` (core:compress/deflate; upstream `type_deref`).
  - Non-constant casts from a scalar to an array or `#simd` type (broadcast, `simd.u8x16(c)`),
    and lane-wise casts between `#simd` types of the same length (core:hash, core:compress).
    Both are limited to plain integer, float and boolean elements.
  - A distinct type of a parametric struct instance against a `$A/Array($T)`
    specialization (core:odin/doc-format `String :: distinct Array(byte)`).
  - Untyped string constants as `u8`, `u16` (UTF-16) and `rune` arrays of exactly their
    length (core:odin/doc-format `magic != Magic_String`).
- Not matched: an out-of-range float lane cast to an integer (`cast(#simd[4]i32)` of
  `1e10`). This is undefined in LLVM: official prints 0 and Vili saturates. runtime/180
  leaves it out.
- Still blocked in these packages:
  - NEON intrinsics and `#simd` parameters of "c" procedures (core:hash `adler32_arm64`,
    core:simd/arm used by core:compress/deflate, zlib and gzip);
  - `simd_reduce_add_pairs` (core:image/png).
  These belong to comprehensive SIMD, which the brief allows to be deferred.
- Tests: runtime/177–184; unsupported/m7_atomic_big_endian_enum and
  m7_c_proc_big_endian_enum; reject/m7_string_array_length.

## Survey-driven intrinsics: conj, shuffles, cycle counter, va_list (2026-12-19)

The stdlib survey after the endian work (`m7/results/stdlib/survey-after-endian.tsv`) gave:

- 189 packages ok in both compilers (160 before the endian work; 74 at the M7 start);
- 67 unsupported in Vili and ok in official;
- 13 error in both (deprecated packages and tool `main` redeclarations, as expected);
- 2 unsupported in Vili where official fails;
- 1 error in Vili and ok in official: core:image/bng, `~` of an endian-specific constant.

This section works through the largest buckets of the remaining unsupported diagnostics.

- `conj` (core:math/cmplx) of complex and quaternion values. Each imaginary component's
  sign bit is flipped, which is exactly a negation. The `conj` of an untyped constant, and
  the element-wise form on arrays, stay refused.
- `type_is_numeric` matches upstream: it recurses through enum bases and array elements,
  and endian-specific types count.
- Unary `~` on endian-specific integers (the core:image/bng wrong rejection). A bitwise
  complement does not depend on byte order, so the stored bits are complemented directly.
  128-bit ones stay refused (runtime/186).
- `intrinsics.simd_shuffle` and the `swizzle` builtin (core:simd, core:crypto,
  core:compress/filters, core:hash/xxhash):
  - The checks follow upstream: constant, non-negative, in-range indices; a power of two
    of them, at most 64, for `#simd`; at least two for `swizzle`.
  - Result types follow `determine_swizzle_array_type`, including the type hint.
  - Both lower to copies of the picked lanes. Operands are evaluated once, left to right.
  - `swizzle` gives a value: assigning through a `swizzle(..)` call is not implemented.
  - Tests: runtime/187; reject/m7_shuffle_* and m7_swizzle_* (5), all at official's
    positions.
- `simd_extract`/`simd_replace` with a non-constant index (core:hash/xxhash). The index is
  masked to the power-of-two length, so out-of-range indices stay inside the vector
  (upstream leaves them poison). Non-power-of-two vectors stay refused (runtime/188).
- `intrinsics.read_cycle_counter` and `read_cycle_counter_frequency` (core:time,
  core:math/rand, core:prof/spall, core:log, core:flags, core:text/table):
  - A new OIR instruction, `ReadCycleCounter { frequency }`, is never removed or merged.
  - The native backend emits `mrs xd, CNTVCT_EL0` / `CNTFRQ_EL0`, the same instructions
    official's binaries contain (checked with otool).
  - Cranelift calls a local helper of fixed bytes (`mrs x0, ...; ret`).
  - The interpreter returns its executed-instruction count, and 24 MHz as the frequency.
  - runtime/189 also exercises core:time's stopwatch and `tsc_frequency`.
- `intrinsics.c_va_list` (core:c/libc `va_list`): on darwin arm64, a struct of one blank
  `rawptr` field, as upstream.
  - Implemented: `c_va_end`, `c_va_copy`, and `c_va_arg` of scalars of at most 8 bytes
    (8-byte slots, as LLVM's darwin `va_arg`).
  - `c_va_start` is refused: Vili does not implement procedure bodies with `#c_vararg`
    parameters (unsupported/m7_c_va_start).
  - `c_va_arg` of an aggregate type is refused, because **the official compiler crashes
    (SIGSEGV while compiling, dev-2026-12) on `intrinsics.c_va_arg(&list, P)` for a struct
    `P`**. There is no reference behaviour to match, and the crash is not reported
    upstream.
  - runtime/190 passes a hand-built `va_list` to libc `vsnprintf` and reads it back with
    `c_va_arg`/`c_va_copy`.
- Accepted-invalid fixed: a constant `cstring` cast to a pointer type
  (`rawptr(cstring("hi"))`, `cast`, `auto_cast`). Official rejects it as "Cannot cast";
  Vili now does too, at the same positions (reject/m7_const_cstring_to_pointer).
- Unsupported test moved: unsupported/031_endian_enum_base now runs as
  run/343_m7_endian_enum_base_m5.
- Deferred: `intrinsics.syscall` (core:sys/darwin's xnu wrappers, reached by core:testing
  and core:os in `--check-all` mode only). Upstream emits `svc #0x80` through inline asm.
  In Vili it needs a call-like instruction wired through the native register allocator.
  It belongs with inline asm, which the brief allows to be deferred. Programs that call
  only the libc-based paths, such as ols's and markdown-preview's test packages, are not
  affected.

### Field alignment directives, raw-union varargs, foreign signature similarity

- `#min_field_align(N)` and `#max_field_align(N)` (core:sys/posix, core:sys/linux):
  - The layout has implemented them since M3; only the directive parser refused them.
  - The checks are upstream's: a power of two; not with `#packed`; `#align` between the two.
    The reversed-pair error has no source position upstream (it reports at the absent
    `#align`), so it has no reject test.
  - runtime/191 matches official layouts, including an under-aligned `u64`.
  - Tests: reject/m7_min_field_align_packed, m7_min_field_align_pow2,
    m7_align_below_min_field_align, m7_align_above_max_field_align.
- `#raw_union` values of 1, 2, 4 or 8 bytes as `#c_vararg` elements (core:sys/posix
  `semctl(.., #c_vararg args: ..semun)`). They are passed as one integer of their bytes, as
  official's binaries do (runtime/192, four raw unions through libc `*printf`).
- **Official finding**: for other structs as `#c_vararg` elements, official passes each
  field in its own promoted slot. `printf("%llx", W{1, 2})` prints `1`; `F{1, 2}` of two
  `f32` arrives as the double 1.0. That is not the C ABI (a C caller passes the 8 bytes in
  one slot). Vili refuses such structs rather than copy either behaviour
  (unsupported/m7_struct_c_vararg).
- Foreign declarations sharing a link name (accepted-invalid and wrong-rejection fixes):
  - Vili's similarity classes differed from upstream's `signature_parameter_similar_enough`.
    The check is rewritten rule by rule:
    - `rawptr` counts as a pointer;
    - integers of one size, endian-specific ones included, are similar, and so is an integer
      with a boolean of its size, but two different boolean types are not;
    - `cstring` pairs with `^u8`/`[^]u8`, and `uintptr` with `rawptr`;
    - bit_sets become their underlying integer, and enums their base;
    - structs of one size and alignment are similar unless they have the same number of
      fields and some pair of fields is dissimilar.
  - The `#c_vararg` element types are now compared too (unless either is `any`).
    `ProcSig` does not record them, so they are kept beside the type.
  - Agreement with official on 18 pairs, checked by hand. Tests: reject/m7_foreign_redecl_*
    (3), run/344.
  - `uintptr` vs `rawptr` is similar upstream, but they are different OIR types (I64 and
    Ptr). Sharing one extern then is refused as unsupported, as since M5. That refusal used
    to be followed by an index panic in lowering: `callees` lost a slot. It now keeps its
    slot.

### abs, type_base_type, backlog items R-72/R-78, end-of-step survey

- `abs` of complex and quaternion values (core:math/cmplx) calls the runtime's
  `abs_complex*`/`abs_quaternion*`, as upstream.
- **Miscompilation fixed (pre-existing since M4)**: `abs` of `f32`/`f64` was
  `x < 0 ? -x : x`. That keeps the sign of `-0.0` and of a negative NaN: `abs(-0.0)` printed
  `-0`, while official prints `0`. Upstream clears the sign bit. Vili now does too, through
  a stack slot, since OIR has no float bitcast. `simd_abs` was already right.
  Test: runtime/193.
- `intrinsics.type_base_type` (upstream `base_type`), runtime/194.
- R-78 `'\uD800'`: a surrogate code point in a `\u`/`\U` escape becomes U+FFFD, in rune and
  string literals, as upstream's `gb_utf8_encode_rune` (runtime/195). Above U+10FFFF stays
  an error.
- R-78 accepted-invalid fixed: enumerated array literals that leave cases out without
  `#partial`. The parser now records `#partial` on compound literals instead of dropping
  it. The check matches upstream, including ranges (`.A ..= .B`) and literals typed by
  context (reject/m7_enum_array_unhandled_*, 3).
  - Two pre-existing column differences remain: for `#sparse [S]T{..}` and for the
    non-contiguous-enum error, Vili's literal span starts at `#sparse`/`S` where upstream's
    starts at `[`.
- R-78 recheck of "a constant converted to a union with several array variants": official
  rejects `u: U = 5` for `U :: union { [2]int, [3]int }` at the same position. Vili's
  message differs (it names the ambiguity), but the position and category agree.
- R-78 still open: multi-value calls inside array literals (`[4]int{two(), two()}`).
  Official accepts it; Vili reports "Expected 4 values".
- R-72 recheck, upstream issue tests:
  - 7430 and 7502 now check (fixed along the way by M7's order-independent declarations).
  - 7502_cycle is an expected rejection (upstream's run.sh expects 3 errors). Vili rejects
    it too.
  - Still open: 7260 and 7566 (constant compound literals as constant values: Vili's
    `ConstVal` has no aggregates), and `type_info_variant_shim` (the deprecated by-value
    `case Type_Info_X:` on `Type_Info.variant`, which upstream accepts with a warning).
- SIMD: upstream has 38 `simd_*` intrinsics that Vili does not implement:
  - the masked, gather and scatter loads and stores;
  - the lane rotations and shifts, `interleave`/`deinterleave`;
  - saturating arithmetic, `simd_clamp`, the rounding operations, `to_bits`;
  - the ordered, bisect and pairs reductions, `runtime_swizzle`, and others.
  They block core:simd, core:image/jpeg and core:image/png. Comprehensive SIMD is deferred,
  as the brief allows.
- Survey at the end of this step (`m7/results/stdlib/survey-step4-final.tsv`, built before
  the R-78 and abs fixes):
  - **202 packages ok in both compilers** (189 after the endian work; 74 at the M7 start);
  - 55 unsupported in Vili and ok in official;
  - 14 error in both (core:sys/linux/uring moved from unsupported to error: it is
    Linux-only, and official fails too);
  - 1 unsupported in Vili where official fails;
  - **0 packages where Vili reports an error and official succeeds.**
  - Newly ok: core:c, c/libc, compress/filters, crypto/_chacha20/simd128, crypto/chacha20,
    crypto/chacha20poly1305, hash/xxhash, image/bng, math/rand, prof/spall, sys/linux,
    sys/posix, time.
- karl2d recheck: the first blocker is now `matrix[4, 4]f32` (karl2d.odin(7582)). Its macOS
  platform layer also needs Objective-C (`vendor:darwin/AppKit`), so karl2d stays blocked
  on this platform. See `m7/results/projects/`.

## Engineering assurance (Addendum 1, step 5)

### Structure-aware differential fuzzer (`difftest m7fuzz`)
- `crates/difftest/src/m7gen.rs` generates whole programs from snippets in the priority
  areas of Addendum 1:
  - polymorphism, aggregates, aliasing, control flow, conversions;
  - dynamic arrays, atomics, FFI (libc `div`, `frexp`, `ldexp`, `strlen`, `printf`);
  - compile-time evaluation, register pressure;
  - the M7 types (`bit_field`, `#soa`, array arithmetic, swizzles).
- **The official compiler is the oracle.** Each valid program is built by official and by
  each Vili backend. Agreement between Vili's own backends is not counted.
  - `[unsupported]` refusals are counted separately.
  - A program official rejects counts as a generator bug, not a Vili result; the file is
    kept.
- `--invalid` injects one of 26 errors into a valid program. Both compilers must reject it
  at the same first position. The comparison skips official's warnings (its atomics
  analysis warns before its errors) and accepts official errors printed without "Error:".
- Failures are minimized by deleting snippets. Failing seeds and files are kept under
  `work/difftest/m7fuzz/`.
- Results:
  - valid, seed 2: 397 of 400 agree; 3 generator bugs, fixed (duplicate switch cases,
    bit_field widths above 32);
  - valid, seed 6: **800 of 800 agree**;
  - invalid, seed 3: 18 failures, all one Vili diagnostic defect (below), fixed;
  - invalid, seeds 4 and 5: **400 of 400 agree** each.
  - These counts cover the generator's space only. Agreement there is not evidence of
    correctness outside it.

### Defects found by the fuzzer and the maintainability review
- **Untyped constant kind mismatch** (fuzzer): `1 + "a"` and similar were reported at the
  operator, with different wording; upstream reports "Cannot convert untyped value" at the
  left operand. Fixed; test reject/m7_untyped_kind_mismatch.
- **Container-first diagnosis for `append` and other groups** (fuzzer): upstream diagnoses
  a failed group call whose first parameter is a container by naming the first mismatched
  argument, or argument #1 when the container is passed by value. Vili reported the
  generic "No procedures" error. Ported (`container_arg_mismatch` in `check/call.rs`).
  Tests: reject/m7_append_mismatched_arg and reject/m7_append_by_value.
  - The reject suite gained `// vili-mode: runtime`, so these tests check Vili with
    `base:runtime`.
- **ICE on `for e in E` over an empty enum** (review MR-01): fixed; test run/345.
- **`expand_values(x)` refused** although `**x`, which lowers the same way, worked (MR-30):
  implemented. Tests: runtime/196, and reject/m7_expand_values_arg_count (upstream reports
  the count at the closing parenthesis).
- **Constant `count_ones`/`count_*_zeros` of `u128` constants above `max(i128)` folded to
  0** (found while checking MR-29; silent wrong value, pre-existing since M5): `0 128`
  instead of `3 127`. Fixed with `BigInt::to_bits128`; test runtime/197.
- **A 128-bit enum base was refused as `[unsupported]`**; upstream rejects it as invalid.
  Now the upstream error. Test reject/m7_enum_128_bit_base.
- Clippy (`-D warnings`, as CI runs it) failed on 11 M7 warnings. All are fixed, in all
  three CI configurations.
- The other findings and their resolution are in `m7/report/MAINTAINABILITY-REVIEW.md`.

### Invariants, decisions, documentation corrections
- `docs/INVARIANTS.md` and `docs/DECISIONS.md` were written from the code. Writing them found
  ten places where documentation disagreed with the code. All are corrected:
  - `docs/NATIVE-BACKEND.md`: eviction exists; home pools since M6; the callee
    zero-extends narrow stack arguments;
  - `docs/ABI.md`: narrow extension applies only to the C convention, and not to bit_sets;
  - `docs/OIR-MEMORY.md`: static alignment up to 4096; overlapping copies are not a trap;
    the negative verifier tests do not cover the memory, atomic, `alloca` and `sret` rules;
  - module comments: `types/mod.rs` (procedure-type identity), `check/poly.rs`
    (polymorphic records and `where` are supported), `verify.rs`, `lib.rs`,
    `check/mod.rs` ("M1 subset").
- `docs/INVARIANTS.md` §9 lists 13 invariants that are assumed and not checked by code.

### Reproducibility and CI
- `scripts/fetch-official.sh` fetches the pinned upstream source and release and verifies
  them (commit, clean tree, SHA-256, `odin version`).
- `scripts/fetch-corpus.sh` fetches the four real-world projects at their pinned commits.
- `scripts/verify.sh quick|full`, `scripts/stdlib-smoke.sh` (34 packages) and
  `scripts/project-check.sh` (odin-http, markdown-preview, ols) run the checks.
- [VERIFYING.md](../../VERIFYING.md) describes the workflow.
- CI (`.github/workflows/ci.yml`) gained two jobs:
  - `differential`: official compiler, corpus, stdlib smoke, odin-http;
  - `release`: package, install into an empty prefix, run without `ODIN_ROOT`.
- `verify-full.yml` runs the full profile and the three project checks by hand or weekly.
- The CI workflows have not run on GitHub yet: nothing is pushed.
- Fresh-copy check: the files git would publish, copied to an empty directory, with
  dependencies from local mirrors (`ODIN_GIT_URL`, `ODIN_RELEASE_TARBALL`,
  `CORPUS_MIRROR`):
  - `fetch-official.sh` 7 s; clean `cargo build --release --locked` 1 min 37 s;
  - `verify.sh quick` passed in 2 min 44 s;
  - `fetch-corpus.sh` 5 s;
  - all three project checks passed (odin-http; markdown-preview 6/6 packages; ols
    1081/1081 tests and identical LSP responses in 3/3 runs).
  The project-check script no longer prints a "Killed: 9" job report when it stops the
  odin-http server.

## Step 6: final survey, projects, benchmarks

- Final standard-library survey (`m7/results/stdlib/survey-final.tsv`): identical to the end
  of step 4. **202 of 272 directories ok in both compilers** (74 at the start of M7); 55
  unsupported in Vili and ok in official; 14 fail in both; 1 unsupported in Vili and failing
  in official; **0 wrong rejections**.
- Benchmarks (`m7/bench/m7_bench.py`; results and method in `m7/results/bench/README.md`):
  - M7 against alpha.2 (built from the tag with `git archive`), on the 12 M6.5 workloads:
    compiler instructions 1.006–1.012×, generated-code instructions 0.999–1.001×, `__text`
    0.998–0.999×.
  - Generated code against official `-o:minimal` (instructions): 0.54–1.82×. It is slower
    on RS1 (1.82×), aggregates (1.42×), matmul (1.09×) and calls (1.08×). Against `-o:none`,
    RS1 is 1.32×, as in alpha.2. M6.5's wall-time result for RS1 (0.83× of `-o:none`) is
    the basis of the brief's "outperforms -o:none" statement; M7 did not repeat the
    generated-code wall-time runs.
  - Real projects, build wall time (hyperfine; noisy batches re-run):
    - ols: Vili 445 ms, 134 MiB; official `-o:none` 1645 ms, 664 MiB; `-o:minimal`
      1632 ms;
    - odin-http: Vili 184 ms, 56 MiB; official 495 ms (`-o:none`), 435 ms (`-o:minimal`);
    - alpha.2 builds neither project.
- Build modes: `-build-mode:static` and `-build-mode:shared` are **not implemented**. The
  only target that uses one is markdown-preview's app (`-build-mode:static`), which needs
  Objective-C as well. Official's library modes also export runtime initialization, with
  its own symbol visibility. The brief allows a build mode only when ABI, symbol
  visibility and linkage are preserved, and that was not verified, so both are deferred.
  `-define`, `-collection`, `-extra-linker-flags`, foreign imports of system libraries,
  frameworks and static archives work, as the projects use them.

## Step 7: verification and final audit

- Final audit: `m7/report/M7-AUDIT.md`. In about 10 minutes, three reviewer agents
  found:
  - a silent miscompilation (`soa_zip` with named arguments in another order than the
    hint's fields);
  - a compile failure (`alloca(0, N)` in native fast mode);
  - a missing diagnostic (atomic alignment through `transmute`).
  The full profile found the interpreter's stack test overflowing in unoptimized builds,
  which would have failed CI's native-only job. All four are fixed, with tests.

### Final upstream sweep (after the audit)

The M5.5 sweep of 375 targets (`m5.5/scripts/realworld.sh`) was re-run on the audited
code. It reached 64 targets that alpha.2 had refused as unsupported. Every new difference
was examined:
- **Miscompilation:** `string16("...")` became a `string` value, because the conversion
  checker did not keep `string16`/`cstring16` constants. Its UTF-8 bytes were then read as
  UTF-16 units, and `len` of a constant `string16` counted bytes. Present in alpha.2. Fixed
  in `check/convert.rs` and `check/call.rs`; constant indexes are now bounds-checked
  against the UTF-16 length. Tests: runtime/199, reject/m7_string16_const_index.
  `tests/core/strings` passes 27/27.
- **Miscompilation:** `tests/core/net` aborted in `net.resolve`, which freed temp-allocator
  memory with the heap allocator.
  - Cause: `run_defers` shortens `defers` while it emits an early return's deferred
    statements. Each deferred statement's scope then had the same depth as the procedure
    body, and closing it popped the procedure's `context` write. Code after any `return`
    inside a nested block used the caller's context.
  - Deferred statements also ran with the context at the exit. Upstream
    (`lb_build_defer_stmt`) uses the context of the `defer`.
  - Fix: each deferred entry records the context at its registration, and `run_deferred`
    saves and restores the context state around it (`lower/stmt.rs`).
  - Present in alpha.2. Test runtime/201, which covers early returns, `when`, loops with
    `break`/`continue`, a `defer` before the write, and a write inside a deferred block.
- **Regression, introduced in M7:** `[4][8]Item = Item{..}` was refused. Upstream test
  `test_issue_const_array_broadcast` had passed in alpha.2.
  - The M7 change to `broadcast_elem` required the value to be assignable to the
    immediate element.
  - Now a value that broadcasts into the element in turn is accepted too. Test
    runtime/200.
- **Wrong rejection:** the `#+private file` tag did not make declarations file-private.
  `is_file_private` now reads the tag. Test runtime_package/m7_private_file_tag.
- **Environmental differences, not defects:**
  - `tests/core/sys/kqueue` and `sys/posix` run `ODIN_ROOT/odin`, which the source tree
    lacks. With the release directory as `ODIN_ROOT`, Vili passes 1/1 and 14/14.
  - `unicode`, `text/i18n` and `test_pr_7848` need downloaded test assets. They fail the
    same tests under both compilers; the sweep script's parser missed official's failure
    count.
  - `encoding/hxa` is also missing its asset, and then traps (no per-test panic recovery
    in `vili test`).
  - `tests/core/mem` crashes in `expect_leaks`, because `vili test` installs no tracking
    allocator (documented).
  - `ols/tests` looks for its `builtin` folder relative to the working directory;
    `scripts/project-check.sh ols` passes 1081/1081.
- **Missing diagnostics, left open (documented):**
  - package privacy (`@(private)`, `#+private`) is not enforced across packages;
  - a deferred-procedure call in a ternary;
  - a field written plainly and also accessed atomically.
