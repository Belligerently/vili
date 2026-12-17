# M5.5 step 6: real-world projects and upstream tests

Date: 2026-12-16. Compiler: the release candidate `vili 0.1.0-alpha.1` (native-only, built by `release/build.sh`; revision `934026588b21+uncommitted-0c792ba4ba70; executable SHA-256 `0a952aa6…``). Reference: official Odin `dev-2026-12` (`709b1cf`).

## Method

`m5.5/scripts/realworld.sh OUT.tsv TARGETS.tsv` runs every target with both compilers and classifies the result. The targets (`m5.5/results/realworld/targets.tsv`) are:

| Source | Targets | How chosen |
|---|---:|---|
| ols `d2d09b5` | 2 | the server (`build`) and its tests (`test`), with the project's `-collection:src=...` |
| karl2d `0f9f6a3` | 32 | every example (`build`: they open windows) |
| odin-http `5e301be` | 7 | the package (`check -no-entry-point`) and every example (`build`: servers and clients) |
| markdown-preview `8d17653` | 9 | each package of `markdown-core` (`check`) |
| Odin `examples/` | 3 | `demo` (`run`), `all` (`check`), `android` (`build`) |
| Odin `tests/core` | 63 | every test package (`test`) |
| Odin `tests/internal` | 1 | `test` |
| Odin `tests/issues` | 258 | every command of upstream's `tests/issues/run.sh`, with its flags (`m5.5/scripts/issues_targets.py`). Loops over targets and SIMD features are expanded to one target per combination; `-out:` paths are dropped. |

Projects and upstream sources are pinned and unmodified. Each mode compares:
- `run`: stdout, stderr and exit status of the two executables (official `-o:none`), with a 10-second limit;
- `build`: that both compilers build the target (the programs are interactive and are not run);
- `check`: that both accept the target;
- `test`: `odin test -o:none` against `vili test`, the numbers of passing and failing tests and the exit status.

**Categories:**
- Agreement: `same`, `compiles`, `checks`, `tests-same`.
- Vili wrong: `differs`, `tests-differ` (different behaviour), `vili-ice` (internal error or crash), `vili-link` (link failure), `vili-rejects` (valid code rejected), `vili-accepts` (code the official compiler rejects is accepted: a missing diagnostic).
- Not comparable: `vili-unsupported` (Vili names a feature it does not implement), `vili-option` (a command-line option or target Vili does not support), `n/a` (the official compiler rejects the target too: most of `tests/issues` are intentional error tests).

The release archive leaves out `vendor:`, so the RC ran with `ODIN_ROOT` set to the full pinned Odin tree (`third_party/odin`, the same commit). This is the documented way to use `vendor:` packages.

## Results (run 4, release candidate)

| Project | Targets | same | compiles | checks | tests-same | vili-rejects | vili-accepts | vili-unsupported | vili-option | n/a |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| karl2d | 32 | 0 | 0 | 0 | 0 | 0 | 0 | 31 | 0 | 1 |
| odin-http | 7 | 0 | 0 | 0 | 0 | 0 | 0 | 5 | 0 | 2 |
| ols | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 0 |
| markdown-preview | 9 | 0 | 0 | 2 | 0 | 0 | 0 | 5 | 0 | 2 |
| Odin examples | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 2 |
| Odin tests/core | 63 | 0 | 0 | 0 | 6 | 0 | 0 | 56 | 0 | 1 |
| Odin tests/internal | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 |
| Odin tests/issues | 258 | 2 | 11 | 12 | 35 | 14 | 5 | 54 | 24 | 101 |
| **total** | **375** | **2** | **11** | **14** | **41** | **14** | **5** | **155** | **24** | **109** |

**No target built by both compilers behaves differently, and no target crashes Vili.**

### By project

- **ols:** the server and its tests stop at compound literals of dynamic arrays and maps (`#+feature dynamic-literals`, `src/server/ast.odin`). Runs 1–3 reported both targets as rejected by the official compiler too. That was a bug in the evaluation script: the repository path contains a space, and the `-collection:src=` flag was split in two. Fixed before run 3 was completed. By hand, the official compiler builds the ols server in about 1 s, using 690 MB.
- **karl2d:** 30 examples stop at `[dynamic; N]T` (the fixed-capacity dynamic array type, `karl2d.odin:8394`), 2 at `#exists` and 1 at `#load`. One example (`minimal_hello_world_web`) is for the web and has no `main`; both compilers reject it.
- **odin-http:** the package and 4 examples stop at `[dynamic; N]T` in `core:nbio`. The official compiler rejects the `client` example (an API mismatch with `dev-2026-12`) and `tcp_echo` (a path that does not exist).
- **markdown-preview:** 2 packages (`base`, `svg`) check completely. The others stop at `#load`, `#soa` or array arithmetic. The renderer needs a compiled Metal shader (`quad.metallib`) that the repository does not contain, so the official compiler rejects it too. External dependencies: prebuilt C libraries (md4c, a formula renderer) and Metal.
- **Odin examples:** `demo` stops at dynamic literals. `all` needs compiled `vendor` libraries (cgltf), and `android` needs Android glue; the official compiler rejects both.
- **Odin `tests/core`:** 6 packages give the same results (`encoding/base32`, `encoding/entity`, `encoding/hex`, `encoding/varint`, `math/big_cutoffs`, `terminal/ansi`: 66 tests). 56 stop at a named unsupported feature. `sys/windows` is Windows-only.
- **Odin `tests/issues`:** see the next section.

### Upstream `tests/issues`

Of the 258 targets: **60 agree** (35 test packages with the same results, 63 tests in all; 12 checks; 11 builds; 2 runs with the same output). 54 stop at a named unsupported feature and 24 use an option or target Vili does not support. 101 are rejected by the official compiler too: most are tests that expect an error, which upstream checks for by message. 14 are wrong rejections and 5 are missing diagnostics; there are no different outputs, internal errors or link failures.

**Wrong rejections still open** (R-72), each a diagnostic and none wrong code:

| Test | Vili's error | Cause |
|---|---|---|
| 7260 | `'A{0 = 0, 1 = 1} == {1 = 1, 0 = 0}' is not a constant boolean` | comparison of constant compound literals |
| type_info_variant_shim | `Invalid type for this type switch 'Type_Info_Struct'` | type switch on a `Type_Info` variant through a shim |
| 3973_valid | `Unknown field 'name' in structure literal` | a field reached through `using` named in a literal |
| 4578 | `Undeclared name: T` | default value naming the procedure's `$T` |
| 7430 | `Undeclared name: T` | local type used before its declaration |
| 7502 | `Undeclared name: View` | local type used before its declaration |
| 6853 | `Too few values in structure literal, expected 5, got 4` | multi-value call filling several fields |
| 7566 | `Expected a constant value for the polymorphic parameter 'dims'` | a local constant compound literal built from `$` parameters, passed as a constant polymorphic argument |
| 7598 | `Cyclic reference to 'C'` | cycle through a procedure body |
| 7708 | `Cannot determine type for implicit selector expression '.A'` | implicit selector with polymorphic records |
| equal_proc_dependencies | `Cannot convert '1' to 'Quaternion'` | untyped constant to quaternion |
| const_array_broadcast | `Cannot convert '8192' to 'Target'` | constant broadcast to an enumerated array of a `distinct` type |
| decl_order | `'lib' is not a foreign library` | `foreign` block naming a library a later `when` declares |
| poly_using_subtype | `Cannot determine polymorphic type from parameter: '[]^Expr' to '[]$T'` | `using` subtype in a polymorphic slice |

**Missing diagnostics** (R-73): `7421_tagged_duplicate` (duplicate `case false`), `global_when_cycle_ambiguous`, `nesting_limit` (100 levels), `7938` (missing `return` after `or_else`), `2395` (`#no_nil` with one variant). `define_config_errors` expects 8 errors; Vili reports the first.

**Options and targets** Vili does not support: other targets (`wasi_wasm32`, `wasi_wasm64p32`, `js_wasm32`, `js_wasm64p32`, `linux_amd64`, `linux_riscv64`, `freestanding_amd64_sysv`), build modes `obj`, `lib` and `dll`, and `-all-packages`, `-integer-division-by-zero:*`, `-lifetime-markers`, `-ignore-warnings`, `-path-prefix-map`.

### First unsupported features

| First unsupported feature | Targets |
|---|---:|
| '[dynamic; MAX_TOUCHES]Touch' is not supported by Vili yet | 28 |
| '#soa' types are not supported by Vili yet | 13 |
| '#load' is not supported by Vili yet | 9 |
| compound literals of dynamic arrays and maps ('#+feature dynamic-literals') are not supported by Vili yet | 7 |
| iterating over the values of a type is not supported by Vili yet | 6 |
| '[dynamic; QUEUE_SIZE]kq.KEvent' is not supported by Vili yet | 5 |
| #align(64) above 16 is not supported by Vili | 5 |
| intrinsics.atomic_exchange_explicit is not supported by Vili yet | 5 |
| procedure values are not supported by Vili yet | 4 |
| this conversion of 128-bit integers is not supported by Vili yet | 3 |
| 'matrix[2, 2]f32' is not supported by Vili yet | 3 |
| '#exists' is not supported by Vili yet | 2 |
| intrinsics.atomic_thread_fence is not supported by Vili yet | 2 |
| intrinsics.unlikely is not supported by Vili yet | 2 |
| 'matrix[4, 4]f32' is not supported by Vili yet | 2 |
| 'bit_field' types are not supported by Vili yet | 2 |
| static local initializers that are not constant are not supported by Vili yet | 2 |
| '#load_directory' is not supported by Vili yet | 2 |
| struct directive #min_field_align is not supported by Vili yet | 2 |
| '[dynamic; 1]matrix[4, 4]f32' is not supported by Vili yet | 2 |
| foreign import path "this_library_does_not_exist" is not supported by Vili yet | 2 |
| a procedure as the constant polymorphic parameter 'f' is not supported by Vili yet | 2 |
| this constant compound literal (with procedure values or union conversions) is not supported by Vili yet | 2 |
| operator '+' on '[2]int' values is not supported by Vili yet | 1 |
| bit_sets with the endian-specific underlying type 'u16le' are not supported by Vili yet | 1 |
| intrinsics.c_va_list is not supported by Vili yet | 1 |
| intrinsics.type_has_field is not supported by Vili yet | 1 |
| 'auto_cast written' is not supported by Vili yet | 1 |
| 'auto_cast w.w' is not supported by Vili yet | 1 |
| operator '==' on 'f16' values is not supported by Vili yet | 1 |
| maps with keys of type 'cstring' are not supported by Vili yet | 1 |
| operator '!=' on 'u128be' values is not supported by Vili yet | 1 |
| operator '~' on '#simd[2]u64' values is not supported by Vili yet | 1 |
| operations on bit_sets of more than 64 bits are not supported by Vili yet (only copies, transmutes and 'for in | 1 |
| intrinsics.alloca is not supported by Vili yet | 1 |
| 'min' of 'f16' is not supported by Vili yet | 1 |
| operator '*' on '[4]f64' values is not supported by Vili yet | 1 |
| intrinsics.type_enum_is_contiguous is not supported by Vili yet | 1 |
| intrinsics.type_merge is not supported by Vili yet | 1 |
| the polymorphic pattern '#simd [$N]$E' is not supported by Vili yet | 1 |
| 'complex' is not supported by Vili yet | 1 |
| '_NS.String.alloc()->initWithBytes' is not supported by Vili yet | 1 |
| attribute 'objc_class' is not supported by Vili yet | 1 |
| foreign variables are not supported by Vili yet | 1 |
| intrinsics.atomic_store is not supported by Vili yet | 1 |
| intrinsics.type_is_specialization_of is not supported by Vili yet | 1 |
| intrinsics.atomic_store_explicit is not supported by Vili yet | 1 |
| '#location' is not supported by Vili yet | 1 |
| operator '==' on 'u128be' values is not supported by Vili yet | 1 |
| attribute 'align' is not supported by Vili yet | 1 |
| 'foo_again->get' is not supported by Vili yet | 1 |
| intrinsics.cpu_relax is not supported by Vili yet | 1 |
| '#row_major' types are not supported by Vili yet | 1 |
| 'matrix[2, 2]int' is not supported by Vili yet | 1 |
| operator '==' on 'i128be' values is not supported by Vili yet | 1 |
| '[dynamic; 8]int' is not supported by Vili yet | 1 |
| element-wise casts between array types are not supported by Vili yet | 1 |
| intrinsics.concatenate is not supported by Vili yet | 1 |
| 'matrix[2, 3]i32' is not supported by Vili yet | 1 |
| switch on this type is not supported by Vili yet | 1 |
| '[dynamic; 4]typeid' is not supported by Vili yet | 1 |
| intrinsics.simd_shuffle is not supported by Vili yet | 1 |
| this constant compound literal (with procedure values or union conversions) is not supported by | 1 |
| a procedure as the constant polymorphic parameter 'f' is not supported by Vili  | 1 |
| a foreign procedure declared in a 'when' of a 'foreign' block and used before that 'when' is decided | 1 |
| intrinsics.procedure_of is not supported by Vili yet | 1 |

## Progress over the runs

| Run | Compiler | Targets | Agree | Wrong (differs, ICE, link, rejects) | Missing diagnostics | Unsupported | Option | n/a |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| 1 | step-5 tree | 344 | 20 | 12 | 0 | 96 | 0 | 216 |
| 2 | step-6 tree, script fixed (flags, quoting) | 372 | 53 | 43 | 5 | 140 | 23 | 108 |
| 3 | after the step-6 fixes | 375 | 66 | 15 | 5 | 155 | 25 | 109 |
| 4 | release candidate | 375 | 68 | 14 | 5 | 155 | 24 | 109 |

Run 1 under-counted: its target list dropped `run.sh` flags, so many issue tests were checked without the options they need. Runs 2–4 use the full list. Run 2 found 3 internal errors, 2 test packages with different results (one a silent miscompilation: `@(disabled)` was ignored), a link failure and 37 wrong rejections. All the internal errors, the different results and the link failure are fixed. Of the 37 rejections, 23 are resolved: some are fixed, and the rest were features Vili does not implement and are now refused with an `[unsupported]` diagnostic (procedures as constant polymorphic parameters, constant compound literals with procedure values, element-wise array casts). See R-71, R-72 and R-74 in `RELEASE-BACKLOG.md`.

Defects fixed in step 6, each with a regression test (R-71):
- `@(disabled=true)` ignored, so disabled procedures ran: a silent miscompilation (`runtime/113`);
- an internal error on a 128-bit index (`core:math/big`);
- `foreign import "system:..."` libraries never passed to the linker (`cli.rs`). They are now linked as upstream does: for imports a used procedure comes from, and for `@(require)` imports;
- a procedure group choosing a member whose `where` clause is false (`runtime/112`);
- endian-integer shifts and `bool` casts, mixed untyped `clamp`, negative `-define` numbers, `typeid_of` to a bound `$T` (`runtime/114`, `cli.rs`);
- `-disable-assert` (`cli.rs`).

Raw results: `m5.5/results/realworld/realworld-run{1,2,3,4}.tsv` (`realworld.tsv` is run 1).

## Addendum: runs 5 and 6 (final hardening pass, 2026-12-16)

The sections above are kept as recorded for run 4. Two more runs were made with the same targets, the same pinned projects and an installed release candidate:

- **Run 5** (`realworld-run5-hardening.tsv`, before the final audit) found **one regression**. `test_issue_distinct_constraint` was `tests-same` in run 4 and had become a wrong rejection. The new check that two different named types never satisfy each other's specialization was too strict: it also refused a `distinct` copy of a record (`Bar :: distinct Foo` for `$T/Foo`). The official compiler accepts that copy by value but not behind a pointer. Fixed to match, with tests `runtime/127_m55h_distinct_constraint`, `reject/m55h_distinct_constraint_pointer` and `reject/m55h_distinct_constraint_other`.
- **Run 6** (`realworld-run6-final.tsv`, release candidate `b5d73ad6…`). The only later source change is the speed of the output-overwrite check (same behaviour). Against run 4, 14 targets changed, all for the better, and none got worse:
  - 7 more upstream tests pass: 4578, 6853, 7598, 7708, const_array_broadcast, decl_order, poly_using_subtype.
  - 2 wrong rejections now stop at an explicit `[unsupported]` diagnostic: 3973_valid (dynamic literals) and equal_proc_dependencies (`complex`).
  - 5 missing diagnostics are now reported, and both compilers reject: 2395, 7421_tagged_duplicate, 7938, global_when_cycle_ambiguous, nesting_limit.

| Run | same | compiles | checks | tests-same | vili-rejects | vili-accepts | vili-unsupported | vili-option | n/a | wrong output, crash or link failure |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 4 | 2 | 11 | 14 | 41 | 14 | 5 | 155 | 24 | 109 | 0 |
| 6 | 2 | 11 | 14 | 48 | 5 | 0 | 157 | 24 | 114 | 0 |

The real projects (ols, karl2d, odin-http, markdown-preview) are unchanged: they still stop at the same named unsupported features. The five remaining wrong rejections are listed in `docs/release/KNOWN-LIMITATIONS.md`.
