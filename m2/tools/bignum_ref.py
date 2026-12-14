#!/usr/bin/env python3
"""Big-integer / rational constant folding vs an independent reference (M1 review item 6.2).

Generates programs full of random untyped constant expressions (huge literals, signed
arithmetic, truncated and floored division/remainder, shifts, bitwise ops on negative
values, rationals) and checks odinc's folded values against
  * Python's arbitrary-precision `int` and `fractions.Fraction` (independent implementation), and
  * the official compiler (`odin build -o:none`).
Dev-only: nothing here is a dependency of the compiler.

    python3 -I m2/tools/bignum_ref.py [N_PROGRAMS] [SEED]
"""
import os
import random
import subprocess
import sys
from fractions import Fraction as F

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fp_constants import ODIN, ODINC, round_to  # noqa: E402

WORK = os.path.join(os.path.dirname(ODINC), "..", "..", "work", "bignum_ref")
P = 1_000_000_007


def tdiv(a, b):  # truncated division, as Odin's `/` on integers
    q = abs(a) // abs(b)
    return q if (a < 0) == (b < 0) else -q


def gen_int(rng, depth):
    """Returns (source text, exact int value)."""
    if depth == 0 or rng.random() < 0.25:
        k = rng.choice([1, 3, 18, 19, 20, 40, 80, 200])
        v = rng.randrange(10 ** k)
        if rng.random() < 0.2:
            return f"0x{v:x}", v
        return str(v), v
    op = rng.choice(["+", "-", "*", "/", "%", "%%", "neg", "<<", ">>", "&", "|", "~", "&~"])
    if op == "neg":
        s, v = gen_int(rng, depth - 1)
        return f"(-{s})", -v
    if op in ("<<", ">>"):
        s, v = gen_int(rng, depth - 1)
        k = rng.randrange(0, 130)
        return (f"({s} << {k})", v << k) if op == "<<" else (f"({s} >> {k})", v >> k)
    a, x = gen_int(rng, depth - 1)
    b, y = gen_int(rng, depth - 1)
    if op in ("/", "%", "%%") and y == 0:
        b, y = f"({b} + 1)", y + 1
    v = {
        "+": lambda: x + y, "-": lambda: x - y, "*": lambda: x * y,
        "/": lambda: tdiv(x, y), "%": lambda: x - tdiv(x, y) * y,
        "%%": lambda: x % y if y > 0 else -((-x) % (-y)),
        "&": lambda: x & y, "|": lambda: x | y, "~": lambda: x ^ y, "&~": lambda: x & ~y,
    }[op]()
    if abs(v) > 1 << 4000:  # keep magnitudes bounded (upstream limits are much larger)
        return a, x
    return f"({a} {op} {b})", v


def gen_float(rng, depth):
    if depth == 0 or rng.random() < 0.3:
        m = rng.randrange(1, 10 ** rng.choice([1, 5, 17, 30]))
        e = rng.randrange(-60, 60)
        return f"{m}.0e{e}", F(m) * F(10) ** e
    op = rng.choice("+-*/")
    a, x = gen_float(rng, depth - 1)
    b, y = gen_float(rng, depth - 1)
    if op == "/" and y == 0:
        return a, x
    v = {"+": x + y, "-": x - y, "*": x * y, "/": x / y if y else x}[op]
    return f"({a} {op} {b})", v


def program(rng, n):
    lines = ["package main", 'foreign import libc "system:System"',
             'foreign libc { printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 --- }']
    expect = []
    for i in range(n):
        if i % 3 == 2:
            s, v = gen_float(rng, 4)
            r = round_to(v, "f64")
            if r is None:
                continue
            lines.append(f"F{i} :: {s}")
            expect.append((i, "f", r))
        else:
            s, v = gen_int(rng, 5)
            lines.append(f"I{i} :: {s}")
            expect.append((i, "i", v - tdiv(v, P) * P))
    lines.append("main :: proc() {")
    for i, kind, _ in expect:
        if kind == "i":
            lines.append(f'\tprintf("{i} %lld\\n", i64(I{i} % {P}))')
        else:
            lines.append(f'\tprintf("{i} %a\\n", f64(F{i}))')
    lines.append("}")
    return "\n".join(lines) + "\n", expect


def run(cmd):
    r = subprocess.run(cmd, capture_output=True, text=True)
    return r.returncode, r.stdout + r.stderr


def main():
    n_prog = int(sys.argv[1]) if len(sys.argv) > 1 else 20
    seed = int(sys.argv[2]) if len(sys.argv) > 2 else 1
    os.makedirs(WORK, exist_ok=True)
    bad = checked = 0
    for k in range(n_prog):
        rng = random.Random(seed * 1_000_003 + k)
        src, expect = program(rng, 30)
        path = os.path.join(WORK, f"p{seed}_{k}.odin")
        with open(path, "w") as f:
            f.write(src)
        outs = {}
        rc, out = run([ODIN, "build", path, "-file", "-o:none", f"-out:{path}.ref"])
        outs["official"] = run([f"{path}.ref"])[1] if rc == 0 else f"BUILD FAILED {out}"
        outs["odinc interp"] = run([ODINC, "interp", path])[1]
        for who, text in outs.items():
            got = {}
            for line in text.splitlines():
                parts = line.split(" ", 1)
                if len(parts) == 2 and parts[0].isdigit():
                    got[int(parts[0])] = parts[1]
            for i, kind, want in expect:
                checked += 1
                g = got.get(i)
                ok = g is not None and (int(g) == want if kind == "i" else F(float.fromhex(g)) == want)
                if not ok:
                    bad += 1
                    print(f"MISMATCH {path} #{i} {who}: got {g!r} want {want if kind == 'i' else float(want).hex()}")
                    if bad > 20:
                        sys.exit(1)
    print(f"bignum_ref: {n_prog} programs, {checked} value checks (official + odinc vs Python), {bad} mismatches")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
