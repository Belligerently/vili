# M4 progress: official `base:runtime`

Working log for M4 (brief: [m4/BRIEF.md](../m4/BRIEF.md)). Upstream is pinned at
dev-2026-12 (`709b1cf`), in `third_party/odin`.

## 1. Survey of the pinned runtime (2026-12-14)

**Files.** `base/runtime` has 13,146 lines in 55 files. For darwin/arm64, 27 files apply
(`#+build` tags and `_os`/`_arch` name suffixes). Their list is in
`m4/runtime-darwin-arm64-files.txt`. The runtime imports `base:intrinsics` (22 files) and
`base/sanitizer` (relative import, from one file).

**What the official compiler keeps for a one-line program.** For
`runtime.print_string("hellope\n")` (`work/m4probe/hello`), `odin build -o:none
-build-mode:llvm-ir` defines 99 procedures:
- startup and cleanup: `main` from `entry_unix.odin`, plus the synthesized
  `__$startup_runtime`, `__$cleanup_runtime` and `__$init_objc_names`;
- context initialization: `default_context`, `__init_context`;
- allocators: arena, temporary and heap (libc `calloc`/`malloc`/`realloc`/`free`);
- the logger and the assertion-failure procedures;
- the ChaCha8 random generator, including its 128-bit SIMD path;
- bounds-check and slice-check error handlers, with and without context;
- `print_*` procedures;
- `memset`, `memory_compare*`, `copy_slice` (polymorphic), `f16_round` (polymorphic,
  constant parameter), the `f16` conversions exported for compiler-rt, and nested
  procedures;
- `__type_info_of` and the type table.

The compiler keeps every procedure that the entry point or an exported or `require`d
declaration references transitively (the minimum dependency set). Context initialization
stores procedure *values* (allocator, logger, random generator), so those procedures and
everything they call are always kept.

**Compiler requirements found in the code:**
- **Required declarations** (`doc.odin`): `Maybe`, `Source_Code_Location`, `Context`,
  `Allocator`, `Random_Generator`, `Logger`, `__init_context`, `_startup_runtime`,
  `_cleanup_runtime`, type-assertion checks and the bounds-check handlers.
- **Thread-local storage on the startup path:** `__init_context` takes
  `&global_default_temp_allocator_data` (`@thread_local`). Needs Mach-O TLV support in the
  native backend.
- **121 `@(builtin)` procedures** (`core_builtin*.odin`), visible in every package
  without an import (`new`, `make`, `delete`, `append`, …). Almost all are polymorphic.
- **`when` chains at file scope**, selecting declarations by `ODIN_OS`, `ODIN_ARCH`,
  `ODIN_BUILD_MODE`, `ODIN_NO_CRT`, `ODIN_TEST`, …
- **Foreign blocks inside procedures**, `@(link_name)`, `@(linkage)`, `@(require)`,
  `@(default_calling_convention)`.
- **`f16`:** `__float16 :: f16 when __ODIN_LLVM_F16_SUPPORTED else u16`. A backend
  without f16 support sets the constant to false, and the runtime then uses `u16` bit
  patterns. This is an upstream-supported configuration, so the runtime source stays
  unchanged.
- **SIMD:** the default random generator's refill uses `#simd[4]u32`
  (`random_generator_chacha8_simd128.odin`, `#+build !i386`).

**Parser coverage at the start of M4:** 2 of 32 runtime, intrinsics, builtin and sanitizer
files parse (`difftest parse-files`). The others stop at the first construct outside the
subset: file tags, imports, `when`, default values, directives, attributes.

## 2. Plan

The upstream runtime decides the order:
1. **Parser:** every darwin/arm64 file of `base:runtime`, `base:intrinsics` and
   `base:builtin` parses to a complete syntax tree. Checking and lowering report anything
   they do not implement as `unsupported`; nothing is silently skipped.
2. **Packages:** imports, `base:`/`core:` collections, stable package identities,
   build-tag and file-suffix selection, `#+private`, file-scope `when`, built-in
   constants (`ODIN_OS`, …), `#config`, `#defined`, `@(builtin)` visibility.
3. **Checking library packages on demand:** the user's packages are checked completely,
   as before. Declarations of `base:runtime` are checked when the program or the
   compiler's required declarations reach them. This is a deviation from upstream, which
   checks every declaration (documented below).
4. **Language features the runtime path needs:**
   - the implicit `context` parameter;
   - procedure values and indirect calls;
   - nested procedures;
   - default and named arguments, `#caller_location`;
   - polymorphic procedures, instantiated by cloning the body;
   - `using`;
   - `any`, `typeid` and type information;
   - the intrinsics the runtime uses;
   - `#simd` (lowered to scalar operations);
   - thread-local globals;
   - global initialization and `@(init)`/`@(fini)`.
5. **Startup:** the runtime's own `main` (`entry_unix.odin`) is the entry point. Vili
   synthesizes `__$startup_runtime` and `__$cleanup_runtime` as the official compiler
   does. The subset mode stays available for the regression corpus.
6. **Tests and measurements:**
   - runtime programs compared with official: stdout, stderr, exit status;
   - `-export-semantics` comparison;
   - runtime-inclusive benchmarks;
   - ABI reproducers;
   - the M4 report.

Architecture preparation (fallible lowering, splitting `lower.rs`, the M3B call-lowering
regression, a source map with file-relative positions and package identities) is done
alongside steps 1–4, where those changes are needed.

## 3. Deviations (running list)

- **Library packages are checked on demand** (step 3). For the unmodified runtime, which
  the official compiler accepts, this changes no output. A program that only an
  error-free runtime makes valid behaves the same. An error inside an unused runtime
  declaration would go unreported by Vili, but the pinned runtime has none.

## 4. Status log

**2026-12-14: first runtime-backed program runs (native backend).**
`runtime.print_string("hellope\n")` with `--runtime` checks, lowers and verifies. It links
with Apple `ld` against libSystem only, and prints the same output and exit status as
official `-o:none`. The Cranelift test backend gives the same result. The interpreter
cannot call foreign `write`; that is a host limitation and is reported as such. Startup
follows upstream: the runtime's C `main` (`entry_unix.odin`, `linkage="strong"`) runs
`default_context()`, then the compiler-synthesized `__$startup_runtime` (the `@(init)`
procedures), then `intrinsics.__entry_point()`, which is the user's `main.main`.

Language work this needed (each part has a differential test, compared on all three
execution paths):
- **Polymorphic procedures** (`156_poly_basic`): templates, inference from argument
  types (`$T`, `$T/[]$E`, `^$T`, `[$N]$E`, `[dynamic]$E`, `map[$K]$V`), constant and
  `typeid` parameters, and procedure-group candidates. Each binding set is an instance
  whose signature and body are checked separately. Checker results are keyed by
  (instance, expression).
- **`#simd` vectors** (`157_simd_lanes`): memory aggregates. The 33 `simd_*` intrinsics
  are lowered to per-lane scalar code with upstream's lane semantics.
- **Constant compound literals** (`158_const_compound`): `A :: [3]i32{...}`,
  `S0: u32x4 : {...}`.
- **`or_return`/`or_else`/`or_break`/`or_continue`** (`159_or_return_else_branch`).
- **Negative multi-pointer indices** (`160_multipointer_negative`).
- **The implicit `context`.** Odin procedures read it through their context pointer.
  A non-"odin" procedure that uses `context`, or calls an Odin procedure, makes one in
  its entry block with `runtime.__init_context`. A write to `context` copies it into a
  fresh local, which stays current until the end of the scope (upstream
  `lb_find_or_generate_context_ptr` and context-stack behaviour).
- Also needed:
  - local `@(static)`/`@(thread_local)` variables (global storage);
  - `#caller_expression`;
  - `when` statement bodies open no scope, as upstream;
  - named nested procedures are checked at the end of their block, so they see later
    sibling declarations, as upstream checks nested bodies after the enclosing body;
  - aliases of intrinsics (`trap :: intrinsics.trap`);
  - `nil` for every type upstream's `type_has_nil` accepts;
  - `#simd[N]T` written with the directive on an array type;
  - procedures with `linkage="strong"` are exported;
  - the OIR convention of "contextless" procedures is C.
- **Pre-existing bug fixed:** `min`/`max` with three or more arguments, and `clamp`,
  used values across the blocks that their branch creates. OIR verification caught it
  (`161_min_max_clamp_multi`).

**Open for runtime compatibility.** Thread-local globals are still emitted as ordinary
globals. That is equivalent for single-threaded programs, but it is not real TLS, so it
is listed as open rather than done.

**2026-12-14 (later): paused mid-step.** Done since the previous entry, each with
differential tests:
- runtime-backed bounds and slice checks (`bounds_check_error_*`,
  `slice_expr_error_*`, `multi_pointer_slice_expr_error_*`);
- rune iteration over strings;
- constant aggregate initializers emitted as static data;
- non-constant global initializers run in upstream's dependency-then-source order;
- `@(init)`/`@(fini)` now also run in subset mode (previously recorded but never called:
  a silent divergence, now fixed);
- the error for calls that need a context at global scope;
- a `runtime` corpus category (stdout, stderr and exit status).

`unsupported/022_global_compound_init` moved to `run/163` (it is supported now).
`cargo test --workspace` passes; two test initializers were updated for the new
`oir::Module.sigs` field.

**Not yet run after the last change:** the full corpus for `164_global_init_order`, the
new reject test, and the global-order change. Remaining for M4: maps, `any`/type info,
real TLS, fallible lowering, benchmarks, the M4 report.

**2026-12-15: maps and 128-bit integers.**
- **Maps on the unmodified runtime.** Lowered as upstream's `-dynamic-map-calls` mode:
  `__dynamic_map_get` / `__dynamic_map_set`, generated per-key hasher and equality
  procedures, static `Map_Info` / `Map_Cell_Info`, iteration as upstream
  `lb_build_range_map`. Covered: index (value, comma-ok, `or_else`), insertion and
  compound assignment, `in` / `not_in`, `len` / `cap`, `for k, v` / `for k, &v` / `for k`,
  `delete_key`, `clear`, `reserve`, `delete`, nil maps, maps in structs and through
  pointers. Upstream's default (non-dynamic-calls) mode inlines the probing; the result
  is the same, and so is iteration order, which is seeded by the map's address.
- **Key types:** integers, booleans, enums, bit_sets, pointers, `rawptr`, `f32`, `f64`,
  runes and `string`. Others (structs, arrays, `cstring`, ...) are refused as
  `[unsupported]`, because Vili has no comparison for them yet
  (`unsupported/025_map_struct_key`). Maps without `--runtime` are refused too
  (`unsupported/027_map_subset_mode`).
- **`i128` / `u128`** were needed by the runtime's map code. They are 16-byte memory values
  in the lowering (passed like 16-byte aggregates) and are operated on in 64-bit halves:
  `+ - *`, bitwise operators, shifts (also by 128-bit amounts), comparisons, integer
  conversions, constants and compound assignment. The 64x64 high product is built from
  32-bit partial products (OIR has no multiply-high). The backends are unchanged.
  Refused as `[unsupported]`: division and remainder (`unsupported/026_int128_division`),
  float conversions, `min`/`max`/`abs`/`clamp`, bit intrinsics, enum and bit_set backing
  types, `#c_vararg` arguments. **ABI note:** a 128-bit integer is passed as a 16-byte
  aggregate; Apple's C ABI passes `__int128` in an aligned register pair, which can
  differ when it would start in an odd register. Not yet checked by the ABI matrix.
- Also: `len`/`cap` look through one pointer, as upstream does; `#assert`/`#panic` are
  allowed as statements; a scope-restore bug on an error path in polymorphic group
  inference fixed (found by clippy).
- Tests: `runtime/008_map_basic`, `runtime/009_map_keys_growth`, `run/165_int128`,
  unsupported 025-027. Corpus **233 passed, 0 failed**; `cargo test --workspace` and
  `cargo clippy --all-targets -D warnings` clean.

**2026-12-15: `typeid`, `any`, type information, `using` fields, aggregate equality.**
- **`typeid`** matches the official values: SipHash-2-4 with upstream's key over upstream's
  canonical type string (reimplemented from `name_canonicalization.cpp`; `types/canon.rs`).
  Local types use upstream's `pkg::proc::Name::$N` form. **Known difference:** Vili interns
  procedure types structurally and keeps the parameter names of the first signature of
  each shape; upstream hashes each signature's names, so `proc(a: int)` and `proc(b: int)`
  get different typeids there (they are still the same type). `typeid_of`, `T == U` on
  types, and `switch` on a `typeid` with type cases are supported.
- **`any`**: conversion (an addressable operand is referred to in place, anything else
  copied, as upstream), `.data`/`.id`, comparison with `nil` (upstream's rule: `== nil` when
  the data pointer or the id is nil), single and comma-ok type assertions, type switches
  (also by reference). `unsupported/019_any` was retired: `run/166_any` replaces it.
- **Type information on the runtime.** The checker computes the closure of the types that
  need run-time type information (upstream `add_type_info_type_internal`, from every
  basic type Vili has and every recorded type). The lowering emits one constant record per
  type, in the runtime's own `Type_Info_*` layouts with every offset taken from the
  runtime's declarations: header (size, align, flags, typeid, variant), and the Named,
  Integer, Rune, Float, String, Boolean, Any, Type_Id, Pointer, Multi_Pointer, Procedure
  and Parameters, Array, Dynamic_Array, Slice, Struct, Union, Enum, Map, Bit_Set and
  Simd_Vector records. `runtime.type_table` is initialized with upstream's hash table
  (size 2n+1, home index `(id<<1)*n >> 64`, linear probing, slot 0 the invalid type).
  `type_info_of(T)` is the record's address, and `type_info_of(id)` calls
  `runtime.__type_info_of`. Struct and union records carry the generated `equal`
  procedure, as upstream does. Also added: `ODIN_DEFAULT_CALLING_CONVENTION` and its enum.
  **Not emitted:** records for types Vili does not have (complex, quaternion, the
  endian-specific integers, matrices, `#soa`, bit_fields, enumerated arrays); the table
  then has fewer entries than official, which changes slot positions but not lookups.
  `Type_Info_Named.loc` and `.pkg` are empty for types without a declaration record (none
  in the corpus).
- **Type assertion failures** with the runtime go through
  `runtime.type_assertion_check2_*` at the asserted expression, as upstream: the message
  ("Invalid type assertion from U to int, actual type: string") and the trap match
  official. Subset mode still traps.
- **`using` struct fields**: selection through them (breadth first, as upstream) and the
  implicit conversions of a struct or a pointer to one of its `using` fields (upstream
  `check_is_assignable_to_using_subtype`), nested included. `using` on a field of a
  non-struct type (a pointer to a struct) is refused as `[unsupported]`.
- **Equality of structs, unions and arrays** (`==`, `!=`), which Vili rejected before
  (with the wrong category). Simply comparable types are compared bytewise, others through
  a generated equality procedure (upstream `lb_compare_records` /
  `lb_equal_proc_generate_body`); arrays element by element. NaN and signed zeros behave
  as official.
- **Checker fix (deviation from M3 behaviour):** an enum `switch` or a union type switch
  with missing cases now needs `#partial` even when it has a default case, as upstream;
  Vili wrongly accepted it before (`reject/m4_switch_default_not_exhaustive`).
- Tests: `run/166_any`, `run/167_using_fields`, `run/168_using_subtype`,
  `run/169_aggregate_equality`, `runtime/010_typeid_values`,
  `runtime/011_typeid_local_types`, `runtime/012_type_info_records`,
  `runtime/013_type_assert_union_fail`, `runtime/014_type_assert_any_fail`,
  `reject/m4_switch_default_not_exhaustive`. Corpus **242 passed, 0 failed**;
  `cargo test --workspace` and `cargo clippy --all-targets -D warnings` clean.

**2026-12-15: thread-local storage, `cstring` conversions, array broadcasting.**
- **Real thread-local storage (Mach-O TLV).** `oir::Static` gained `thread_local`. The
  native backend puts the initial value in `__thread_data`, and the `object` writer adds
  the `__thread_vars` descriptor (`_tlv_bootstrap`, key, initializer), which dyld sets up.
  An access is `adrp`/`ldr` of the descriptor
  (`ARM64_RELOC_TLVP_LOAD_PAGE21`/`PAGEOFF12`), then a call of its thunk (`x0` in and
  out). The register allocator treats the access as a call: values live across it go in
  callee-saved registers, and the function is no longer a leaf. Cranelift uses
  `tls_model=macho` and `tls_value` (test backend only). The verifier refuses link-time
  pointers to a thread-local static, since none exist. `runtime.global_default_temp_allocator_data`
  (used by `__init_context`) and the random generator state are now per thread, as
  upstream. The interpreter has one thread, so a thread-local static is a plain static
  there.
- **Diagnostics as upstream:**
  - a global `@(thread_local)` with an initializer;
  - `@(export)` together with `@(thread_local)`;
  - `@(static, thread_local)`;
  - a model name other than upstream's five;
  - a static local whose initializer is not a constant, including a procedure value,
    which Vili accepted before (deviation from earlier M4 behaviour, now matching
    upstream).

  A local `@(thread_local)` with a constant initializer is allowed, as upstream.
- **`cstring` conversions:**
  - `string(c)` calls `runtime.cstring_to_string`, as upstream's `lb_emit_conv` does;
  - `cstring` ↔ `^u8` and `[^]u8` are allowed. Vili previously allowed `cstring` ↔ any
    multi-pointer, which upstream refuses; now only `[^]u8`.

  `cstring_len` runs the runtime's NEON-shaped `#simd[16]u8` code.
- **Array programming broadcast** (upstream `check_distance_between_types` /
  `convert_to_typed`). A value assignable to the element type is accepted where `[N]T` or
  `#simd[N]T` is expected, nested arrays included, and fills every element. The
  expression keeps the element type; the lowering stores element 0 and copies the filled
  prefix over the rest, doubling it, which is straight-line code with `log2 N` copies.
  This covers `simd_lanes_eq(v, 0)` in `cstring_len`.

  **Not done:** arithmetic operators on arrays and `#simd` values (`v + 2`, `a * b`),
  which the runtime does not use, are still refused as `invalid-op`.
- Tests: `runtime/015_thread_local_threads` (four pthreads, per-thread counters, globals
  and locals, initializer re-applied in each new thread), `runtime/016_thread_local_init`
  (string/cstring initializers, `context.temp_allocator`, `cstring_to_string`),
  `runtime/017_broadcast`, `reject/m4_thread_local_init`,
  `reject/m4_static_thread_local`, `reject/m4_static_init_not_constant`,
  `reject/m4_static_init_proc_value`, and an `oir` verifier negative case.
- Results: corpus **249 passed, 0 failed**. `cargo test --workspace`, `cargo clippy
  --all-targets -D warnings` and `cargo fmt --check` are clean. Formatting the workspace
  touched only files already changed in M4.

**2026-12-15: architecture preparation (brief §2).**
- **Fallible lowering.** `lower::lower` returns `Result<Module, Diag>`
  (`lower/guard.rs`).
  - The lowering tracks the source position of the expression or statement it is
    lowering.
  - An expression or statement kind it has no translation for is refused with a
    positioned `[unsupported]` diagnostic. Lowering continues with a placeholder of the
    right type, and the module is discarded.
  - Any other broken invariant (`panic!`, `unreachable!`, `expect`) is caught at the
    lowering boundary and reported as a positioned `[internal-error]` diagnostic (new
    category) instead of a Rust panic. The panic hook stays quiet only while that thread
    is lowering.
  - The in-process tools (bench, fuzz, frontend bench, limits test) report lowering
    errors as results. The fuzzer treats a refusal of a checked program as an oracle
    failure.
  - Unit tests cover the positioned panic and the first-refusal rule.
- **The fuzzer found two programs the checker accepted and the lowering could not
  translate:** `$name` on an ordinary variable used as an expression. Before this change
  that was an internal panic; with fallible lowering it surfaced as a refusal. The checker
  now accepts `$name` in an expression only for polymorphic bindings (constants and
  types), and reports anything else as upstream does: `'$b' is not a type`, at the
  official position (`reject/m4_poly_name_on_variable`). `difftest fuzz 3000 77` and
  `fuzz 5000 9001` then report 0 failures; `difftest gen 150 4242` passes 150/150.
- **`lower.rs` split.** Four sections moved unchanged into child modules:
  `lower/stmt.rs` (statements, loops, switch), `lower/unions.rs` (tags, construction,
  type switch), `lower/call.rs` (calls and ABI argument passing) and `lower/ops.rs`
  (comparisons, arithmetic, conversions). `lower.rs` went from 3,484 to about 2,130 lines.
- **The M3B frontend regression.** Investigated with the M3 tooling (`difftest frontend`,
  S5 = 100k-line scalar synthetic) and `sample` profiles; instruction counts in millions.
  M4 had made it worse than M3B before the fixes:

  | S5 frontend | M3A | M3B | M4 before | M4 after |
  |---|---:|---:|---:|---:|
  | total instructions | 835 | 1,017 | 1,240 | **966** |
  | check | 321 | 381 | 532 | **313** |
  | lower | 235 | 345 | 380 | **345** |
  | allocation calls | 688k | 913k | 1,222k | **650k** |
  | OIR instructions | 451,027 | 451,027 | 495,027 | **451,027** |

  Causes found and fixed:
  1. **Eager error text.** The checker formatted every constant as decimal text when
     checking its representability, although the text is used only in error messages
     (`represent`). The text is now built only on failure.
  2. **Range checks on big integers.** `IntTy::contains` built its bounds as heap big
     integers for every constant. Values that fit in an `i128` now take a fast path.
  3. **Extra OIR in compound assignments.** Since M4, every `x op= y` stored `y` in a
     temporary local and read it back (8 extra OIR instructions per S5 function). The
     value is now kept only when evaluating the target creates blocks (`has_cf`), the
     only case that needs it.
  4. **Per-call copies.** Call lowering deep-copied the callee's parameter types, result
     types and lowered ABI signature on every call. A direct call now borrows them from
     the checker's tables.
  5. **List machinery for single assignments.** `x = y` went through vectors built for
     multiple assignment. It now has an equivalent single-value path.

  The generated code is unchanged: the OIR text of S3, S4 and S5 is identical to the M3
  build's (commit `29e5467`, built separately from `git archive`), and so are the
  executables, byte for byte when built to the same file name.

  Remaining gap to M3A (+16% in total, lowering +47%): position tracking, `context`
  passing and the aggregate-aware paths that scalar code also goes through, plus OIR
  vector growth. Per the brief, M4 does not become a frontend-optimization milestone;
  the remaining work is recorded for later.
- **File-relative spans and package identities.** Already in place from step 1:
  - spans are offsets into the program's concatenated text, and `SourceFile::locate`
    maps them to a file-relative position, which diagnostics and `#location` use;
  - a package is identified by its canonical directory, and indices are assigned in
    deterministic load order.

  Storing spans per file is deferred to incremental compilation (M7).
- **Kept, as the brief asks:** the 2 GiB type-size limit and the documented
  recursive-type divergence (the runtime did not require resolving it).
- Tests: `reject/m4_poly_name_on_variable` and `runtime/018_or_return_union` were added,
  and `or_return` with a union error value matches official.

**2026-12-15: `-export-semantics` comparison (brief §6; deferred from M3).**
- **Tools.**
  - `vili check --export-uses PATH` (`crates/vili/src/semantics.rs`) writes Vili's name
    resolution from the checker's tables. For each resolved identifier (uses) and declared
    name (definitions) it records:
    - the file and byte offset;
    - the entity's name and kind, in upstream's vocabulary;
    - the file and offset of its declaration;
    - its type.
  - `python3 -I m4/bench/semantics.py LABEL` runs it and the official
    `odin check -export-semantics:json` on every valid corpus program (run, runtime and
    package directories), and compares the two occurrence by occurrence. Results are in
    `m4/results/semantics/m4/`.
- **Result (159 programs).**
  - Of the 37,490 occurrences both sides export, 37,477 resolve to the same entity (name,
    kind and declaration).
  - The 13 that differ are all `card`, which Vili implements as a compiler built-in while
    upstream declares it as a runtime procedure. The behaviour is the same.
  - Types: 34,803 occurrences have identical types and 1,805 more differ only in spelling
    (`proc "c"` vs `proc "cdecl" `, `..T`, `#align(N)`, enum values). The other 52 are:
    - enum members inside their own enum's body, typed with the backing type in Vili and
      with the enum upstream (not observable);
    - parameters of generic procedures, where upstream merges all instances into the
      generic type (`$T`) and Vili reports the first instance.
- **Divergences the comparison found, all fixed (each now has a corpus test):**
  1. **Which declarations make a new type.** Upstream (`is_type_distinct`): struct, union,
     enum, bit_field and procedure-type literals always do; `bit_set` (like pointers,
     arrays, maps) is an alias. Vili had `bit_set` declarations as new named types and
     procedure types as aliases, so `typeid_of(Colors) == typeid_of(bit_set[Color])`,
     type switches and printed type info differed from official. Procedure types with
     identical signatures are now assignable whether or not they are named (upstream
     `check_distance_between_types`). Test: `runtime/019_type_decl_identity`.
  2. **A type used as a `typeid` value** in a procedure argument (`f(int)`) or a
     compound-literal element (`[2]typeid{int, string}`) was rejected. It is now accepted
     wherever an operand is converted to `typeid`. Test: `runtime/020_type_as_typeid_value`.
- **The exporter follows upstream's conventions:**
  - a call through a procedure group is reported as the selected procedure;
  - an instance of a generic procedure as the generic procedure
    (`semantics_declared_entity`);
  - named results as parameters;
  - import names are not exported as definitions.
- **Not compared (oracle limits; 1,150 occurrences only upstream exports):**
  - struct fields: 441 (Vili keeps no field declaration positions);
  - parameters: 323 (of foreign procedures, of named arguments `f(x = 1)`, and inside
    generic bodies);
  - types: 155 (generic `$T` names, `any` in `#c_vararg ..any`);
  - foreign library names: 140;
  - constants: 70 (implicit selectors `.Red`, polymorphic constant parameters);
  - labels: 17;
  - `case nil`: 2;
  - one built-in and one import inside generic bodies.

  None of these are resolution disagreements.
- Corpus after these changes: 253 passed, 0 failed.

**2026-12-15: runtime-mode gaps found while preparing the benchmarks (all fixed, each with a
corpus test).**

Building the M3B aggregate workload A3 and three new runtime-heavy programs with the
runtime showed four gaps. Each now builds and matches official on native and Cranelift:
1. **`card` and `bit_set` generic patterns.**
   - In runtime mode, `card(x)` resolves to the runtime's
     `@builtin card :: proc "contextless" (s: $S/bit_set[$E; $U]) -> int`. Vili did not
     recognise `bit_set[$E; $U]` as a polymorphic pattern.
   - It now matches as upstream does, verified against dev-2026-12: `$E` binds the
     element type (the enum, or `int`/`rune` for a range), and `$U` is never bound.
   - Also added: `intrinsics.type_bit_set_underlying_type` (upstream `bit_set_to_int`).
   - Test: `runtime/021_bit_set_generics_card`.
2. **Empty compound literals of any type** (`T{}` with `T = int`) are the zero value, as
   upstream allows. Test: `runtime/022_empty_compound_zero`.
3. **Dynamic arrays can be indexed and sliced** (`d[i]`, `d[lo:hi]`). They index their
   elements like a slice, and `d[:]` is a slice. Indexing goes through any pointer, as
   upstream's `type_deref` does (`p: ^[dynamic]T; p[i]`, and likewise `^[]T`). Bounds
   failures report through `runtime.bounds_check_error`, with the same message and status
   as official. Test: `runtime/023_dynamic_array_index_slice`.
4. **The `-export-semantics` fixes above:** which declarations make a new type, and types
   as `typeid` values.

**2026-12-15: upstream ABI reproducers (prepared, not submitted).**

`m4/upstream-reproducers/F1-narrow-c-results/` and `.../F2-small-aggregates-on-stack/`
each hold:
- a minimal Odin program and a C file;
- `run.sh` (official compiler from `$ODIN`, clang);
- the output observed with official dev-2026-12 and with Vili;
- a draft issue that names the responsible code in `src/llvm_abi.cpp`.

The two defects:
- **F1:** `proc "c"` results of 8 or 16 bits are not extended.
  `add_u8(200, 100)` reaches a clang `-O2` caller as 300. The cause is that
  `lbAbiArm64::compute_return_type` calls `non_struct(c, return_type, nullptr)` with no
  source type, so the result gets no `zeroext`/`signext`.
- **F2:** non-HFA aggregates of 8 bytes or less, passed on the stack to a `proc "c"`, are
  lowered to `iN` and packed. The C callee reads `q=11 t.a=0 t.b=0` and an `s.a` that
  changes from run to run, instead of `9 10 11 12`. The cause is `lbAbiArm64::compute_arg_types`.

Nothing has been sent upstream; that needs your approval.

**Oracle limitations (temporary):**
- **Cranelift test backend.**
  - It shares Vili's frontend, checker, lowering, OIR verifier and ABI lowering (`abi.rs`).
    It is therefore an independent oracle for the native code generator only. Defects in
    the shared stages are caught only by the comparison with official.
  - Every corpus program, generated program and fuzz case is also compiled with Cranelift,
    including thread-local storage (Cranelift's `tls_value` with `tls_model=macho`, an
    independent implementation of the access sequence).
  - No M4 program needed a Cranelift-specific exclusion.
  - Its code generation takes 9–15× the native backend's instructions (R0 to A3 in the
    counts below). That does not matter for an oracle.
- **OIR interpreter.**
  - It cannot run programs that use the runtime. The runtime's first foreign call (`write`
    from `print_string`) stops it with "interpreter limitation"; the runtime also needs
    `malloc`, `pthread_*` and `exit`, which the interpreter host does not model.
  - Runtime programs are therefore compared official vs native vs Cranelift: three
    executions, not four.
  - The interpreter still checks every subset-mode program (run, package, `gen`,
    `sem`), and it has one thread (thread-local statics are plain statics there).
- **`-export-semantics` comparison:** see the oracle limits listed in its entry above.

**2026-12-15: equivalent work with the runtime (found while preparing the benchmarks).**

Comparing the procedures and type tables that official and Vili keep for the empty program
(R0, `main :: proc() {}` with the runtime) showed that Vili kept more than upstream's minimum
dependency set:

| R0 | official `-o:none` | Vili before | Vili after |
|---|---:|---:|---:|
| procedures in the executable | 99 (+ `__$init_objc_names`) | 118 | 86 |
| type table slots / occupied | 1 / 1 | 315 / 158 | 1 / 1 |
| generated `equal` procedures | 0 | 19 | 0 |

Fixes:
1. **Type assertion handlers.** `runtime.type_assertion_check2_*` were forced into every
   program. Upstream adds them only at a type assertion (`check_type_assertion`). Through
   `print_typeid` they kept `print_type` and `write_write_type` (23 KB of code). Vili now
   adds them at each type assertion; both variants, because the lowering picks one per
   procedure later.
2. **Always-kept procedures.** Upstream always keeps `memset`, `memory_equal`,
   `memory_compare`, `memory_compare_zero` and `__type_info_of`
   (`FORCE_ADD_RUNTIME_ENTITIES`). Vili now keeps them too.
   - Not kept: `matrix_bounds_check_error_*`, because Vili has no matrix types.
   - The `f16` conversion exports (`__truncsfhf2`, ...) and their `f16_round` instances are
     absent, because Vili builds the runtime with `__ODIN_LLVM_F16_SUPPORTED = false`.
     That accounts for the remaining 13 procedures.
3. **The type table holds only the types that reached declarations need.**
   - Upstream gathers each reached declaration's `type_info_deps` (`add_dependency_to_set`).
     It also records the basic types, but on the builtin context, whose declaration is
     never in that set.
   - Vili seeded the table with every basic type (its comment said upstream does this),
     and the closure then pulled in the records of `string`, `any`, and so on. It now
     starts from the recorded types only.
   - Approximation: Vili checks every user procedure, reached or not, so the types an
     unreachable user procedure records are kept (as its code is).
4. **Typeids of structs with `using` fields.** Upstream's canonical type string writes a
   `using` field as `#subtype using name` (`EntityFlags_IsSubtype` includes
   `EntityFlag_Using`); Vili wrote `using name`. Every struct with a `using` field had a
   different typeid from official's. That includes the runtime's own `Type_Info_*` bases,
   so it was visible through `type_info_base(...).id`. Fixed in `types/canon.rs`.

Remaining type-table difference (already listed): procedure-type parameter names. Vili
interns procedure types structurally, so `proc(rawptr, rawptr) -> bool` with and without
parameter names is one type with one typeid. Upstream has two. Any program whose table
includes `Type_Info_Map` (through `Map_Info.key_equal`) therefore has 2 occupied slots fewer
than official, and `Map_Info`'s base struct has a different typeid.

Tests: `runtime/024_typeid_using_fields`. Its output is identical to official's; the M4
build from before this fix prints different typeids on 4 of its 8 lines.

**2026-12-15: benchmarks (brief §5: representative M2/M3 benchmarks and runtime-inclusive
comparisons).**
- **`m4/bench/m4_bench.py`** (new). Sections:
  - `counts`: `/usr/bin/time -l`, median of 5, giving instructions retired and peak RSS;
    plus Vili's `--timings` phases. Instruction counts do not depend on the power source.
  - `e2e` and `runtime`: hyperfine; AC power only.

  The script checks that every configuration prints the same stdout and stderr and exits
  with the same status before measuring anything.
- **Workloads:**
  - R0 (empty `main`) and R1 (`runtime.print_string`);
  - the M2 scalar synthetics S3, S4, S5 (1k / 10k / 100k lines);
  - the M3B aggregate workloads A1–A3;
  - the M3 runtime programs RA1–RA5;
  - three new runtime-heavy programs, which run the runtime's own code at run time:
    `m4/bench/runtime/RM1_map` (maps), `RM2_dynarray` (dynamic arrays, `append`, the
    temporary allocator) and `RM3_strings_any` (strings, `any`, type switches).
- **Configurations:**
  - official `-o:none` and `-o:minimal`;
  - Vili native, native-baseline and Cranelift, all with `--runtime`. These compile the
    same runtime as official, so this is **equivalent compilation work**;
  - Vili native without the runtime ("subset"), the M2/M3-style number. It is reported
    separately and labelled "not equal work".
- **The M3 scripts** `m3/bench/frontend.py` and `m3/bench/m3b_bench.py` gained an opt-in
  `RESULTS_ROOT` environment variable, so M4 runs do not overwrite M3's results. With the
  variable unset nothing changes.
- **`m4/bench/m4_timed.sh`:** the timed session (M2 suite, M3A frontend and M3B suite with
  the M3 and the M4 build, then the M4 e2e and runtime sections). It refuses to run off AC
  power.
- **Frozen binaries:**
  - `work/m3-commit-bin/`: built from `git archive 29e5467`;
  - `work/m4-bin/`: the final M4 build, with SHA-256 in `PROVENANCE`;
  - `work/m4-bin-pre-ti/`: the M4 build before the equivalent-work fixes, kept for the
    record.
- **Frontend counts, M3 build vs M4 build** (`m4/results/frontend-counts/comparison.md`;
  identical OIR):

  | S5 frontend | M3 build | M4 build |
  |---|---:|---:|
  | total instructions | 1,017.3M | 964.0M (−5.2%) |
  | check | 381.5M | 314.2M |
  | lower | 344.9M | 339.7M |
  | parse | 251.7M | 272.1M |
  | allocation calls | 913k | 650k |

**2026-12-15: fuzz finding (pre-existing in M4).** `difftest fuzz 5000 9001` became 1
failure once the corpus gained a seed (`run/170_config_defined`), so the mutations changed.
The failing input was a direct call to a polymorphic procedure, `sz([3]q16)`, whose argument
does not check.
- **Cause:** inference described each argument and turned an argument error into "no
  binding". That is right for a procedure-group candidate, but a direct call expects
  inference to succeed, so it panicked. The build from the start of the day panics too.
- **Fix:** in a direct call the argument's error is now reported, at upstream's position:
  `Undeclared name: q16` at 4:12. Test: `reject/m4_poly_arg_undeclared`.
- **Also added:** `run/170_config_defined`, covering `#config` defaults (integer, string
  and bool), `#defined` on declared and undeclared names inside `when`, and `#line`.

**2026-12-15: runtime-inclusive counts (final build).** `m4_bench.py counts`, battery power,
instructions and peak RSS of the compiler process (median of 5). Equal work: both
compilers compile the same runtime.

| | R0 | S5 | A3 |
|---|---:|---:|---:|
| official `-o:none`, instructions | 898M | 15,667M | 26,695M |
| Vili native, instructions | 101M | 1,416M | 3,158M |
| ratio | 8.9× | 11.1× | 8.5× |
| official `-o:none`, peak RSS | 152 MiB | 396 MiB | 541 MiB |
| Vili native, peak RSS | 38 MiB | 83 MiB | 146 MiB |
| Vili native in subset mode (not equal work) | 22M | 1,337M | 2,646M |

All tables, including code size and the phase breakdown, are in
`m4/results/m4-bench/counts.md`, generated by `m4/bench/counts_table.py`. Timed sections
still need AC power.

**2026-12-15: constant `len`/`cap` are untyped integers.** The final `-export-semantics`
run included the new `#config` test, where official types `NAME_LEN :: len(#config(...))`
as `untyped integer` and Vili as `int`.
- **Observable:** `x: f64 = len("abcdef")` is valid upstream; Vili refused it with a type
  mismatch.
- **Upstream rule** (`check_builtin.cpp`, `BuiltinProc_len`): `len` of a constant string,
  and `len`/`cap` of an array, enum type or `#simd` vector, are untyped integer
  constants.
- **Fix:** Vili now does this for the cases it supports (constant strings and arrays).
  Enum-type `len` and `#simd` `len` remain unsupported.
- **Test:** `run/171_len_untyped_constant`.
- The OIR of S3–S5 and A1–A3 in subset mode is still byte-identical to the M3 build's.
- **Final `-export-semantics` comparison** (final build, 165 programs,
  `m4/results/semantics/m4/`):
  - 37,820 of the 37,833 compared occurrences resolve the same. The 13 others are `card`
    in subset mode.
  - 60 type differences, all in the two known categories: 51 enum members inside their
    own body and 9 generic parameters.
  - 1,196 occurrences only official exports.
