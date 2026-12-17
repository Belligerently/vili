# Native backend (`crates/codegen_native`)

This is the original AArch64 code generator built in M2.

> **Status (M5.5).** Gate B chose this backend; it has been Vili's default since the M3 review and is the only backend in the release binary. Since M2 it has grown to handle aggregates, the full Odin and C calling conventions, thread-local storage and the unmodified `base:runtime` (M3–M5). The text below is the M2 design record; its scope notes describe M2 and are kept as written.

- **Input:** verified OIR (`oir::verify::Verified`).
- **Output:** a Mach-O relocatable object for `arm64-apple-macos11`.
- **What is ours:** instruction selection, register assignment, encoding, frames, ABI, branch fixups, relocations and compact unwind.
- **What is not ours:**
  - The `object` crate (0.40.0) serializes the Mach-O file format: load commands, symbol and string tables, relocation entries.
  - Apple's `ld`, reached through `clang`, links.
- **What is not used:** LLVM, Cranelift, regalloc2 and external assemblers play no part in producing code. llvm-mc, clang, otool and libunwind appear only in tests.

| File | Lines | Contents |
|---|---|---|
| `src/enc.rs` | ~880 | A64 instruction encoder, with operand validation and unit tests |
| `src/func.rs` | ~1570 | Per-function code generation: pre-pass, selection, register assignment, frame and fixups |
| `src/macho.rs` | ~145 | Object layout: sections, symbols, relocations, `__compact_unwind` |
| `src/lib.rs` | ~50 | `compile`, `compile_with_stats`, `Mode` |
| `tests/object.rs` | ~90 | Determinism and object-format checks that need no external tools |

The crate has `#![forbid(unsafe_code)]`: it contains no `unsafe` at all.

## 1. Pipeline

```
Verified OIR ──► for each function, in module order:
                   function pre-pass  (calls, outgoing-argument area, loop depth, local weights)
                   local homes        (registers for the hottest locals, slots for the rest)
                   for each block:
                     block pre-pass   (use counts, last uses, crossing calls, hints,
                                       coalescing and aliasing candidates, compare+branch fusion)
                     one forward pass: select + assign registers + encode 32-bit words
                   frame              (callee-saved pairs, frame size, prologue/epilogue)
                   branch fixups      (re-encode each recorded branch with its final offset)
             ──► macho::write: __text, __data, __const, __compact_unwind, symbols, relocations
```

**Fused phases.** Selection, register assignment and encoding are one pass, as in TPDE or Liftoff, and cannot be timed separately without distorting them. `compile_with_stats` therefore reports two phases:
- `codegen`: everything per function;
- `object`: Mach-O serialization.

**Single pass per block.** Every OIR instruction is visited once by the pre-pass and once by the emitter. No instruction-level IR is built. Machine code goes straight into a `Vec<u32>`, and the only post-pass is branch fixup.

## 2. Supported OIR

Every OIR construct is implemented, including the M3B memory operations (semantics in
`docs/OIR-MEMORY.md`). Nothing in OIR is rejected.

| OIR | Lowering (fast mode) |
|---|---|
| `Iconst`, `Fconst` | Kept as constants and folded into users where an immediate form exists (add/sub `imm12`, logical bitmask immediates, shifts, compares). Otherwise materialized with `movz`/`movn`/`movk` (shortest sequence), or with `fmov #imm8` / `movz…`+`fmov` for floats. |
| `LocalGet` / `LocalSet` | Register or stack home. A get is an alias of the home when the local is not reassigned before the value's last use. A set of a single-use value computes the value directly into the home. |
| `GlobalGet` / `GlobalSet` | `adrp` + `ldr`/`str` with PAGE21/PAGEOFF12 relocations, at the global's width. |
| `DataAddr` | `adrp` + `add` (PAGE21/PAGEOFF12). |
| `Bin` integer: add, sub, mul, and, or, xor | One instruction, with immediate forms where possible. |
| `Bin` sdiv, udiv, srem, urem | Operands extended as needed. A zero divisor branches (`cbz`) to a shared `brk #1` (SIGTRAP, like the official compiler). `MIN / -1 = MIN` and `MIN % -1 = 0` come free from A64 `sdiv`, which saturates rather than trapping. Remainder uses `msub`. |
| `Bin` shl, lshr, ashr | Amount of any integer type, read unsigned. Amounts ≥ width give 0, or the sign fill for `ashr`. Done with `cmp` + `csel` around `lslv`/`lsrv`/`asrv`, or folded to `ubfm`/`sbfm` for a constant amount. |
| `Bin` float | `fadd`, `fsub`, `fmul`, `fdiv` (S and D). |
| `Un` | `neg`, `mvn` (`orn` with zr), `fneg`. |
| `Icmp` | `cmp` + `cset`, or fused into `b.cond` when the result's only use is the block's branch. |
| `Fcmp` | `fcmp` + `cset`. `Ne` is true for unordered, the other predicates are ordered (`mi`/`ls`/`gt`/`ge` chosen so NaN gives false). Fused into the branch when possible. |
| `Cast` | `sxtb`/`sxth`/`sxtw`, `uxtb`/`uxth`/`mov w`, truncation (free: upper bits unspecified), `fcvt`, `scvtf`/`ucvtf`, `fcvtzs`/`fcvtzu`. The `fcvtz*` instructions saturate, and NaN gives 0; the OIR saturation width (32 or 64 bits) selects the register size. |
| `Call` / `CallExtern` | `bl` with a BRANCH26 relocation; arguments per §4. Variadic extern calls follow Apple's variadic convention. |
| `SlotAddr` (M3B) | In Fast mode, no instruction: the value is the rematerialized location sp + offset, folded into sp-relative loads and stores (scaled `imm12` or signed `imm9`). It is computed with `add xd, sp, #off` only when it must live in a register (Baseline mode, or as a local's home). |
| `StaticAddr` (M3B) | `adrp` + `add` (PAGE21/PAGEOFF12); statics are always in `__data`. |
| `PtrAdd` (M3B) | A constant index folds into the offset; sp + constant stays a rematerialized address. Otherwise `add` with `lsl #log2(scale)` for power-of-two scales, or `mov` + `madd`, then the offset. |
| `Load` / `Store` (M3B) | `ldr`/`str` at the type's width, sp-relative when the address is a rematerialized slot address, else base register + offset. A store materializes its value *before* computing the address (both may use x16; see §10). |
| `MemCopy` / `MemZero` (M3B) | Up to 128 bytes: unrolled loads and stores. Larger: an inline loop moving 16 bytes per iteration with post-indexed `ldp`/`stp` (a pair of SIMD registers, or `xzr` pairs for zeroing), then the tail unrolled. No library call. |
| `BoundsCheck` / `SliceCheck` (M3B) | `cmp` then `b.hs` (index) or two `b.hi` (slice: lo ≤ hi ≤ len), unsigned, to the shared `brk #1`. |
| `CallResult`, `RetN`, `sret` (M3B) | Results after the first come in the registers `abi.rs` assigns (x1–x7, v1–v7). Values defined by a multi-result call or by `CallResult` get no ABI register hints, so an unread result is never overwritten (see §10). An `sret` pointer goes in x8. |
| `Jump` / `Br` / `Ret` / `Unreachable` | `b` (omitted when the target is the next block). `Br` becomes a fused compare + `b.cond`, or a test of the condition value + `b.cond`; the side that falls through to the next block needs no branch. `Ret` moves the value to x0/v0 and branches to the shared epilogue. `Unreachable` becomes `brk #1`. |

## 3. Instruction encoder (`enc.rs`)

The encoder is original: written from the Arm Architecture Reference Manual's encoding diagrams. No tables were generated or copied.

**Forms implemented:**
- **Integer:**
  - add/sub (immediate with optional `lsl #12`, shifted register, flag-setting forms, `cmp`, `neg`);
  - logical (shifted register, bitmask immediate, with an independent `DecodeBitMasks` round-trip test);
  - `madd`/`msub`/`mul`;
  - `udiv`/`sdiv`/`lslv`/`lsrv`/`asrv`/`rorv`;
  - `sbfm`/`bfm`/`ubfm` with the aliases `lsl`/`lsr`/`asr`/`sxt*`/`uxt*`;
  - `csel`/`csinc`/`csinv`/`csneg` and `cset`;
  - `movz`/`movn`/`movk`.
- **Loads and stores:** unsigned scaled offsets (`ldr`/`str`/`ldrs*` of B/H/W/X/S/D); unscaled `ldur`/`stur`; `ldp`/`stp` pre/post/offset for GP and FP registers.
- **Branches:** `b`, `bl`, `b.cond`, `cbz`/`cbnz`, `ret`, `blr`, `brk`, `nop`, `adrp`.
- **Floating point:**
  - `fadd`/`fsub`/`fmul`/`fdiv`, `fmov` (register, GP↔FP, imm8), `fneg`;
  - `fcvt` between S and D;
  - `fcmp` (register or zero), `fcsel`;
  - `scvtf`/`ucvtf`/`fcvtzs`/`fcvtzu`.

**Operand validation.** Every operand is checked, and an invalid one returns `EncError`, never a silently wrong word. The checks cover:
- register class, and SP vs ZR legality for each field;
- immediate ranges and scaling;
- representable bitmasks and float immediates;
- branch ranges and alignment;
- shift kinds (`ror` is not valid for add/sub).

**Policy rejections** (deliberate, documented):
- `ldp` with identical destinations;
- GP writeback pairs whose base is also a transfer register (CONSTRAINED UNPREDICTABLE in the architecture).

**Validation** (`difftest enc N SEED`):
- Random operands are generated for every form, biased to boundary values.
- Each instruction is assembled by both llvm-mc and the clang integrated assembler, and our bytes must match both.
- Invalid cases must be rejected by our encoder and by llvm-mc.
- Results are in the Gate B report.

## 4. ABI (Apple arm64)

**Calling conventions:**
- **C:** Apple AAPCS64.
- **Odin:** the C convention plus a trailing context pointer parameter. OIR makes the context an explicit `Ptr` parameter, so nothing special is needed here.

**Argument passing:**
- **Registers:** integers and pointers in x0–x7; f32/f64 in v0–v7. Classes are counted independently.
- **Fixed stack arguments:** packed at natural size and alignment (`char` at +0, `short` at +2, `int` at +4, …). This is Apple's deviation from AAPCS64's 8-byte slots, and was verified against clang.
- **Narrow arguments (i8/i16) with `Ext::Sext`/`Zext`:**
  - The caller extends them to 32 bits.
  - The callee re-extends stack arguments when loading them (`ldrsb`/`ldrsh`/`ldrb`/`ldrh`).
  - For register arguments, the callee trusts the ABI extension when the signature declares one.
- **Variadic arguments:** always on the stack in 8-byte slots, after the fixed arguments. `int` arguments are `sxtw`'d to 64 bits, and floats are already promoted to `double` by OIR.

**Results:** returned in x0 or v0. Narrow results are extended per the signature's `Ext`. The callee extends: on Apple arm64 the caller relies on it, which is exactly where the official compiler's finding F1 deviates.

**Callee-saved registers:** x19–x28 and d8–d15 are saved in pairs when used. x18 is never touched.

**Evidence:**
- `difftest abi` (randomized C↔Odin matrix, clang `-O0`/`-O2`, with inline-asm callee-saved register checks);
- `difftest oir` (14-parameter functions, every extension, variadics mixing i32/i64/f64);
- `difftest unwind`.

## 5. Register assignment

Two modes, chosen with `--backend native` (`Mode::Fast`) or `--backend native-baseline` (`Mode::Baseline`). Both are always built, and there is no fallback between them.

### Baseline

Every OIR value and every local lives in a stack slot. Operands are loaded into scratch registers (x16, x17, x15, v31, v30) and results are stored back.

It is the correctness-first reference:
- trivially correct to reason about;
- tested by every differential test exactly like fast mode;
- the yardstick for what fast mode buys.

### Fast (single pass, no graph colouring)

1. **Values:** linear scan inside each block. OIR values are block-local, so a per-block pre-pass computes everything that is needed:
   - use counts;
   - last-use positions;
   - whether a value is live across a call;
   - hints.
2. **Pools:**
   - caller-saved x9–x14 and v16–v28 for values not live across a call;
   - callee-saved x19–x28 and v8–v15 for values that cross a call.
   - When a pool is exhausted, the new value goes to a stack slot. Nothing is evicted, so there is never a reload decision to make.
   - Slots are reused per block.
3. **Local homes** (the only cross-block storage):
   - Each local gets a weight: its accesses × 8^loop-depth. Loop depth comes from back edges in block order, which the frontend guarantees for loops.
   - The heaviest locals get registers:
     - in leaf functions, caller-saved x9–x11 / v16–v24 plus the callee-saved pools;
     - in functions with calls, callee-saved registers only.
   - All other locals get stack slots.
   - Locals with no accesses get nothing. Only locals that may be read before being written are zero-initialized.
4. **Copy avoidance:**
   - A `LocalGet` aliases the home register while the local is not reassigned before the value's last use.
   - A value used only by a following `LocalSet` is computed straight into the home (coalescing).
   - A value used only as a register argument of the next call, or as the returned value, is computed straight into its ABI register (hints).
5. **Fusion and folding:** an `Icmp`/`Fcmp` used only by the block's `Br` becomes `cmp` + `b.cond`. Constants fold into immediate forms.
6. **Narrow integers:** i8/i16/i32 values live in registers with unspecified upper bits, and are extended only where upper bits matter: division, right shifts, compares, conversions, and ABI boundaries that require it. This avoids an extension after every narrow add.
7. **Destination writes:** every multi-instruction sequence writes its destination only in its final instruction, so a destination can share a register with any operand.

**Not done (deliberately):**
- global liveness;
- SSA phi resolution (OIR has no block parameters);
- spill-cost heuristics beyond the local weights;
- live-range splitting;
- rematerialization beyond constants.

## 6. Stack frames

```
            caller's frame
  x29+16 →  stack arguments (incoming)
  x29    →  [x29 saved, x30 saved]      (frame record, stp ... [sp,#-16]!)
  x29-16 →  callee-saved pair 0 (x20,x19), pair 1 (x22,x21), ..., then d-register pairs
            local homes and spill slots (offsets from sp)
  sp     →  outgoing stack-argument area (max over all calls in the function)
```

- Every function has a frame record (`stp x29, x30, [sp, #-16]!; mov x29, sp`). Every function is therefore unwindable in compact-unwind FRAME mode, and lldb and crash-reporter backtraces work without DWARF CFI.
- The frame is 16-byte aligned. `sub sp` is split into `lsl #12` and low parts. Frames of 16 MiB or more are rejected explicitly.
- One shared epilogue per function, placed after the body.
- Compact unwind encoding: `UNWIND_ARM64_MODE_FRAME | pair flags` (X19_X20 = 1 … X27_X28 = 0x10, D8_D9 = 0x100 … D14_D15 = 0x800). The save layout matches what the encoding implies (x19 at fp-8, x20 at fp-16, …).
- **Evidence:** `difftest unwind`. An assembly driver loads known values into x19–x28 and d8–d15 and calls three nested Odin procedures, which call a C probe. The probe walks the stack with `unw_step` (libunwind reading ld's `__unwind_info`) and checks every recovered register. After return, the driver checks that each register was preserved.

## 7. Mach-O object

**Header and sections:**
- `MH_OBJECT` with `LC_BUILD_VERSION` (macOS 11.0) and `MH_SUBSECTIONS_VIA_SYMBOLS`.
- `__TEXT,__text`: all functions, in OIR order.
- `__DATA,__data`: globals, at natural alignment.
- `__TEXT,__const`: string data.
- `__LD,__compact_unwind`: one 32-byte entry per function, with an `ARM64_RELOC_UNSIGNED` relocation for the start address.

**Symbols:**
- Exported functions are external symbols; local functions are compilation-local.
- Names get the `_` prefix.
- Externs are undefined symbols.

**Relocations:** `ARM64_RELOC_BRANCH26` (calls), `PAGE21`/`PAGEOFF12` (globals and data), `UNSIGNED` (unwind).

**Determinism:** compiling the same module twice gives byte-identical objects. This is checked by `tests/object.rs` and by every `difftest oir` compile.

## 8. Incremental-compilation readiness (for M7; nothing incremental exists yet)

**Properties that already hold:**
- Each function's code (`FuncCode`: words, relocations, unwind encoding) depends only on the function's own OIR and on the module-level signatures and symbol indices it references.
- Output is deterministic.
- Symbol names are stable: they come from OIR, not from emission order.

**What M7 would need:**
1. Relocations that name symbols rather than module indices (`Sym::Func(u32)` is a module-local index today), so a cached `FuncCode` can be reused in another module.
2. A content hash of each function's OIR plus the signatures it calls, as the cache key.
3. Object writing that can splice cached and new functions.
4. A decision between per-package objects (D9) and per-function sections.

None of this is implemented in M2.

## 9. Known limitations

- **Branch range:** conditional branches reach ±1 MiB. A single function whose code exceeds that fails with an explicit error ("function too large for a single-pass branch layout"), never a wrong branch. This roughly means more than 100k OIR instructions in one function. Branch relaxation (inverted `b.cond` over `b`) would remove the limit.
- **Frame size:** frames of 16 MiB or more are rejected explicitly.
- **Debug information:** no DWARF line tables or variables (out of scope for M2). Unwinding works through compact unwind and frame records.
- **Code quality:** no instruction scheduling and no cross-block value forwarding (values pass between blocks only through locals). Leaf functions still build a frame record, which simplifies unwinding at the cost of two instructions.
- **Scope:** the M3B subset: scalars and memory operations (aggregates are lowered to
  memory by the frontend). No SIMD, no TLS, no atomics.
- **Code size:** on aggregate-heavy code, Baseline mode emits about 2.6× the text of Fast
  mode (it has no constant folding into addressing modes). Measurements are in the M3
  report.

## 10. Defects fixed in M3B

- **Float store clobbered its base (latent since M2).** `Store` computed the address into
  x16 and then materialized a float constant through x16. It only became reachable when
  M3B introduced stores of float constants into memory. Regression test:
  `tests/odin/run/321_m3b_packed_float_store.odin`.
- **Multi-result calls.** The first result was hinted to an argument register that still
  held the unread second result. Values defined by multi-result calls no longer take
  register hints. Covered by `difftest oirmem` seeds.
