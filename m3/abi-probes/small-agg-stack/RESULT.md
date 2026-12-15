# Small aggregates on the stack in `proc "c"` calls (found by `difftest abi`, M3B)

`probe.odin` and `probe_c.c` make the same call:
`take(i64 x8, p: i8, s: struct{i8}, q: i8, t: struct{u8, i16})`. The eight `i64` arguments
fill x0–x7, so `p`, `s`, `q` and `t` go on the stack.

| | `s` (1 byte) | `t` (4 bytes) | stack layout |
|---|---|---|---|
| clang (`probe_c.ll`, `probe_c.s`) | `i64` | `i64` | p@0, s@8, q@16, t@24 |
| official dev-2026-12 (`official-probe.ll`) | `i8` | `i32` | p@0, s@1, q@2, t@4 |

Reproduce the official IR:

    odin build probe.odin -file -o:none -build-mode:llvm-ir -out:<dir>

Reproduce clang's:

    clang -O1 -S -emit-llvm -arch arm64 probe_c.c

The official compiler applies its Odin-convention lowering (`lbAbiArm64::compute_arg_types`,
which uses an integer of the aggregate's size) to `proc "c"` signatures as well. This places
small aggregates differently from clang once they spill to the stack. It also shifts the
arguments that follow them. In registers both agree, so the difference shows only after
eight integer-class arguments.

Vili's `Mode::C` follows clang; `Mode::Odin` follows the official compiler. This is recorded
as an official-compiler deviation in docs/ABI.md. `difftest abi` tolerates it for the official
build only: checks whose argument is placed on the stack at or after such an aggregate.
