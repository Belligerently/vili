# SIMD support in Vili (M7.5)

This is the support matrix for `#simd` vectors and the `simd_*` intrinsics, as of M7.5.
The reference is official Odin `dev-2026-12` (`709b1cf`) at `-o:none`. Every entry marked
supported is compared against that compiler's output by the tests named here; a case
that is not supported is refused with a diagnostic, never compiled approximately.

## Types

| Property | Support |
|---|---|
| Element types | as upstream (`is_type_valid_vector_elem`): integers of 8 to 64 bits, `f16`, `f32`, `f64`, booleans and `rawptr`, of native byte order, including `distinct` types of these. Other element types (endian-specific, 128-bit, enums, pointers) are refused with upstream's message; before M7.5 Vili accepted them (reject tests `m75_simd_elem_*`). |
| Lane counts | powers of two from 1 to 64 (upstream `SIMD_ELEMENT_COUNT_MAX`); others are refused (before M7.5 they were accepted; reject tests `m75_simd_len_*`) |
| `f16` lanes | storage, literals, operators (`+ - * /`, comparisons), lane movement and bit views are supported; the `simd_*` intrinsics that compute on `f16` lanes (arithmetic, min/max, comparisons, reductions, rounding, approximations) are refused with an `[unsupported]` diagnostic (unsupported test `m75_simd_f16_lanes`) |
| Size and alignment | size = lanes × element size; alignment as upstream's `type_align_of` for `#simd` |
| Literals, conversion from a scalar (broadcast), casts between `#simd` types of the same lane count | supported (M7) |
| `swizzle`, `simd_shuffle`, `simd_extract`/`simd_replace` (constant or run-time index) | supported (M7; run-time index masked to the lane count, which is a power of two) |
| `#simd` values in structs, arrays, unions, maps, `any`, `fmt` | supported (vectors are memory aggregates inside Vili) |
| Polymorphic parameters (`$T/#simd[$N]$E`) | supported |

## Intrinsics

All 71 `simd_*` intrinsics in upstream's `checker_builtin_procs.hpp` are implemented. The
other `simd_` names in that file are markers (`simd_begin`, `simd_end`), the
`simd_vector` type constructor, and the x86-only `simd_x86__*` group, which the
`darwin_arm64` target never reaches.

"NEON" means one AArch64 vector instruction per operation on a 16-byte vector held in a
q register (OIR `V128`). "Lanes" means the operation is lowered lane by lane into scalar
OIR, which the native backend compiles to ordinary scalar instructions.

| Group | Intrinsics | Lowering |
|---|---|---|
| Arithmetic | `simd_add`, `simd_sub`, `simd_mul`, `simd_div` | NEON for 16-byte vectors of `i8`–`i64` and `f32`/`f64` lanes, except integer `simd_mul` on 64-bit lanes and integer `simd_div` (AArch64 has neither); lanes otherwise. Integer division by zero lane: as upstream (the trap of the scalar division) |
| Bitwise | `simd_bit_and`, `simd_bit_or`, `simd_bit_xor`, `simd_bit_and_not` | NEON (16-byte vectors); lanes otherwise |
| Unary | `simd_neg` | NEON (16-byte); lanes otherwise |
| | `simd_abs` | lanes |
| Min/max | `simd_min`, `simd_max` | NEON for float lanes and integer lanes up to 32 bits; lanes for 64-bit integer lanes |
| | `simd_clamp` | lanes |
| Comparisons | `simd_lanes_eq`, `_ne`, `_lt`, `_le`, `_gt`, `_ge` | NEON (16-byte); lanes otherwise |
| Select | `simd_select` | NEON when the condition lanes are integers of the value lanes' size; lanes otherwise |
| Shifts | `simd_shl`, `simd_shr`, `simd_shl_masked`, `simd_shr_masked` | NEON `ushl`/`sshl` for 16-byte integer vectors whose amount lanes have the value lanes' width, with the amount masked (masked forms) or the out-of-range lanes cleared or sign-filled around it (unmasked forms: 0 for an amount of the lane width or more, the sign fill for a signed `simd_shr`, as upstream); lanes otherwise |
| Saturating | `simd_saturating_add`, `simd_saturating_sub` | NEON `sqadd`/`uqadd`/`sqsub`/`uqsub` (16-byte vectors, all integer lane widths); lanes otherwise |
| Pairwise | `simd_pairwise_add`, `simd_pairwise_sub` | lanes |
| Reductions | `simd_reduce_min`, `_max`, `_and`, `_or`, `_xor`, `_any`, `_all`, `simd_reduce_add_bisect`, `_mul_bisect`, `_add_ordered`, `_mul_ordered`, `_add_pairs`, `_mul_pairs` | lanes, in upstream's association order for each form (the float results depend on it) |
| Lane movement | `simd_lanes_reverse`, `simd_lanes_rotate_left`/`_right`, `simd_lanes_shift_left`/`_right`, `simd_interleave`, `simd_deinterleave`, `simd_odd_even`, `simd_runtime_swizzle`, `simd_indices` | lanes (constant permutations are copies) |
| Bits | `simd_extract_lsbs`, `simd_extract_msbs`, `simd_to_bits`, `simd_to_bits_signed`, `simd_sums_of_n` | lanes |
| Rounding | `simd_ceil`, `simd_floor`, `simd_trunc`, `simd_nearest` | lanes, each one AArch64 `frint*` instruction |
| Approximations | `simd_approx_recip`, `simd_approx_recip_sqrt` | lanes, matching upstream's arm64 lowering: `1 / x`; for `f32`, `1 / sqrt(x)`; for `f64`, upstream's magic-constant estimate and one Newton step with `fma` |
| Memory | `simd_gather`, `simd_scatter`, `simd_masked_load`, `simd_masked_store`, `simd_masked_expand_load`, `simd_masked_compress_store` | lanes; masked-off lanes are not accessed |
| General intrinsics on vectors | `fused_mul_add`, `sqrt` (and on `f32`/`f64` scalars) | lanes: the C library's correctly rounded `fma`/`fmaf` (upstream uses `llvm.fma`, so the results are the same) and `fsqrt`; added late in M7.5 for `core:simd` (runtime/236) |

Diagnostics follow upstream's wording and positions (reject tests `m75_simd_*`):
constant-only arguments (`simd_lanes_rotate_*` amounts), lane-count and element-type
mismatches, integer-only and float-only intrinsics, negative or too-large constant shift
amounts.

### Target intrinsics (`core:simd/arm`, `core:hash`)

Foreign procedures bound to AArch64 LLVM intrinsic names are expanded inline:
`llvm.aarch64.crc32*` / `crc32c*`, `neon.pmull64`, `neon.{u,s}dot`, `neon.{u,s}addlp`, and
the `llvm.aarch64.crypto.*` SHA-1, SHA-256, SHA-512 and AES instructions. These are
expanded as scalar code that computes the instruction's defined result; they are not
emitted as the hardware instructions. Other `llvm.*` names are refused with an
`[unsupported]` diagnostic when a program reaches them. Tests: runtime/214, runtime/215.

## C ABI (`"c"` procedures)

Following AAPCS64 and upstream's `lbAbiArm64` (checked against Apple Clang with
`tests/odin/abi/abi_simd.{odin,c}`):

- 8- and 16-byte vectors are passed and returned in SIMD registers (`d`/`q`).
- Homogeneous short-vector aggregates (structs or arrays of one to four identical 8- or
  16-byte vectors, without padding) use consecutive SIMD registers; when the registers run
  out, the whole aggregate goes on the stack and later vector arguments do not back-fill.
- Larger vectors (for example 32 bytes) and aggregates of five or more vectors are passed
  by address.
- A 4-byte vector is passed in a general register, as Clang does.
- Callbacks from C into Odin `"c"` procedures with vector parameters and results.

The fixture covers both directions, mixed scalar and vector arguments, register exhaustion,
and a non-homogeneous aggregate. Vectors with lanes of different types are not treated as
homogeneous with each other (upstream compares LLVM vector types; Vili compares `#simd`
types, which is the same partition for the types Odin can write).

## Native backend

- `V128` values live in q registers (v8–v15 are callee-saved only in their low 64 bits on
  Darwin arm64, so vectors live across calls are spilled to 16-byte-aligned stack slots).
- Spills and reloads use `str q`/`ldr q` with 16-byte-aligned frame slots.
- A 16-byte vector is still a memory value between operations (the `-o:none` model):
  each NEON operation loads its operands with `ldr q` and stores its result with `str q`.
  Broadcasts (`dup`), literals of scalar elements (`ins` into a register) and copies
  (`ldr q`/`str q`) of 16-byte vectors are whole-register operations, so a vector is never
  read back with one 16-byte load from narrower stores (a store-forwarding stall, which
  made early M7.5 builds up to 2.6x slower on the clamp benchmark).
- Vectors of other sizes are memory aggregates and are copied with ordinary loads and
  stores.

## Not supported, or not done in M7.5

- NEON instructions for the operations marked "lanes" above. They are correct but slower
  than a vector instruction where one exists (for example `abs`, pairwise operations,
  reductions, rounding). See the SIMD benchmarks in the M7.5 report for the measured cost.
- `simd_*` intrinsics that compute on `f16` lanes (above).
- `simd_*` intrinsics as constant expressions beyond what M7 folds.
- The x86 `simd_x86__*` intrinsics (not reachable on the only supported target).
- `matrix` types (out of scope).

## Performance

`m7.5/bench/simd/run.sh` times five kernels over 16-byte vectors, plus one run of all five.
All builds of each kernel print the same checksums. The final run used the release
candidate on 2026-12-20, on AC power (`m7.5/results/bench/simd/`; an earlier development
run is kept in `m7.5/results/simd-bench/`). Medians of 10 runs, in ms:

| Kernel | Vili | official `-o:none` | official `-o:speed` | Clang `-O0` | Clang `-O2` | Vili / `-o:none` |
|---|--:|--:|--:|--:|--:|--:|
| saxpy (`f32x4` multiply and add) | 31.6 | 111.4 | 10.3 | 28.0 | 7.9 | 0.28 |
| dot (`f32x4`, `simd_reduce_add_ordered`) | 112.5 | 114.8 | 19.2 | 75.6 | 24.8 | 0.98 |
| clamp and select (`i32x4` min, max, compare, select) | 35.7 | 52.3 | 8.0 | 43.2 | 9.8 | 0.68 |
| saturating add (`u16x8`) | 11.6 | 14.2 | 4.9 | 11.5 | 4.9 | 0.82 |
| shift right by vector, `simd_reduce_xor` (`i32x4`) | 113.0 | 76.4 | 13.4 | 75.3 | 13.3 | **1.48** |

Vili's code is faster than official `-o:none` on four kernels and slower on the fifth.
There the shift is a short NEON sequence (mask the amount, compare it with the lane
width, negate for a right shift, `ushl`/`sshl`, clear the lanes shifted out). The
reduction is a lane loop, and every operation loads and stores its vector, as at `-o:none`. Optimized builds
are 3–9× faster than Vili, which has no optimizer. These are five small kernels, not a
general measure of SIMD performance.

## Tests

- runtime/226 (NEON shifts and saturating arithmetic, every lane width, amounts in and out
  of range), 227 (16-byte literals built in registers), runtime/180 (casts), 188 (run-time lane index), 212 (V128 paths), 213 (every intrinsic,
  hashed against official over several element types and lane counts), 214–216.
- abi/abi_simd (C ABI against Apple Clang).
- reject `m75_simd_*` (diagnostics).
