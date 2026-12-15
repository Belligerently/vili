# M3B progress: language, type system and ABI

The working log for M3B (M3 brief, Stages F–J), kept alongside the work. The combined
M3 report (`m3/report/M3-report.md`) summarizes it; this file keeps the engineering
detail, every defect found and the reasoning behind each decision. Nothing is committed
or pushed; recovery points are tar archives in `work/checkpoints/` (`m3b-*`).

Reference: official Odin `dev-2026-12` (`709b1cf`), upstream source in `third_party/odin`.

---

## Stage F: memory foundation

- **OIR memory operations**: `SlotAddr`, `StaticAddr`, `DataAddr`, `PtrAdd`, typed
  `Load`/`Store`, `MemCopy`, `MemZero`, `BoundsCheck`, `SliceCheck`, plus `CallResult` and
  `RetN` for multiple results, and an `sret` parameter for indirect results. The semantics
  (lifetime, alignment, aliasing, validity, initialization) are in `docs/OIR-MEMORY.md`.
- **Verifier**:
  - slot, static and data ids in range;
  - load and store types;
  - offsets within the declared object when it is known;
  - `CallResult` immediately after a call with that many results;
  - `RetN` matching the signature.

  Negative tests are in `crates/oir/tests/verify_negative.rs`.
- **Interpreter**: byte-addressed objects, each with its own bounds and an initialization
  map, so an out-of-bounds or uninitialized access stops the run with an error instead of
  reading another object's memory.
- **Native backend**:
  - addressing modes with immediate offsets;
  - `MemCopy`/`MemZero` inline up to 128 bytes, and an `ldp`/`stp` loop above that (no
    library calls);
  - checks branch to `brk #1`.
- **Cranelift**: the same semantics through its memory instructions. Large copies use
  `call_memmove`/`call_memset`, and checks use `debugtrap` (§ defects 5).
- **Differential testing**: `difftest oirmem N SEED` (oirgen, memory mode) compares the
  interpreter and all three backends on random OIR with slots, statics, pointer arithmetic,
  copies, zeroing, multi-result calls and `sret`. Plain-mode seeds are unchanged.

## Stage G: types

Implemented, matching the official compiler (validated by `difftest layout` and the corpus):
- **Fixed arrays.** Literals, indexed literals and `[?]`; nested arrays; copies; compile-time
  constant-index range checks; run-time bounds checks (trap).
- **Slices.** Slicing arrays, slices and strings; `len`; `for v, i in s`; by-reference
  iteration `for &v in s`; slice bounds checks.
- **Strings.** Indexing, slicing, `len`, comparison operators, `switch` on strings, and
  constant concatenation. `cstring` is limited to literals passed to foreign procedures.
- **Structs.** Literals (positional and named), nested and anonymous structs, field access
  through pointers, `#packed`, `#align(N)`, `#raw_union`.
- **Unions.**
  - Tagged unions with `#no_nil`, `#shared_nil` and `#align`.
  - Type switches and `.(T)` assertions, both the trapping form and the `v, ok` form.
  - Maybe-pointer unions (one pointer-like variant, no tag).
- **Enums.** Explicit underlying types and explicit values; conversions; `switch` with
  completeness checking.
- **Distinct types.** Nominal identity, with conversions to and from the base type.
- **bit_sets.** Over enums and integer ranges, with explicit underlying types up to 64 bits.
  Operators: `|`, `&`, `~`, `-`, `&~`, `+` (§ defects 9), `in`, `not_in`, comparisons and
  `card`.
- **Pointers.**
  - `&`, `^`, nil, `rawptr` and multi-pointers (`[^]T` indexing).
  - Pointer conversions as upstream: through `rawptr`, and `uintptr` ↔ pointer.
  - Addressable locals and globals: a variable whose address is taken lives in memory.
- **`size_of`, `align_of`, `offset_of`, `transmute`** (sizes must match).

Layout follows upstream's `types.cpp` rules (`docs/PROVENANCE.md`). Every type larger than
2^31 − 1 bytes is refused (§ defects 8).

## Stage H: ABI and procedures

- **`crates/vili/src/abi.rs`** is the one component that turns a source signature into an
  OIR machine signature, for the native backend, Cranelift and the interpreter. The rules
  and the evidence behind each one are in `docs/ABI.md`. Its unit tests cover:
  - HFAs;
  - small aggregates;
  - aggregates on the stack and indirect aggregates;
  - `sret`;
  - register exhaustion;
  - alignment 16;
  - multiple results;
  - the context parameter.
- **`Mode::C` vs `Mode::Odin`.** The two conventions differ only where the official
  compiler differs from clang. `Mode::Odin` reproduces the official compiler, including the
  trailing `context` pointer and multiple results in registers or out-pointers.
- **Procedure groups.** Resolution scores exact matches above conversions of untyped
  constants. Diagnostics for no match and for ambiguity.
- **Multiple results.** Named results, bare `return`, and `_` targets. Results are passed in
  registers when the tuple fits, otherwise through out-pointers.
- **Aggregate parameters and results.**
  - In registers when small; aggregates over 16 bytes are passed by address with no copy
    (parameters are immutable in Odin).
  - Large results go through `x8` (`sret`).
- **`defer`.**
  - LIFO order at every scope exit: fallthrough, `return`, `break`, `continue`, labelled
    breaks.
  - Upstream's restriction on assigning a named result inside `defer`.
  - Deferred statements run after the return values have been evaluated, so `defer r.x += 1;
    return r` returns the old value, as upstream.
- **Minimal multi-file support** (package directories): § below.

### Minimal multi-file packages

`vili check|interp|build DIR` compiles the package in the directory `DIR`.
- **Files.** Every `.odin` file in `DIR`, in file-name order. `.`-prefixed files are
  ignored, as upstream.
- **Package clause.** Each file must start with the same `package` clause, otherwise the
  build fails with upstream's "Different package name" error.
- **Target-suffixed files.** A file whose name ends in an OS or architecture suffix
  (`_windows`, `_arm64`, …) is refused as unsupported. Upstream would include or exclude it
  by target; Vili does not choose silently.
- **Diagnostics** give the file name and the line within that file.
- **`foreign import` names are file-scoped**, as upstream: a `foreign` block can only use
  the library imported in its own file.
- **Not supported:** `import` declarations, other packages, collections, build tags, and
  `#+` file tags. All are refused with an unsupported-feature diagnostic.

Corpus: `tests/odin/package/`.
- Run packages (`NNN_*`) are built by the official compiler with `odin build DIR` and
  compared with every backend and the interpreter.
- Reject packages (`reject_*`) must match the official file, position and category.

They cover:
- types, groups, defer and globals across files;
- three files with enums, unions and bit_sets;
- the same import name in two files;
- an error in the second file;
- a syntax error in the second file;
- a duplicate declaration across files;
- a `foreign` block using another file's import.

## Stage I: verification

| Check | Seed / size | Result |
|---|---|---|
| Layout probes (`difftest layout 300 2026`) | 300 programs, 20–29 random types each | 300/300, 27,105 probes (size, alignment, offsets, value round trips through procedures) |
| Aggregate ABI matrix (`difftest abi 400 77`) | 400 programs; C at -O0/-O1/-O2/-Os by seed | 400/400 on every vili backend; the official compiler fails checks in 51, all from the two known official deviations |
| Semantic programs (`difftest sem 300 2026`) | 300 programs, 8–15 snippets | 300/300 (official, interpreter, cranelift, native, native-baseline) |
| OIR memory (`difftest oirmem 200 7`) | 200 modules, 207,356 OIR instructions | 200/200 |
| Corpus (`difftest corpus`) | run 112, abi 5, reject 67, unsupported 13, package 7 | 204/204 |
| Scalar generators and fuzzing (M2) | gen 2100 2026, oir 500 99, fuzz 60000 77, enc ×3 (seeds 1–3) | gen 2,100/2,100; oir 500/500; fuzz 0 failures (217 seeds, 1,902 accepted inputs compiled by every backend); enc 0 failures |

`m3/verify.sh` runs everything above: the M2 checks unchanged, plus `layout`, `oirmem` and
`sem`. The final run on the final code passed all 30 steps (`verification status: 0`).
Results are in `m3/results/m3-verification/` and `m3/results/m3-verification.log`.

### `difftest sem` (new)

`crates/difftest/src/semgen.rs` builds programs from randomly parameterized snippets,
each a procedure that prints what it computes:
- pointer aliasing (two pointers to one array element, writes through either, pointers
  passed to procedures);
- slices of arrays and of slices, written through and aliasing the array;
- strings: slicing, comparison, `switch`;
- procedure groups (integer, float, struct, pointer and two-argument overloads);
- named and multiple results with early returns;
- `defer` across `return`, `break`, `continue` and nested blocks;
- evaluation order (each call appends a digit to a global): binary operands, call
  arguments, compound-literal elements, multiple assignment;
- addressable globals modified through pointers;
- struct and array value semantics (copies modified independently);
- integer, float and distinct conversions;
- enums and bit_sets.

Every index is in range by construction and every value is defined. The official compiler
is the oracle.

Across the 330 programs generated so far, each snippet kind appears in 200 or more.

## Defects found and fixed in M3B

Every fix has a regression test. "Latent M2" means the bug was already in the M2 code and
was only exposed by new tests.

1. **ABI: no even-register-pair rounding on Darwin.**
   - `abi.rs` rounded an alignment-16 aggregate to an even register pair (AAPCS64 C.9).
     Apple's convention does not.
   - Found by the ABI corpus: `c_a16` printed "3 7" instead of "13 17".
   - Test: `c_a16_stack` in `tests/odin/abi/abi_aggregates.*`.
2. **Native: a float constant store corrupted its base address** (latent M2).
   - `Store` computed the address into x16 and then materialized the float constant
     through x16.
   - Found by `difftest layout`: native SIGSEGV with a fault address equal to the bits of
     22.75.
   - Fix: materialize the value first.
   - Test: `run/321_m3b_packed_float_store`.
3. **Layout: `union{rawptr}` was 16 bytes instead of 8.**
   - Upstream's maybe-pointer rule (a single pointer-like variant needs no tag) was
     missing.
   - Found by `difftest layout`.
   - Test: `run/322_m3b_maybe_pointer_unions`.
4. **Native: multi-result calls lost a result.**
   - The first result's value was hinted to an argument register that still held the
     unread second result.
   - Found by `difftest oirmem`: 19/200 failures.
   - Fix: no ABI hints for values defined by multi-result calls or `CallResult`.
   - Covered by `oirmem` seeds.
5. **Cranelift: `Unreachable` raised SIGILL**, while official and native raise SIGTRAP.
   - Now `debugtrap`.
   - Tests: `run/319_m3b_bounds_trap`, `run/320_m3b_assert_trap`.
6. **Interpreter:** `fflush(nil)` was not callable; it is now handled by the host.
7. **Diagnostics.**
   - Three positions and two categories differed from official:
     - `&` of a parameter;
     - an unknown field;
     - `len` of an integer;
     - enumerated arrays;
     - runtime string concatenation.
   - Each has a reject or unsupported test.
8. **Silent truncation of large types** (robustness testing, latent since stage G).
   - OIR sizes and offsets are 32-bit, but layouts are `u64`.
   - `x: [1 << 40]u8` became an **8-byte stack slot**, so `x[3] = 1` wrote outside it.
     This was a miscompile.
   - Fixes:
     - layouts above 2^31 − 1 bytes are refused (`LayoutError::TooLarge`, unsupported);
     - array sizes are computed without overflow;
     - a final pass checks every variable's and expression's type.
   - The official compiler wraps instead: it prints negative `size_of` values or fails an
     assertion in its LLVM backend (`m3/robustness-probes/size-overflow/RESULT.txt`).
   - Tests: `unsupported/023_*`, `024_*`, and the layout unit test `size_limit`.
9. **bit_set `+` was rejected.**
   - Upstream allows `+` and `+=` as union.
   - Found while writing benchmark RA5.
   - Test: `run/324_m3b_bit_set_add`. `*`/`/`/`%` now use upstream's messages
     (`reject/m3b_bit_set_mul`).
10. **Robustness diagnostics.** Each now matches official position and category:
    - array counts of 2^60 or more ("Array count too large");
    - negative counts;
    - `#packed` with `#align`;
    - the `#align` position (at the parenthesis);
    - mutually recursive types (reported at the first declared type);
    - bit_set ranges over 128 bits.
11. **Enum-type iteration was misreported.** `for e in Enum` gave a type-mismatch error; it
    is now reported as unsupported.
12. **Frame size: zero-initialized aggregates used two slots** (stack-frame efficiency, not
    correctness).
    - `x: [N]T` zeroed a temporary and copied it, so a 16 MiB array needed a 32 MiB frame.
    - It is now zeroed in place.

## Known deviations of the official compiler (recorded, not reproduced)

1. **Narrow unsigned results** from exported `proc "c"` procedures are not zero-extended
   (found in M2, `docs/M2-PROGRESS.md`).
2. **Small aggregates in `proc "c"` signatures** (non-HFA, at most 8 bytes) are lowered as an
   integer of their own size, where clang uses `i64`.
   - In registers the two agree.
   - On the stack, official packs the aggregate into 1–4 bytes, which shifts every later
     argument.
   - Evidence: `m3/abi-probes/small-agg-stack/`; described in `docs/ABI.md`.
   - Vili follows clang in `Mode::C`.
3. **Sizes above 2^63 bytes** overflow in official (§ defect 8). Vili refuses types above 2
   GiB instead.

## Known divergences from official (Vili behaves differently, on purpose)

- **Recursive types.** Upstream accepts `T :: []T` and some `distinct` forms such as
  `distinct []T`, and rejects others with "Invalid type usage". Vili rejects all of them
  with a cycle error. Recorded rather than reproduced, because upstream's behaviour here is
  irregular.
- **Types larger than 2^31 − 1 bytes** are refused (unsupported). Official accepts them
  behind pointers.
- **bit_set ranges whose width overflows i64** are refused (unsupported). Upstream accepts
  them through the overflow.

## Remaining limitations (refused with an unsupported-feature diagnostic)

| Area | Not yet supported |
|---|---|
| Runtime-dependent (M4) | `context`, dynamic arrays, maps, `any`, `fmt`/`core:` imports, `assert` through the runtime, rune iteration over strings, type info |
| Packages | `import`, other packages, build tags and file tags, target-suffixed files |
| Types | `cstring` variables and results, enumerated arrays, bit_sets over 64 bits, `#soa`, matrices, SIMD, polymorphic types and parameters, procedure types and values, types over 2 GiB, `i128`/`u128` |
| Procedures | Odin variadic procedures, default parameter values, named arguments, nested procedures, indirect calls, `-> !` |
| Statements | `when`, `using`, `or_else`/`or_return`, `for e in Enum`, enum ranges in `case` |
| Globals | non-constant (compound-literal) initializers |

`docs/ABI.md` lists the ABI-level refusals.

## Stage J: benchmarks

The scripts are written and their results are recorded in the M3 report:
- `m3/bench/m3b_timed.sh` runs the M2 suite and the M3A frontend benchmark on the frozen
  M3A build and on the M3B build, then the M3B suite;
- `m3/bench/m3b_bench.py` runs the aggregate workloads A1–A3 and the runtime programs
  RA1–RA5 in `m3/bench/runtime/`.
