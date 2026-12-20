# Native backend (`crates/codegen_native`)

This is the original AArch64 code generator built in M2.

> **Status (M6.5).** M6.5 lets locals that are never live at the same time share a home (register or stack slot) when there are more locals than home registers, emits blocks that end in `unreachable` after the rest of the function, and made liveness and the other per-function analyses cheaper. Section 12 describes these changes. Measurements are in `m6.5/report/M6.5-report.md`.

> **Status (M6).** M6 added a block-local OIR cleanup that runs before Fast-mode code generation (`oir::opt`, §11), cold handling of calls that never return, frame space only for slots that are used, a definite-assignment analysis for zero-initialization, branch relaxation, stack probes and stack-argument areas of any size. Baseline mode is unchanged and remains the unoptimized reference. Section 11 describes the M6 changes; sections 9 and 10 are kept as written, with notes where M6 changed them. Measurements are in `m6/report/M6-report.md`.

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
  - The callee loads stack arguments with zero-extending loads (`ldrb`/`ldrh`, `crates/codegen_native/src/func.rs`, `mem_of`); the upper bits of a narrow OIR value are unspecified, so every use that depends on them extends again. (Corrected in M7: this line used to say `ldrsb`/`ldrsh`.)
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
   - When a pool is exhausted, a value already in a register may be evicted to a stack slot (since M3A, `evict` in `func.rs`): the victim is never an operand of the current instruction, and it stays in its slot for the rest of its life, so there is never a reload decision to make. If no register can be evicted, the new value goes to a stack slot. The eviction store addresses the slot from the frame base (sp, or x28 in a function with `alloca`). (Corrected in M7: this line used to say nothing is evicted.)
   - Slots are reused per block.
3. **Local homes** (the only cross-block storage):
   - Each local gets a weight: its accesses × 8^loop-depth. Loop depth comes from back edges in block order, which the frontend guarantees for loops.
   - The heaviest locals get registers:
     - in leaf functions, caller-saved x9–x11 / v16–v24 plus the callee-saved integer pool (up to 10 registers); a leaf function gets no callee-saved float homes;
     - in functions with calls (since M6), callee-saved registers (up to 8 integer, 6 float), plus caller-saved x9–x11 / v16–v21 for locals that are live across no call.
     - (Corrected in M7 from the M2-era description; `func.rs`, the home-pool table.)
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

- *(M6 note: removed. Branch relaxation compiles such a function again with every conditional branch inverted over an unconditional `b`, which reaches ±128 MiB; see §11.)* **Branch range:** conditional branches reach ±1 MiB. A single function whose code exceeds that fails with an explicit error ("function too large for a single-pass branch layout"), never a wrong branch. This roughly means more than 100k OIR instructions in one function. Branch relaxation (inverted `b.cond` over `b`) would remove the limit.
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

## 11. M6: code quality and robustness

### Pipeline change (Fast mode only)

```
Verified OIR ──► for each function: copy ──► oir::opt::optimize (block-local cleanup)
                                        ──► func::compile (as before)
```

Baseline mode compiles the verified OIR as given. The copy is a reused buffer, so the
cleanup allocates only on the first function.

### `oir::opt` (crates/oir/src/opt.rs)

Linear, block-local, no control-flow changes, no code motion. Values keep their ids.

| Rewrite | Conditions |
|---|---|
| Store-to-load forwarding, load reuse | Private slot (no address escapes to a call, store, local, global, return, cast or branch), same offset, same type; a pointer stored and loaded as an `i64` (or the reverse) becomes a bit-preserving cast |
| Zeroed bytes | A load from a range zeroed in the block becomes a constant 0 |
| Copy expansion | A copy (≤ 64 bytes, ≤ 8 pieces) whose whole source is known values becomes stores of those values; a copy of known-zero bytes becomes zeroing. Correct for overlapping ranges (the values are already read) |
| Local forwarding | `LocalGet` after a `LocalSet` or `LocalGet` of the same local in the block, with no call in between |
| Constant folding | Integer `Bin`, `Un`, `Icmp`, `Sext`/`Zext`/`Trunc` with the interpreter's own evaluation; a trapping division is never folded |
| Identities | `x+0`, `x-0`, `x|0`, `x^0`, `x<<0`, `x*1`, `x&ones` → `x`; `x*0`, `x&0`, `umulhi x,0`, oversized shifts → 0; `x&x`, `x|x` → `x`; `x^x`, `x-x` → 0 |
| Address folding | `PtrAdd` by a constant folds into `Load`/`Store` offsets; chains collapse |
| Constant locals | A local whose every write stores the same constant or address (`iconst`, `fconst` by bit pattern, data, function, extern or non-thread-local static address), and which no path reads before a write (the definite-assignment analysis below), is read as that constant: each `LocalGet` becomes the constant and the writes die. Lowering carries bounds-check lengths and global base addresses across a check's blocks this way |
| Dead code | Pure unused instructions; writes to private slots never read; writes to locals never read (repeated up to four rounds, since removing a copy can leave its source unread) |

**Verification.** The optimized OIR must pass the verifier, and the OIR interpreter must
print the same as on the original module. `difftest oir` and `difftest oirmem` check
both for every random module (the `oir-opt` row). Unit tests are in `crates/oir/tests/opt.rs`.

### Backend changes (`func.rs`)

- **`UMulHi`** (new OIR op): the high half of a 64-bit unsigned product, one `umulh`. It
  replaces the frontend's four-partial-product expansion of `u128` multiplication
  (`lower/wide.rs`), which the runtime's map hashing uses.
- **Cold calls.** The frontend now ends each failed bounds or slice check's block in
  `unreachable` (`lower.rs` `unless`), as it already did after a call to a `-> !`
  procedure. In such a block, the last call is cold if no local is read after it: the
  block has no successors, so nothing reads a register that call clobbers. Earlier calls
  in the block do return and count as calls. A function whose only calls are cold keeps
  the leaf assignment (caller-saved registers, no saves). The final audit found that the
  first version treated every call in such a block as cold; the regression test is
  `a_returning_call_before_a_diverging_one_is_not_cold` (`tests/limits.rs`).
- **Unused slots** (address never taken after the cleanup) get no frame space.
- **Zero-initialization.** Locals that might be read before written are zeroed in the
  prologue. Fast mode now decides this with a definite-assignment analysis (forward,
  must; bit sets per block; parameters assigned at entry). It runs only when the old
  cheap rule would zero a non-parameter local, and it is bounded at 2^24 bits
  (blocks × locals); above that the cheap rule stands.
- **Caller-saved local homes.** In a function with calls, a backward liveness analysis
  over the CFG (bit sets per block; bounded like the definite-assignment analysis)
  finds the locals live across no call. Up to three integer and six float such locals
  get caller-saved homes (x9–x11, v16–v21), which need no save or restore; the others
  keep callee-saved homes or slots as before. Thread-local address computations count
  as calls (they call the TLV getter). Two places that let a value share its local's
  register were tightened at the same time: a value still used after a call must not
  alias, or be coalesced into, a caller-saved home. The regression test
  `caller_saved_homes_do_not_hold_values_across_calls` (`tests/limits.rs`) fails without
  that rule.
- **Two-result C calls** (a 128-bit integer returned in x0/x1) now record both results.
  Before M6 the second result was always read back through a stack slot, which hid the
  omission. Load forwarding exposed it. The regression test is the corpus program
  `tests/odin/abi/abi_i128.odin`.

### Robustness

- **Branch relaxation.** A function is compiled in the single-pass layout first. If a
  conditional branch (`b.cond`, `cbz`) is out of its ±1 MiB range, the function is
  compiled again in the far-branch layout: each conditional branch to a label becomes
  the inverted condition over an unconditional `b` (±128 MiB). Beyond ±128 MiB a
  function fails with an explicit error. Setting `VILI_NATIVE_FAR_BRANCHES=1` forces the
  far layout everywhere; it is a testing hook, and the whole corpus passes with it. Tests:
  `tests/limits.rs` `conditional_branch_range` and `far_branch_runs` (both directions,
  against the interpreter).
- **Stack probes.** Frames larger than 4 KiB are probed in the prologue. Each 4 KiB page
  of the new frame is touched from the top down (x16/x17, before `sub sp`), so a frame
  larger than the guard page faults on the guard instead of stepping over it. Apple Clang
  probes at the same threshold through `___chkstk_darwin`; official Odin `-o:none` does
  not probe. Test: `large_frames_are_probed` (a ~1 MiB frame on a 64 KiB thread stack must
  fault; on an 8 MiB stack it must run).
- **Stack arguments of any size.** Outgoing stores and incoming loads of stack arguments
  use the general addressing helper. Before M6, offsets beyond the scaled 12-bit range
  (more than ~4,000 eight-byte stack arguments) failed with an encoding error. Test:
  `large_stack_argument_areas` (600 and 5,000 arguments, against the interpreter).

## 12. M6.5: home sharing, cold layout, compile time

### Home sharing (`func.rs`, Fast mode)

Before M6.5 each local had a home of its own, so a function with more frequently used
locals than home registers put the rest in stack slots, even when two of them were never
live at the same time. That was the cause of most of the matmul gap in M6 (the nested-loop
kernel's indices and accumulators competed for ten registers).

- **When.** Only under register pressure: when more integer (or float) locals want a
  register than the function has home registers for that class. Other functions keep the
  M6 assignment exactly, so the analysis costs nothing there. `VILI_NATIVE_SHARE_HOMES=1`
  forces sharing in every function; it is a testing hook, and the corpus is run with it.
- **Liveness.** The per-block live-in sets of locals (the analysis M6 added for the
  call-crossing rule, now in reverse postorder) give an interference row per local, built
  by one backward walk over each block (`local_interference`). Two locals interfere when
  one is written while the other is live. Three backend-specific rules are part of it,
  because plain liveness of reads and writes would allow sharings that the code generator
  then breaks:
  - *Aliases.* A `LocalGet` result may name its local's home until the value's last use,
    so every use of such a value counts as a read of the local.
  - *Coalescing.* A value used only by a following `LocalSet(l)` is computed straight
    into `l`'s home, so the write of `l` is placed at the value's definition, not at the
    set. Codegen does not coalesce when `l`'s old value is read between the definition
    and the set (directly or through an alias); then `l` stays live up to that read. The
    first version of the walk missed this exception, which let a local written and dead
    in that span share `l`'s home; the M6.5 final audit found it before release.
  - *Prologue writes.* Parameters, and the locals the prologue zeroes, are all written at
    entry, so they interfere with each other and with everything live there.
- **Assignment.** Locals are taken in the M6 weight order. Each local joins the first
  existing register group it interferes with no member of (a caller-saved group only if
  the local crosses no call), or else takes a new register as before. Locals left without
  a register then share stack slots the same way, searching the 32 most recent slot groups
  to bound the cost. Bounds: the analysis runs only while blocks × locals and locals ×
  locals stay under 2^24 bits; above that the M6 assignment stands.
- **Tests.** `shared_homes_respect_aliases` and `shared_homes_respect_coalescing`
  (`tests/limits.rs`) each fail when the corresponding rule is removed from the
  interference walk, and `shared_homes_keep_a_local_read_after_its_coalescing_candidate`
  fails without the exception above; all run Fast and Baseline mode against the
  interpreter. The whole
  corpus, the generated-program suites and the forced-pressure benchmark programs pass
  with `VILI_NATIVE_SHARE_HOMES=1`.
- **Not done.** Memory slots (`f.slots`: aggregates and locals whose address is taken)
  still get frame space of their own; only the 8-byte homes of locals are shared. There
  is no live-range splitting: a local has one home for the whole function.

### Cold-block layout

In Fast mode, blocks that end in `unreachable` (failed bounds and slice checks, calls to
procedures that never return) are emitted after all other blocks. The hot path then falls
through instead of jumping over the failure code. Branch relaxation is unaffected: it
already handled branches in either direction.

### Compile time

The M6 analyses visited blocks in index order and some ran in every function. M6.5 runs
the definite-assignment and liveness analyses in reverse postorder, skips the exact
definite-assignment analysis when a cheap rule shows that no non-parameter local is read
before it is written, and finds the locals that cross calls with bit-set operations.
Together with the frontend changes (lexer tables, shared type payloads, reused OIR builder
buffers) this brought the whole compile back below alpha.1's instruction count; the M6.5
report has the measurements.

### Audit follow-ups

- Branch relaxation now returns its scratch buffers before retrying, instead of dropping
  them (M6 audit finding 6).
- `oir::opt` treats `UMulHi` as commutative for constant folding (finding 9), and never
  expands a copy whose source and destination are the same address (finding 4).
- The address-folding overflow fixed in M6 (finding 2) now has its regression test,
  `address_folding_wraps_on_huge_constant_indices`, which panics in a debug build when the
  folding uses unchecked `*` or `+`.

## 13. M7.5: vectors, SIMD ABI, evaluation order

### 16-byte vectors (`V128`)

- **OIR.** M7.5 added one value type, `V128`, and six instructions on it:
  - `VBin` (lane-wise arithmetic, bitwise, min/max, saturating and shift operations);
  - `VUn`, `VCmp` (all-ones or zero lanes), `VSplat`, `VInsert` and `VSelect` (bitwise).
  Each names its lane type and count (`Lanes`). The verifier checks operand types and lane
  shapes. The interpreter and the Cranelift backend implement all six, so the corpus
  compares the three executors on them.
- **Which vectors.** Lowering emits these only for 16-byte `#simd` vectors whose operation
  has a single NEON instruction (or a short sequence). Every other vector operation, and
  every vector of another size, stays a lane loop over memory, as before M7.5.
  `docs/SIMD.md` lists which intrinsics take which path.
- **Registers.** `V128` values are allocated to q registers. Darwin arm64 preserves only
  the low 64 bits of v8–v15 across calls, so a vector live across a call is spilled to a
  16-byte-aligned stack slot (`str q`/`ldr q`). A vector is never kept in a callee-saved
  register over a call.
- **Memory model.** Between operations a vector is a memory value, as in official
  `-o:none`: an operation loads its operands with `ldr q` and stores its result with
  `str q`. Broadcasts, literals and copies of 16-byte vectors are whole-register
  operations. This avoids reading a vector back with one 16-byte load from narrower
  stores, a store-forwarding stall that made early M7.5 builds up to 2.6× slower on one
  benchmark.
- **Encoder.** New encoders for the NEON instructions used: three-register arithmetic,
  compares, moves, `dup`, `ins`, negation and rounding. The unit test `enc::tests::vectors`
  checks 58 encodings against the words Apple Clang 21 produces for the same instructions.
  The random encoding validator (`difftest enc`, 30,000 encodings against `llvm-mc`) does
  not generate vector instructions, so their coverage is that fixed table plus the
  programs that run them.

### SIMD in the C ABI

`abi::hva` recognizes homogeneous short-vector aggregates, structs or arrays of one to four
identical 8- or 16-byte vectors. They are passed in consecutive SIMD registers, as in
AAPCS64 and upstream's `lbAbiArm64`. `docs/SIMD.md` gives the rules. The randomized ABI
generator does not produce `#simd` types; the hand-written fixture `tests/odin/abi/abi_simd`
covers them against Apple Clang.

### Library calls

`intrinsics.fused_mul_add` and the `f64` form of `simd_approx_recip_sqrt` call the C
library's `fma`/`fmaf`. These are correctly rounded, so they match upstream's `llvm.fma`.

### Evaluation order of assignments (a lowering change, not a backend change)

M7.5 corrected the order in which an assignment evaluates its target's address and its
value. Upstream evaluates the address first. The fix holds the address in a local while
the right-hand side is evaluated (`Lower::hold_place`), since OIR values are block-local
and the right-hand side may create blocks. These locals are ordinary locals for register
assignment and home sharing. In the benchmark programs they add 4–20 bytes to a few
runtime procedures and do not change instruction counts measurably (M7.5 report,
"Performance").
