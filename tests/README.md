# odinc differential test corpus (M1)

All programs stay inside the language subset in `docs/M1-SUBSET.md` unless their
directory says otherwise. Expected results are never stored in the repository:
the harness builds every program with the pinned official Odin compiler
(`odin build FILE.odin -file -o:none`) and compares its behaviour with odinc's.

## Layout

| Directory | Contents | What the harness checks |
|---|---|---|
| `odin/run/NNN_topic.odin` | Valid subset programs. | stdout and exit status (or terminating signal) must match the official build. |
| `odin/reject/NNN_topic.odin` | Invalid programs, one error each. | Both compilers reject the file. The first reported error must match the official one in line:col and category. |
| `odin/unsupported/NNN_topic.odin` | Valid Odin that uses features outside the M1 subset. | The official compiler accepts the file. odinc must refuse it with an `unsupported` error, never miscompile it. |
| `odin/abi/NAME.odin` + `NAME.c` | C ABI interoperability pairs. | Same as `run/`, after `NAME.c` is compiled to `NAME.o` next to the `.odin` file with `clang -c -O0`. |

## Conventions

- Every file starts with a one-line `//` comment saying what it tests. The first line of a `reject/` file is exactly `// expect-error: <category>`, using a category from the Diagnostics table in `M1-SUBSET.md`. The first line of an `unsupported/` file is exactly `// expect-unsupported`.
- Output goes only through libc (`foreign import libc "system:System"`) using `printf`, `puts`, `putchar` and `exit`. Each program declares only the functions it uses.
- Varargs follow C promotions: `%d` or `%u` for 32-bit and narrower integers and `bool`, `%lld` or `%llu` for 64-bit values (including untyped integer constants, which become `int`), and `%f`, `%e` or `%g` for `f32` and `f64`.
- String literals are never passed as c_varargs. The official compiler passes them as an Odin `string`, which is a pointer plus a length in two vararg slots, not as a `char*`.
- In `run/`, a few files end with `exit(N)`. Files `130`–`132` divide by a runtime zero and are expected to die with SIGTRAP (shell status 133), with buffered stdout lost. No other file traps.
- `110_float_special.odin`, together with the float-to-int lines in `abi/abi_extension.odin`, exercises out-of-range float-to-int conversions. Their results are "observed `-o:none`" behaviour (LLVM poison), not language guarantees.
- `065_for_range_bound_calls.odin` checks how often the official compiler evaluates a range loop's upper bound when that bound is a call. The bound is re-evaluated on every iteration, so this behaviour is kept in its own file.
- ABI pairs use `foreign import abi "NAME.o"`, with the path relative to the `.odin` file. C code calls back into Odin through `@(export)` `proc "c"` procedures that it declares `extern`. Both sides print with libc `printf`, so the ordering of stdout is consistent. Generated `.o` files are not committed.
