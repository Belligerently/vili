# Provenance and licensing record

This file records every piece of this repository that derives from someone else's work, and the license that governs it. It is kept up to date with each change. The project's own license is still undecided (decision D5); nothing is released.

## 1. Upstream Odin (zlib license)

Reference: `odin-lang/Odin`, tag `dev-2026-12`, commit `709b1cf510c95f4890976aae2f57e06e2efde230`, checked out read-only in `third_party/odin` (not part of our sources). License: zlib (`third_party/odin/LICENSE`, copyright Ginger Bill). zlib permits use, modification and redistribution provided the origin is not misrepresented and altered versions are marked as such.

**No upstream source code has been copied into this repository.** Vili is written in Rust from scratch. The following behaviours were studied in the upstream C++ source and reimplemented so that Vili behaves identically. They are recorded here because they are derived behaviour, and each is also cited in a comment at the implementation site.

| Our code | Upstream source studied | What was mirrored |
|---|---|---|
| `crates/vili/src/lexer.rs` | `src/tokenizer.cpp` (`semicolon_check`, number and escape scanning) | Automatic semicolon insertion rules; literal syntax; which escapes are valid in rune literals |
| `crates/vili/src/parser.rs` | `src/parser.cpp` (`token_precedence`, `parse_binary_expr`, `expr_level`, `expect_semicolon`) | Operator precedence table; newlines ignored inside parentheses; position at which "Expected ';'" is reported |
| `crates/vili/src/check/` (split from `check.rs` in M3A, functions unchanged) | `src/check_expr.cpp`, `src/check_stmt.cpp`, `src/check_decl.cpp`, `src/checker.cpp` | Untyped-constant typing rules; where each diagnostic is reported; the English wording of diagnostics (short message strings such as "Cannot convert numeric value …", reproduced for compatibility) |
| `crates/vili/src/bignum.rs`, `types/mod.rs` | `src/exact_value.cpp`, `src/big_int.cpp` | The *semantics* of exact constants (big integers, rationals rounded once). The arithmetic itself is our own (no libtommath code) |
| `crates/vili/src/types/table.rs` (M3A) | `src/types.cpp` (`are_types_identical_internal`) | Which types are identical: structural identity for pointer, array, slice, struct/union/enum literals and procedure signatures; nominal identity for declared types |
| `crates/vili/src/types/layout.rs` (M3A) | `src/types.cpp` (`type_size_of_internal`, `type_align_of_internal`, `type_set_offsets_of`, `union_tag_size`) | darwin_arm64 size, alignment and field-offset rules, including `#packed`, `#raw_union`, `#align`, `#min_field_align`/`#max_field_align` and union tags. The algorithm is reimplemented, not copied |
| `crates/vili/src/lower.rs` `range_loop` | `src/llvm_backend_stmt.cpp` `lb_build_range_interval` | Block structure and evaluation order of `for i in a..<b` / `a..=b` |
| `crates/vili/src/lower.rs` `arith` (`%%`) | `src/llvm_backend_expr.cpp` `lb_emit_signed_floor_mod` | Signed floored-modulo sequence |
| `crates/vili/src/types/layout.rs` `maybe_pointer_union` (M3B) | `src/types.cpp` (`is_type_union_maybe_pointer`, `is_type_internally_pointer_like`) | A union with one pointer-like variant (pointer, `rawptr`, multi-pointer, `cstring`, procedure) has no tag; nil is the empty state |
| `crates/vili/src/check/typeres.rs` bit_set rules (M3B) | `src/check_type.cpp` (`check_bit_set_type`) | Range and enum element bounds, the 128-bit limit and its message, the underlying-type rules (lower bound forced to 0, no negative bound, bits of the underlying type) |
| `crates/vili/src/check/typeres.rs` `const_count`, `record_align`, struct directives (M3B) | `src/check_type.cpp` (`check_array_count`, `check_custom_align`, `ST_ALIGN`) | Array counts limited to one 60-bit big-integer digit; negative-count and power-of-two messages; `#align` refused with `#packed` before its value is checked |
| `crates/vili/src/check/call.rs` `resolve_group` (M3B) | `src/check_expr.cpp` (`check_call_arguments_proc_group`, `check_distance_between_types`), simplified | Every argument must be assignable to the candidate's parameter; exact type matches score higher than conversions of untyped constants; the "no match" and ambiguity diagnostics. Upstream's full scoring (variadics, defaults, polymorphic candidates) is not implemented |
| `crates/vili/src/check/stmt.rs` `defer_named_result_assign` (M3B) | `src/check_stmt.cpp` (defer checks) | `defer r = x` with `r` a named result (also as the only statement of a block) is rejected, as upstream: the deferred store cannot change the returned value |
| `crates/vili/src/abi.rs` (M3B) | `src/llvm_abi.cpp` (darwin arm64: `lbAbiArm64`, `is_homogenous_aggregate`, the Odin calling convention in `lb_get_abi_info`) | The Odin convention (aggregates over 16 bytes passed indirectly with no copy, results after the first through out-pointers or registers per upstream, the `context` pointer last) and where it differs from C. The C rules themselves come from the AAPCS64 and Apple's arm64 document, checked against clang output (`m3/abi-probes/`) |
| `crates/vili/src/lib.rs` `read_source` (M3B package directories) | `src/build_settings.cpp` (`is_excluded_target_filename`) | `.`-prefixed files are ignored; files with an OS or architecture suffix are recognized (Vili refuses them instead of selecting) |
| `crates/vili/src/check/decl.rs` `foreign import` scope (M3B) | `src/checker.cpp` (file scopes) | `foreign import` names are file-scoped within a package |
| `crates/oir/src/interp.rs`, `crates/codegen_cranelift/src/lib.rs` | Observed behaviour of the official `-o:none` executables (not source) | Shift, division and float→int conversion results; these were established by running probe programs, see `docs/M1-SUBSET.md` |

If any of these files is ever distributed, the zlib notice of upstream Odin should accompany it and the files should be described as an independent reimplementation that is *not* the official Odin compiler. The project is named Vili (decision D6, 2026-12-14); before that, the compiler was called `odinc`.

The pinned official compiler binary (`third_party/odin-release/…`) is used only as a test oracle and benchmark subject. It is never linked into or shipped with our code.

## 2. Rust dependencies

All dependencies come from crates.io, pinned in `Cargo.lock`. None is copied into the tree. Output of `cargo metadata` for the default build (normal dependencies only):

| Crate | Version | License |
|---|---|---|
| `allocator-api2` | 0.2.22 | MIT OR Apache-2.0 |
| `anyhow` | 1.0.105 | MIT OR Apache-2.0 |
| `arbitrary` | 1.5.0 | MIT OR Apache-2.0 |
| `bumpalo` | 3.20.4 | MIT OR Apache-2.0 |
| `cfg-if` | 1.0.5 | MIT OR Apache-2.0 |
| `cranelift-assembler-x64` | 0.138.1 | Apache-2.0 WITH LLVM-exception |
| `cranelift-bforest` | 0.138.1 | Apache-2.0 WITH LLVM-exception |
| `cranelift-bitset` | 0.138.1 | Apache-2.0 WITH LLVM-exception |
| `cranelift-codegen` | 0.138.1 | Apache-2.0 WITH LLVM-exception |
| `cranelift-codegen-shared` | 0.138.1 | Apache-2.0 WITH LLVM-exception |
| `cranelift-control` | 0.138.1 | Apache-2.0 WITH LLVM-exception |
| `cranelift-entity` | 0.138.1 | Apache-2.0 WITH LLVM-exception |
| `cranelift-frontend` | 0.138.1 | Apache-2.0 WITH LLVM-exception |
| `cranelift-module` | 0.138.1 | Apache-2.0 WITH LLVM-exception |
| `cranelift-object` | 0.138.1 | Apache-2.0 WITH LLVM-exception |
| `crc32fast` | 1.5.6 | MIT OR Apache-2.0 |
| `equivalent` | 1.0.3 | Apache-2.0 OR MIT |
| `fnv` | 1.0.7 | Apache-2.0 / MIT |
| `foldhash` | 0.2.0 | Zlib |
| `gimli` | 0.33.0 | MIT OR Apache-2.0 |
| `hashbrown` | 0.16.1 | MIT OR Apache-2.0 |
| `hashbrown` | 0.17.2 | MIT OR Apache-2.0 |
| `indexmap` | 2.15.0 | Apache-2.0 OR MIT |
| `libm` | 0.2.16 | MIT |
| `log` | 0.4.35 | MIT OR Apache-2.0 |
| `memchr` | 2.8.4 | Unlicense OR MIT |
| `object` | 0.40.0 | Apache-2.0 OR MIT |
| `proc-macro2` | 1.0.107 | MIT OR Apache-2.0 |
| `quote` | 1.0.47 | MIT OR Apache-2.0 |
| `regalloc2` | 0.15.4 | Apache-2.0 WITH LLVM-exception |
| `rustc-hash` | 2.1.4 | Apache-2.0 OR MIT |
| `serde` | 1.0.230 | MIT OR Apache-2.0 |
| `serde_core` | 1.0.230 | MIT OR Apache-2.0 |
| `serde_derive` | 1.0.230 | MIT OR Apache-2.0 |
| `smallvec` | 1.16.6 | MIT OR Apache-2.0 |
| `stable_deref_trait` | 1.2.1 | MIT OR Apache-2.0 |
| `syn` | 3.0.10 | MIT OR Apache-2.0 |
| `target-lexicon` | 0.13.6 | Apache-2.0 WITH LLVM-exception |
| `unicode-ident` | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| `wasmtime-internal-core` | 51.0.1 | Apache-2.0 WITH LLVM-exception |

Build-time only (Cranelift's build scripts; they run during compilation and are not linked into Vili): `cranelift-assembler-x64-meta`, `cranelift-codegen-meta`, `cranelift-isle` and `cranelift-srcgen` 0.138.1 (Apache-2.0 WITH LLVM-exception), and `heck` 0.5.0 (MIT OR Apache-2.0). None of them is in the native-only build.

Every one of the 40 enters through the Cranelift crates. `oir`, `vili` (without its `cranelift` feature) and `difftest` depend only on `std` and on each other. `regalloc2` arrives through `cranelift-codegen`; per the project plan it is not a dependency of any future default backend.

- **Cranelift** is temporary (decision D2a): only `crates/codegen_cranelift` depends on it, and `cargo build -p vili --no-default-features` builds Vili without it.
- **`object` 0.40.0** (Apache-2.0 OR MIT) is also a direct dependency of the native backend (`crates/codegen_native`, M2), with default features off and only `write_core`, `macho` and `std` enabled.
  - It serializes the Mach-O container: load commands, symbol and string tables, relocation records.
  - It generates no machine code.
  - It brings in `crc32fast`, `hashbrown` 0.17, `indexmap`, `memchr`, `foldhash`, `equivalent` and `cfg-if`, all listed above, all permissive.
  - A native-only Vili (`--no-default-features --features native`) depends on exactly these crates plus `oir`. `cargo tree` shows no `cranelift-*`, `regalloc2`, `gimli`, `wasmtime-*` or LLVM crate.

### Native backend (M2) — sources of knowledge

`crates/codegen_native` is original code. No code was copied or generated from another project.

| Part | Knowledge source | Kind |
|---|---|---|
| A64 instruction encodings (`enc.rs`) | Arm Architecture Reference Manual for A-profile (encoding diagrams, `DecodeBitMasks` and `VFPExpandImm` pseudocode) | Published specification; our own implementation. The test-only `DecodeBitMasks` is a second, independent implementation of the same pseudocode. |
| Apple arm64 calling convention (`func.rs`) | Apple, "Writing ARM64 code for Apple platforms"; the AAPCS64 | Published documentation, confirmed by compiling probe C files with clang and reading the output |
| Compact unwind encoding (`func.rs`, `macho.rs`) | The macOS SDK header `mach-o/compact_unwind_encoding.h` | Interface constants (numeric values) only; no code |
| Mach-O relocation types and section flags | The `object` crate's `macho` constants (from Apple's `mach-o/*.h`) | Interface constants |
| Design: single-pass selection with per-block allocation | Published research: TPDE (arXiv 2505.22610), V8 Liftoff | Ideas only; no code was read from these projects for the implementation |

**Test-only external tools** (never linked and never on the production path):
- llvm-mc and llvm-objdump (Homebrew `llvm@22`, M0 install);
- Apple clang and its integrated assembler, `otool` and `size`;
- the system libunwind (`difftest unwind`).
- No dependency uses a copyleft license. No C library is compiled; the only native code linked is the system libc (via `std` and `crates/vili/src/sys.rs`).

## 3. Test corpus

Every program under `tests/odin/` (including the M3B `package/` directories) and every C file under `tests/odin/abi/` was written for this project, as were the C helpers and assembly drivers embedded in `crates/difftest` (`abigen.rs`, `oirgen.rs`, `unwind.rs`) and the M3B generators (`layoutgen.rs`, `semgen.rs`, the aggregate part of `abigen.rs`, the memory part of `oirgen.rs`) and the M2 benchmark workloads in `m2/bench/bench.py`. None was copied from upstream `tests/`, `examples/` or `core/`. Expected outputs are never stored: the harness obtains them by running the official compiler.

## 4. Tools used but not distributed

Apple clang / ld (linking, compiling ABI test objects), lldb, dsymutil, hyperfine, Python 3 standard library. These are invoked as external programs only.
