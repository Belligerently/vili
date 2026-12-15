# F1: narrow integer results of `proc "c"` are not extended (darwin arm64)

**Status:** prepared for review; **not submitted upstream** (an outward-facing action that
needs approval). Found by Vili's `difftest abi` in M2; this standalone reproducer was made
in M4.

## Draft issue text

**Title:** darwin/arm64: `proc "c"` returning u8/u16/i8/i16 does not zero/sign-extend the
result, so C callers read wrong values.

**Context:**

- Odin `dev-2026-12` (commit `709b1cf`), official macOS arm64 release.
- macOS 27.2.1 on Apple M2, Apple clang 21.0.0.

**Reproduce:**

    clang -O2 -c -arch arm64 repro_c.c -o repro_c.o
    odin build repro.odin -file -o:none -out:out/repro && ./out/repro

or run `ODIN=/path/to/odin ./run.sh`.

**Expected** (Apple's arm64 C convention; what clang-compiled callees do):

    add_u8(200, 100)     = 44 (expected 44)
    add_u16(60000, 10000) = 4464 (expected 4464)
    neg_i8(-128)          = -128 (expected -128)

**Actual:**

    add_u8(200, 100)     = 300 (expected 44)
    add_u16(60000, 10000) = 70000 (expected 4464)
    neg_i8(-128)          = 128 (expected -128)

(`observed-official-dev-2026-12.txt`.)

**Cause:** Apple's arm64 ABI requires a function returning an integer narrower than 32 bits
to zero- or sign-extend it to 32 bits. Clang marks such results `zeroext`/`signext`, and its
callers rely on it: `repro_c.c` at `-O2` uses `w0` directly.

The official compiler emits

    define dllexport i8 @add_u8(i8 zeroext %0, i8 zeroext %1)

clang emits

    define noundef zeroext i8 @add_u8(i8 noundef zeroext %0, i8 noundef zeroext %1)

The parameters carry the attribute, but the result does not, so LLVM does not truncate the
computed value. `add_u8` returns `w0 = 300`, the full 32-bit sum.

In `src/llvm_abi.cpp`, `lbAbiArm64::compute_return_type` lowers a register-class result with
`non_struct(c, return_type, nullptr)`. With no source type, `non_struct` adds no extension
attribute; arguments pass their source type and get one. Passing the result's source type
(`return_source` in `abi_info`) for darwin would match clang.

The defect is specific to the C-facing conventions. Results in the Odin convention are
consumed only by Odin code, which extends at the use.

## Files

- `repro.odin`: three exported `proc "c"` procedures, and `main`, which calls the C checks.
- `repro_c.c`: the C caller, compiled with `-O2`.
- `run.sh`: builds and runs with `$ODIN`, then prints the procedures' LLVM IR signatures.
- `observed-official-dev-2026-12.txt`: output with the official compiler.
- `observed-vili.txt`: output with Vili (`vili build repro.odin`), which extends narrow
  results as clang does.
