# M1 language subset (odinc, subset mode)

This file defines the M1 contract: what odinc accepts, what it must reject, and how the subset compares with the pinned official compiler (`dev-2026-12`, `709b1cf`).

Every program in the subset must be valid Odin. The official compiler must accept it and produce the same stdout and exit status as odinc. Anything outside the subset is rejected with an `unsupported` error and is never silently accepted.

## Program shape

- A single file containing `package main` and a `main :: proc()` with no parameters and no results.
- **Subset mode.** The official `base:runtime` is not compiled. odinc emits a C `main` symbol that calls the Odin `main` and returns 0. There is no `context` setup, allocator, `@(init)`/`@(fini)` or runtime type information.
  - Odin-convention procedures still receive an implicit `context` pointer as their last parameter, but it is always null in subset mode.
  - Subset mode is temporary and documented (decision D8).
- **Foreign imports:**
  - `foreign import NAME "system:System"`, which is libc and is linked implicitly.
  - `foreign import NAME "relative/path.o"` or `.a`, resolved relative to the source file's directory. This is used only by the C ABI tests.
- `foreign NAME { ... }` blocks may contain only procedure declarations with the body `---`:
  - Calling convention `"c"` only.
  - Scalar parameters and results.
  - An optional final `#c_vararg args: ..any` parameter.
- `@(export)` may be applied to a top-level `proc "c"` definition so that C code can call it.

## Types

| Odin | Meaning |
|---|---|
| `int`, `uint`, `uintptr` | 64-bit |
| `i8` `i16` `i32` `i64`, `u8` `u16` `u32` `u64` | Fixed-width integers |
| `byte` | Alias of `u8` |
| `rune` | Distinct 32-bit signed integer type (as upstream: `rune` and `i32` do not mix without conversion) |
| `bool` | 1 byte |
| `f32`, `f64` | IEEE floats |
| `cstring` | Only as a foreign parameter type, or as a string literal passed to one. A string literal passed to a `#c_vararg` parameter is an Odin `string` upstream (pointer and length), so odinc rejects it as `unsupported` |

Type aliases (`My_Int :: i32`) are accepted.

Not in the subset, and rejected as `unsupported`:
- `distinct`, endian-specific integers (`i32le` etc.), `f16`, `i128`, `complex*`, `quaternion*`
- pointers, arrays, slices, `string` values, structs, unions, enums, maps, procedure values

## Declarations

- **Constants**, at package or procedure scope: `N :: 10`, `N : i32 : 10`.
  - Constant expressions are folded with Odin's untyped-constant rules for integers, floats, runes and bools.
  - As upstream (`ExactValue`), integer constants are exact big integers and untyped float constants are exact rationals, rounded once when they get a concrete type. So `0.1 + 0.2 == 0.3` holds for untyped constants, and `x: f64 = 1e310` is a `const-overflow` error.
  - A literal with an exponent but no `.` or `-` (`1e3`, `1e300`) is an untyped *integer*, as upstream.
  - Integer literals are arbitrary precision; bitwise operators on negative constants use infinite two's-complement semantics (libtommath upstream).
  - **Float rounding when a constant gets a float type** (pinned `check_representable_as_constant`, verified by `m2/tools/fp_constants.py` against the official compiler and an exact-rational model):
    - An exact rational (any literal with `.`, and folded float arithmetic) is rounded **once, directly** to `f32` or `f64` (round-half-to-even, subnormals, overflow to infinity is a `const-overflow` error).
    - An *integer* constant given type `f32` is rounded to `f64` first and then to `f32` (upstream `check_update_float_precision`). This double rounding differs from mathematically correct rounding in rare halfway cases (e.g. `x: f32 = 1152921573326323713` (2^60+2^36+1) gives 2^60, correct rounding gives 2^60+2^37). odinc reproduces the official behaviour, compatibility-first; see `tests/odin/run/200_f32_const_rounding.odin` (constants 1001–1002).
    - A folded rational whose numerator or denominator exceeds 65536 bits degrades to `f64`, as upstream (`exact_value_rational_arith_result`).
    - Decimal exponents beyond ±65536 are a syntax error ("Invalid float literal"), as upstream.
  - odinc limit: constant left shifts by more than 65536 bits are `unsupported` (never computed wrongly).
- **Variables:** `x := e`, `x: T = e`, `x: T` (zero-initialised), `a, b := e1, e2`.
- **Global variables:** `g: T = <constant>` or `g: T` at package scope.
- **Procedures:**
  - `name :: proc(params) -> T { ... }` with at most one unnamed result.
  - Parameters may be grouped (`a, b: i32`).
  - Recursion and mutual recursion are supported.
  - Calling convention is `"odin"` (the default) or `"c"`.

## Statements

- Expression statements (calls only); `_ = expr`.
- Assignments:
  - `=` and the compound forms `+= -= *= /= %= %%= &= |= ~= &~= <<= >>=`
  - Parallel assignment `a, b = b, a`. All right-hand sides are evaluated left to right before any store.
- `if` / `else if` / `else`, with an optional init statement (`if x := f(); x > 0 {}`).
- `for`:
  - C-style `for init; cond; post {}`, `for cond {}` and `for {}`
  - `for i in a..<b {}` and `for i in a..=b {}` (integer ranges)
- `switch`:
  - Optional init statement and optional tag.
  - Multiple values per case, range cases `a..<b` and `a..=b`, a default `case:`, and `fallthrough`.
- `break` and `continue`, optionally with a label (`outer: for ...`). Labelled `if` statements and blocks accept `break label` only.
- `fallthrough` in the last case of a switch is accepted and leaves the switch (as upstream).
- `return`, and blocks `{ ... }`.

## Expressions

- **Literals:** integers (decimal, `0x`, `0o`, `0b`, `_` separators), floats, runes, `true`/`false`, and string literals where a `cstring` is expected.
- **Binary operators:** `+ - * / % %% & | ~ &~ << >>`, `== != < <= > >=`, `&& ||` (short-circuit).
- **Unary operators:** `- + ~ !`.
- **Ternaries:** `c ? a : b` and `a if c else b`.
- **Conversions:** `T(x)` and `cast(T)x` between the scalar types above.
- Calls to procedures and foreign procedures.

## Semantics (verified against the official compiler at `-o:none` on arm64 macOS)

- **Integer arithmetic wraps** (two's complement).
- **Division and remainder by zero** trap with SIGTRAP, so the shell sees exit status 133 and buffered stdout is lost.
  - `MIN / -1` = `MIN` and `MIN % -1` = `0`.
  - `%` truncates; `%%` is floored, computed as `((a % b) + b) % b`.
- **Shifts.** The shift amount must be unsigned.
  - `x << n` and unsigned `x >> n` give `0` when `n ≥ bits`.
  - Signed `x >> n` with `n ≥ bits` gives `0` or `-1` (the sign fill).
- **Float → integer conversion** saturates, then truncates to the target width. NaN gives 0.
  - From `f32` to a target of 32 bits or fewer, it saturates at 32 bits (signed or unsigned according to the target); otherwise at 64 bits.
  - For example, `i32(f64(4e9)) == -294967296`, `i32(f32(4e9)) == 2147483647`, `i8(f32(4e9)) == -1` and `u8(300.0) == 44`.
  - This matches the observed `-o:none` LLVM lowering. LLVM itself treats these inputs as poison, so this is observed behaviour, not a language guarantee.
- **Evaluation order** is left to right: operands, call arguments, and parallel assignment right-hand sides. In a compound assignment `x op= e`, `e` is evaluated before `x` is loaded.
- **Range loops** (`lb_build_range_interval`): the lower bound is evaluated once and the upper bound before every iteration; `a..=b` stops without incrementing past `b`. A constant empty range is rejected ("Invalid interval range").
- **Untyped non-constant shifts** such as `1 << n` take their type from context (`w: i32 = 1 << n`); in a float context they are an error, as upstream.
- **C variadic arguments** follow C's default promotions:
  - integers narrower than 32 bits and `bool` → 32 bits, extended by signedness;
  - `f32` → `f64`;
  - untyped integer constants → `int`, untyped floats → `f64`.

## Diagnostics

Errors use the official format, `path(line:col) Error: message`, with 1-based line and column numbers. Compatibility is judged on position and category, not wording (decision D10).

| Category | Typical case |
|---|---|
| `syntax` | Malformed input |
| `undeclared` | Unknown identifier |
| `redeclared` | Name declared twice in one scope |
| `type-mismatch` | Mixed operand types, wrong assignment type |
| `const-overflow` | Constant does not fit its type |
| `arg-count` | Wrong number of call arguments |
| `not-assignable` | Assignment to a constant or procedure |
| `missing-return` | Procedure with a result can fall off the end |
| `invalid-op` | Operator not valid for its operand type |
| `shift-signed` | Shift amount is not unsigned |
| `div-by-zero-const` | Constant division by zero |
| `branch` | `break`/`continue`/`fallthrough` outside a valid context |
| `unsupported` | Valid Odin outside the M1 subset (odinc only), and odinc's own limits: nesting deeper than 1000 statements/unary operators, or expression trees taller than 4000 |
