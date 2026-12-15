# F2: small aggregates passed on the stack to `proc "c"` use packed offsets (darwin arm64)

**Status:** prepared for review; **not submitted upstream** (an outward-facing action that
needs approval). Found by Vili's `difftest abi` in M3B (evidence:
`m3/abi-probes/small-agg-stack/`); this runnable reproducer was made in M4.

## Draft issue text

**Title:** darwin/arm64: small structs passed on the stack to a `proc "c"` are not in
8-byte slots, so the C callee reads wrong arguments.

**Context:**

- Odin `dev-2026-12` (commit `709b1cf`), official macOS arm64 release.
- macOS 27.2.1 on Apple M2, Apple clang 21.0.0.

**Reproduce:**

    clang -O2 -c -arch arm64 repro_c.c -o repro_c.o
    odin build repro.odin -file -o:none -out:out/repro && ./out/repro

or run `ODIN=/path/to/odin ./run.sh`.

**Expected** (what a clang-compiled caller passes):

    p=8 s.a=9 q=10 t.a=11 t.b=12

**Actual:**

    p=8 s.a=-4 q=11 t.a=0 t.b=0

(`observed-official-dev-2026-12.txt`.) `s.a` changes between runs (−4, −84, ...): the callee
reads stack slots that the caller never wrote.

**Cause:** eight `i64` arguments fill x0–x7, so the remaining arguments go on the stack. The
official compiler lowers the small non-HFA structs `S1` (1 byte) and `S4` (4 bytes) to
integers of their own size:

    declare void @take(i64, ..., i64, i8 signext, i8, i8 signext, i32)

clang passes every aggregate of 16 bytes or less as `i64` (or `[2 x i64]`):

    define void @take(i64 noundef %0, ..., i8 noundef signext %8, i64 %9, i8 noundef signext %10, i64 %11)

On the stack, Apple arm64 packs only scalar arguments narrower than 8 bytes to their natural
alignment. Composite arguments take 8-byte slots (AAPCS64 C.16, with Apple's packing applying
to non-composite arguments only). So clang's callee reads `p`, `s`, `q`, `t` at offsets
0/8/16/24, while the official caller stores them at 0/1/2/4. In registers both lowerings
agree, so the defect appears only after the eighth integer-class argument.

In `src/llvm_abi.cpp`, `lbAbiArm64::compute_arg_types` lowers a non-HFA aggregate of 8 bytes
or less to `iN` with N = its size in bits. That is fine for the Odin convention but not for
C. Lowering such aggregates as `i64` (and 9–16 bytes as `[2 x i64]`, as now) for the
C-facing conventions would match clang.

## Files

- `repro.odin`: calls the C function `take` with eight `i64` arguments followed by
  `i8, S1, i8, S4`.
- `repro_c.c`: `take`, compiled by clang `-O2`, prints what it receives.
- `run.sh`: builds and runs with `$ODIN`, then prints both declarations of `take`.
- `observed-official-dev-2026-12.txt`: output with the official compiler.
- `observed-vili.txt`: output with Vili (`vili build repro.odin`), which follows clang's
  lowering for `proc "c"`.
