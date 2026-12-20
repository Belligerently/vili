# Calling conventions on darwin arm64 (M3B-H)

Vili lowers every source-level signature in one place, `crates/vili/src/abi.rs`. The
result is a scalar OIR `Sig` plus a description of how each parameter and result maps onto
it. The interpreter, the native backend (both modes) and the Cranelift backend only ever
see that scalar signature, so they cannot disagree about where an aggregate goes.

There are two conventions:
- `Mode::C` is for `proc "c"` procedures, both foreign and `@(export)`. Its reference is
  clang on this machine (Apple clang 21, SDK 27.2).
- `Mode::Odin` is for ordinary Odin procedures. Its reference is the official compiler
  dev-2026-12 (`709b1cf`).

## Shared rules (AAPCS64 with Apple's changes)

| Value | Passed as | When registers run out |
|---|---|---|
| Integer, pointer, bool, enum, bit_set (by size) | next of x0–x7. In the C convention, 8- and 16-bit integers (not bit_sets) are extended by the caller (Apple; `scalar_param` in `crates/vili/src/abi.rs`); the Odin convention does not extend them. | stack, at natural size and alignment (Apple packs stack arguments) |
| f32 / f64 | next of v0–v7 | stack, natural size and alignment |
| HFA: 1–4 members of one float type, arrays and nested records included, no padding | consecutive v registers, one per member | **all** on the stack; the remaining v registers are skipped (C.11: NSRN = 8) |
| Other aggregate of at most 16 bytes | one or two consecutive x registers | **all** on the stack; the remaining x registers are skipped (C.13: NGRN = 8) |
| Aggregate of alignment 16 and 9–16 bytes | two consecutive x registers, **without** AAPCS64's even-register rounding (C.9) | on the stack at a 16-byte-aligned offset |
| Larger aggregate | address in the next x register / stack slot | |
| Result of at most 16 bytes | x0/x1, or v0–v3 for an HFA | |
| Larger result | caller-provided buffer whose address is in x8 | |
| Zero-sized value | nothing | |

In OIR, "all on the stack" is expressed with *filler* parameters. These consume the
remaining registers of the class, so the backends' plain scalar assignment puts the parts
on the stack. Fillers carry no value: callers pass zero and callees ignore them.

### Evidence for the alignment-16 rule

The probe is `m3/abi-probes/a16.c`, with its LLVM IR (`a16-O1.ll`) and assembly
(`a16-O1.s`). Clang lowers `struct __attribute__((aligned(16))) {int64_t a, b;}` to an
`i128`.
- `f1(int32_t, A16)` passes the struct in x1, x2.
- With seven `int64_t` arguments before it (`f2`), the struct goes entirely on the stack at
  `[sp]`. It is not split.
- With eight `int64_t` and an `int32_t` before it (`f3`), the `int32_t` is at `[sp]` and the
  struct at `[sp+16]`.
- `__int128` behaves the same way (`f4`, `f5`).

The official compiler's `lbAbiArm64::compute_arg_types` (`llvm_abi.cpp`) also casts a
non-HFA aggregate of 9–16 bytes with `aggregate_align_of == 16` to `i128`, so both
conventions follow this rule.

M3B's first implementation applied AAPCS64 rule C.9 (an even-numbered register pair).
That is wrong on Darwin. The corpus test `tests/odin/abi/abi_aggregates.odin` found it:
`c_a16(i32, A16)` gave "3 7" instead of "13 17". The test also has a stack case,
`c_a16_stack`.

## Where the two conventions differ

| | `Mode::C` (clang) | `Mode::Odin` (official compiler) |
|---|---|---|
| Aggregate of at most 8 bytes on the stack | one 64-bit part: 8 stack bytes | an integer of the aggregate's size (`iN`): a 1–4-byte aggregate takes 1, 2 or 4 stack bytes |
| Large aggregate argument | address of a **caller-made copy** (the callee may modify it) | address of the original, no copy: Odin parameters are immutable (`check_stmt` rejects assignment and `&param`) |
| `context` | none | `ptr` appended as the last parameter |
| Several results | — | one tuple: in registers if the tuple would be (at most 16 bytes, or an HFA), otherwise all but the last through trailing out-pointers and the last as the result |
| Variadic arguments (`#c_vararg`) | default promotions: f32 → f64, integers and bools narrower than 32 bits → i32. The variadic part goes on the stack, 8 bytes each (Apple) | — |

In registers, the two conventions agree.

The Odin-convention evidence is `m3/abi-probes/cc_probe.odin` with
`cc_probe-signatures.txt`: the `define` lines of the official compiler's LLVM IR for each
probe shape. Examples:
- `two :: proc(i64) -> (int, int)` is `[2 x i64] @two(i64, ptr %__.context_ptr)`;
- `multi_agg` returns two large aggregates through two `ptr noalias` out-pointers before
  the context;
- `ret3`/`retbig` use `sret`.

### Not supported yet (refused, never miscompiled)

*Updated in M5.5.* Earlier versions of this list named 128-bit integers, procedure values and
types, `any`/maps/dynamic arrays as parameters and variadic Odin procedures. All of these have
been supported since M4/M5. Still refused as unsupported:
- `#simd` parameters and results of `"c"` procedures;
- some `#c_vararg` argument forms: parameters of type `..T` with a non-`any` `T`, a call with
  several results passed as variadic arguments, and string literals passed as Odin strings;
- calling conventions other than `"odin"`, `"contextless"`, `"c"`/`"cdecl"`/`"system"` and the
  libm-mapped `"none"` intrinsics.

## Known deviations of the official compiler from the C ABI

These are recorded here rather than worked around. Where the official compiler is wrong,
Vili follows clang.

1. **A narrow unsigned result from an exported `proc "c"` is not zero-extended.**
   - The official compiler returns a `u8`/`u16` constant with its top bit set without
     extending it: `mov w0, #-1` for 255. Apple's convention requires the callee to
     extend narrow results, and clang callers rely on that.
   - Found by `difftest abi` in M2 (docs/M2-PROGRESS.md). The matrix still tracks it as
     `KNOWN_OFFICIAL_DEVIATION`: those checks are allowed to fail for the official build
     only.

2. **Small aggregates on the stack in `proc "c"` calls** (new in M3B).
   - The official compiler lowers a non-HFA aggregate of at most 8 bytes in a C signature
     to an integer of its size (`i8`, `i16`, `i32`, `iN`). Clang uses `i64`.
   - In registers the two agree. Once such an aggregate goes on the stack, the official
     compiler gives it 1–4 bytes at its natural alignment instead of an 8-byte slot. That
     moves it and every later stack argument, in both directions (Odin calling C, C calling
     an exported Odin procedure).
   - Evidence: `m3/abi-probes/small-agg-stack/` (`RESULT.md`, `official-probe.ll`,
     `probe_c.ll`, `probe_c.s`). For `take(8 × i64, i8, struct{i8}, i8, struct{u8, i16})`,
     clang puts the four stack arguments at offsets 0, 8, 16 and 24; the official compiler
     puts them at 0, 1, 2 and 4.
   - Found by `difftest abi` in M3B. The matrix simulates the argument assignment and
     tolerates the affected checks for the official build only (`Prog::stack_suspects`).
     Every Vili backend must pass every check.
   - Vili's `Mode::C` follows clang. `Mode::Odin` keeps the official placement, because
     there the official compiler defines the convention.

No other deviation was found in the 400-program M3B matrix (`m3/results/abi-400-77.txt`).

## Tests

- `tests/odin/abi/abi_aggregates.odin` with `abi_aggregates.c`. It covers:
  - aggregates of 1, 3, 8, 12, 16, 24 and 40 bytes;
  - HFAs of 2, 3 and 4 members;
  - mixed and odd-sized aggregates;
  - `#align(16)` in registers and on the stack;
  - register exhaustion for integers and HFAs;
  - a C callee modifying its indirect copy;
  - C calling exported Odin procedures with aggregates.

  It is compared with the official compiler on every backend.
- `difftest abi N SEED`. Randomized C <-> Odin programs whose values are literals embedded
  on both sides. Since M3B it includes:
  - random structs, with C's `sizeof`/`_Alignof`/`offsetof` checked against Odin's
    `size_of`/`align_of`/`offset_of`;
  - aggregates passed among scalars in both directions, and returned;
  - C callees overwriting their aggregate parameters, after which the Odin caller checks
    its values;
  - C compiled at -O0, -O1, -O2 or -Os.
- `difftest layout N SEED`. Odin-convention aggregate parameters, single and multiple
  results, official compiler vs every backend and the interpreter.
- `crates/vili/src/abi.rs` unit tests for the classification rules.
