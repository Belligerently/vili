# OIR memory operations (M3B-F)

This document defines the memory model and the memory operations that M3B adds to OIR.
Before M3B, OIR values were scalars in locals and globals; the only memory was read-only
data. Aggregates (arrays, structs, strings, slices, unions) and addressable variables need
real memory. The operations below are the whole interface: the frontend lowers every
aggregate to them, and every backend implements exactly them.

As with the rest of OIR, every operation has fully defined behavior. An access that is not
valid (below) is a *trap*. Natively, a trap is either an explicit `brk`, as for the
checks, or a fault from the hardware or the OS, for example writing to read-only data.
The interpreter detects every invalid access and reports it with its kind.

## Memory objects

| Object | Declared in | Lifetime | Initial contents | Writable |
|---|---|---|---|---|
| **Data** (`DataId`) | `Module::data` | whole program | the given bytes | no |
| **Static** (`StaticId`) | `Module::statics` | whole program | `init` bytes (zeros if empty) plus pointer relocations | yes |
| **Stack slot** (`SlotId`) | `Func::slots` (size, align) | one activation of its function | **undefined** | yes |

- A stack slot exists from function entry until the function returns, once per call: a
  recursive call has its own slots.
- Slot contents are undefined at entry. The frontend initializes every slot before reading
  it, because Odin zero-initializes variables unless they are declared `---`.
- Static relocations (`Static::relocs`) hold the address of a data object, another static
  or a function at a byte offset of the static's initial contents. They are needed for
  global strings, slices and pointers with constant initializers.
- The scalar `Global`s of M1 remain. They are not addressable; the frontend uses a
  static for any global whose address is taken or whose type is an aggregate.

**Size limit.** Object sizes are `u32`, `PtrAdd` offsets are `i32` and `scale` is `u32`.
The frontend therefore refuses every type larger than 2^31 - 1 bytes
(`types::layout::MAX_SIZE`, an unsupported-feature diagnostic). Every size and offset it
emits then fits, and so does the sum of any two. Before this limit (found in M3B robustness
testing), a 1 TiB local array was silently truncated to an 8-byte slot.
`tests/odin/unsupported/023_*` and `024_*` cover it. The native backend additionally refuses
frames of 16 MiB or more (M3A).

## Addresses

- `Ty::Ptr` is a 64-bit address. The null pointer is 0.
- An address points *into* an object (provenance) at a byte offset. Pointer arithmetic
  (`PtrAdd`) keeps the provenance, may move the offset out of range, and wraps modulo
  2^64. An out-of-range pointer is valid to compute, compare and convert. It is invalid
  only when it is used for an access.
- `Cast { op: PtrToInt }` and `IntToPtr` convert between `Ptr` and `I64` without changing
  bits. A pointer converted to an integer and back keeps its provenance.
- `Icmp` compares pointers as unsigned integers. Ordering between *different* objects is
  unspecified (it depends on the memory layout); equality is exact.

## Operations

All offsets and sizes are in bytes. `ty` is any scalar type; booleans are `I8`.

| Operation | Result | Meaning |
|---|---|---|
| `SlotAddr(slot)` | `Ptr` | Address of the current activation's slot |
| `StaticAddr(static)` | `Ptr` | Address of a static |
| `DataAddr(data)` | `Ptr` | Address of read-only data (M1, unchanged) |
| `PtrAdd { ptr, idx, scale, off }` | `Ptr` | `ptr + idx * scale + off`, computed modulo 2^64. `idx` is optional (`I64`, signed); `scale` is a `u32`; `off` is an `i32` |
| `Load { ty, ptr, off }` | `ty` | Read `size(ty)` bytes at `ptr + off` (little-endian) |
| `Store { ty, ptr, off, val }` | — | Write `val` (of type `ty`) to `size(ty)` bytes at `ptr + off` |
| `MemCopy { dst, src, size }` | — | Copy `size` bytes with `memmove` semantics: the ranges may overlap, partially included (M5.5; before, identical or disjoint ranges were required, but `p^ = q^` through two pointers into one object is valid Odin and overlaps partially: audit A-02). `size` is a constant |
| `MemZero { dst, size }` | — | Set `size` bytes to zero (`size` constant) |
| `BoundsCheck { idx, len }` | — | Trap unless `idx < len`, compared as unsigned `I64` (so a negative index traps) |
| `SliceCheck { lo, hi, len }` | — | Trap unless `lo <= hi <= len`, compared as unsigned `I64` |

**Valid access.** A `Load`, `Store`, `MemCopy` or `MemZero` of `n` bytes at address `a`
is valid if all of the following hold:
1. `a` has the provenance of a live object;
2. the whole range `[a, a + n)` lies inside that object;
3. for stores, copies into it and zeroing, the object is writable;
4. for loads, every byte read has been initialized: written by a store, copy or zeroing,
   or part of the initial contents of data or a static.

`MemCopy` copies initialization state too, so copying a struct with padding is valid
even though the padding was never written. A zero-length `MemCopy`/`MemZero` is always
valid.

**Alignment.** There are no alignment requirements. `#packed` structs place fields at any
offset; Apple arm64 permits unaligned scalar accesses to normal memory, and backends
must use encodings that accept any offset (for example `ldur`, or an address
computation).

**Narrow loads.** A `Load` of `I8`/`I16`/`I32` produces a value of that type. As for every
OIR value of a narrow type, only the low bits are significant.

## Interpreter model (`oir::interp`)

The interpreter is the reference for these semantics.
- **Pointer bits.** The object number + 1 is in bits 40–63; bits 0–39 hold the offset
  plus a bias of 2^39. Small negative offsets therefore stay within the object's
  number, and 0 is the null pointer (object number 0 is never allocated).
- **Objects** are numbered as follows:
  - data `d` is object `d`;
  - static `s` is object `ndata + s`;
  - stack slots get fresh numbers at every call, never reused, and are marked dead on
    return.
- **Initialization.** Each object has a per-byte initialization map.
- **Traps.** Every invalid access stops execution with
  `Trap("invalid memory access: <kind> …")`. The kind is one of null/foreign pointer, out
  of bounds, dead object (use after return), read-only, or uninitialized read.
  (Overlapping copies have been allowed since M5.5; see `MemCopy`.)
- **Checks.** `BoundsCheck` and `SliceCheck` stop with `Trap("bounds check …")`.
- **Comparison.** Pointer-to-integer values are the interpreter's encoding, not real
  addresses. A program whose output depends on address values, or on the order of
  different objects, cannot be compared between the interpreter and native code. The
  test generators never produce such programs.

## Backend requirements

| | native (`codegen_native`) | Cranelift (`codegen_cranelift`) |
|---|---|---|
| Slots | Frame area above the spill slots, each at its alignment (capped at 16); `SlotAddr` = `add xd, sp, #off` | `StackSlot` with the alignment as `align_shift`; `stack_addr` |
| Statics | `__DATA,__data` (zero-initialized statics too), with `ARM64_RELOC_UNSIGNED` pointer relocations | Data objects through `cranelift-module`, with relocations via `write_data_addr`/`write_function_addr` |
| Load/Store | `ldr`/`str` unsigned-offset or `ldur`/`stur`, else an address computation; narrow loads zero-extend | `load`/`store` with `MemFlags::new()` (may be unaligned, may trap) |
| MemCopy/MemZero | Inline 16/8/4/2/1-byte chunks up to 128 bytes (all loads of a chunk before its stores); beyond that an inline loop of 16-byte `ldp`/`stp` (post-indexed, through v30/v31; `stp xzr, xzr` for zeroing) followed by the tail chunks. No library call. | Inline 8/4/2/1-byte loads and stores up to the same bound (all loads before the stores); beyond that `call_memmove`/`call_memset` |
| Checks, `Unreachable` | `cmp` + `b.hs`/`b.hi` to the function's trap block (`brk #1`, SIGTRAP); `Unreachable` is `brk #1` in place | a branch to a block with `debugtrap` (`brk`, SIGTRAP, as the official compiler's `llvm.trap`); `Unreachable` is `debugtrap` followed by a terminating `trap` |

**Native register allocation.** Slots never hold registers, and `SlotAddr` is
rematerializable; the allocator treats it like a constant (computed at each use, no
register kept live).

## Verification (`oir::verify`)

- `SlotAddr`/`StaticAddr`/`DataAddr` ids must exist.
- `ptr` operands must have type `Ptr`; `idx`, `len`, `lo` and `hi` must have type `I64`.
- The stored value's type must equal `ty`.
- `scale` must be at most 2^31, and `MemCopy`/`MemZero` sizes at most 2^31.
- Slot sizes must be at most 2^31 and alignments a power of two from 1 to 16. Static
  alignments must be a power of two up to 4096 (M7: `#align(64)` globals).
- Each static relocation must be 8 bytes inside the static's size and name an existing
  target.

The verifier checks types and ids, not whether an access is in range: that is dynamic,
and the interpreter checks it.

## Tests

Each operation is covered at every level:
- the verifier: negative tests (`crates/oir/tests/verify_negative.rs`) for the value,
  type, local, global, data, call, extern, branch and naming rules. The memory rules (slots,
  statics, sizes and alignments), atomics, `alloca`, indirect results and result counts
  have no negative test yet (found by the M7 invariants review);
- the interpreter: unit tests per trap kind, plus the valid cases;
- both backends: execution checked against the interpreter by `difftest oir`, with the
  random OIR generator extended to emit memory operations (slots, statics, loads and
  stores of every type at varying offsets, copies, zeroing, pointer arithmetic, checks
  on in-range values);
- source level: corpus programs compared with the official compiler.
