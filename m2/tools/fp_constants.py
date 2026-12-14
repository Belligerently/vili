#!/usr/bin/env python3
"""Floating-point constant rounding oracle (M1 review item 6.1).

Generates Odin programs whose constants sit at IEEE-754 rounding boundaries, computes the
expected values independently (exact rational arithmetic with `fractions.Fraction`,
round-half-to-even written out here, no use of the platform's float conversion), and
compares three implementations against that model:

    official odin build -o:none     odinc build (native)     odinc interp

Run from the project root:  python3 -I m2/tools/fp_constants.py [--write-corpus]

`--write-corpus` (re)writes tests/odin/run/200_f32_const_rounding.odin and
201_f64_const_rounding.odin, the generated programs that the regular difftest corpus then
checks against the official compiler on every run.

Model of the pinned compiler (dev-2026-12, verified in src/check_expr.cpp and
src/big_rat.cpp, see docs/M1-SUBSET.md):
  * a decimal literal with '.' is an exact rational; given type f32/f64 it is rounded ONCE,
    directly to that format (big_rat_to_float with 23/127 or 52/1023);
  * an integer constant given type f32 is converted big-int -> f64 (correctly rounded) and
    then f64 -> f32: it is rounded TWICE (check_update_float_precision);
  * a result that overflows to infinity is a compile error.
"""
import os
import re
import subprocess
import sys
from fractions import Fraction as F

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
ODIN = os.path.join(ROOT, "third_party", "odin-release", "odin-macos-arm64-nightly+2026-12-01", "odin")
ODINC = os.path.join(ROOT, "target", "release", "vili")  # the compiler binary (named odinc before the Vili rename; result labels keep "odinc" so new runs stay comparable with the recorded data)
WORK = os.path.join(ROOT, "work", "fp_constants")

FMT = {"f32": (24, -126, 127), "f64": (53, -1022, 1023)}  # precision, emin, emax


def round_to(x: F, fmt: str):
    """Correctly rounded (ties-to-even) value of x in format fmt; None means overflow."""
    p, emin, emax = FMT[fmt]
    if x == 0:
        return F(0)
    sign = -1 if x < 0 else 1
    a = abs(x)
    # exponent e with 2^e <= a < 2^(e+1)
    e = a.numerator.bit_length() - a.denominator.bit_length()
    if F(2) ** e > a:
        e -= 1
    while F(2) ** (e + 1) <= a:
        e += 1
    e = max(e, emin)  # subnormals share the minimum exponent's quantum
    quantum = F(2) ** (e - p + 1)
    q, r = divmod(a / quantum, 1)
    q = int(q)
    if r > F(1, 2) or (r == F(1, 2) and q % 2 == 1):
        q += 1
    v = q * quantum
    if v >= F(2) ** (emax + 1):
        return None
    return sign * v


def dec(x: F) -> str:
    """Exact decimal literal for a dyadic rational (always terminates)."""
    sign = "-" if x < 0 else ""
    x = abs(x)
    ip, fp = divmod(x, 1)
    digits = []
    while fp:
        fp *= 10
        d, fp = divmod(fp, 1)
        digits.append(str(int(d)))
    return f"{sign}{int(ip)}.{''.join(digits) or '0'}"


def next_up(v: F, fmt: str) -> F:
    p, emin, emax = FMT[fmt]
    if v == 0:
        return F(2) ** (emin - p + 1)
    e = v.numerator.bit_length() - v.denominator.bit_length()
    if F(2) ** e > v:
        e -= 1
    e = max(e, emin)
    return v + F(2) ** (e - p + 1)


def cases(fmt: str):
    """(label, literal text, exact value or None if the literal is an integer expression)."""
    p, emin, emax = FMT[fmt]
    out = []
    ulp_min = F(2) ** (emin - p + 1)
    anchors = [
        ("one", F(1)),
        ("1.5", F(3, 2)),
        ("odd mantissa", F(1) + F(2) ** (1 - p)),
        ("1/3-ish", round_to(F(1, 3), fmt)),
        ("large", round_to(F(10) ** (30 if fmt == "f32" else 300), fmt)),
        ("min normal", F(2) ** emin),
        ("max subnormal", F(2) ** emin - ulp_min),
        ("min subnormal", ulp_min),
        ("mid subnormal", ulp_min * 12345),
    ]
    # Extra bits far below an f64 ulp: rounding the literal to f64 first would land exactly
    # on the f32 halfway point and lose the direction (the double-rounding trap).
    tiny_rel = F(2) ** -80
    for name, v in anchors:
        nxt = next_up(v, fmt)
        half = (v + nxt) / 2
        tiny = half * tiny_rel
        for lab, lit in [("below half", half - tiny), ("at half", half), ("above half", half + tiny)]:
            out.append((f"{name} {lab}", dec(lit), lit))
            out.append((f"-({name} {lab})", dec(-lit), -lit))
    maxf = (F(2) ** p - 1) * F(2) ** (emax - p + 1)
    ovf_half = maxf + F(2) ** (emax - p)  # halfway between max and 2^(emax+1)
    out.append(("max finite", dec(maxf), maxf))
    out.append(("just below overflow half", dec(ovf_half - ovf_half * tiny_rel), ovf_half - ovf_half * tiny_rel))
    out.append(("-just below overflow half", dec(-(ovf_half - ovf_half * tiny_rel)), -(ovf_half - ovf_half * tiny_rel)))
    out.append(("underflow to zero", dec(ulp_min / 2 - ulp_min * tiny_rel), ulp_min / 2 - ulp_min * tiny_rel))
    out.append(("underflow tie to zero", dec(ulp_min / 2), ulp_min / 2))
    out.append(("underflow rounds up", dec(ulp_min / 2 + ulp_min * tiny_rel), ulp_min / 2 + ulp_min * tiny_rel))
    out.append(("near zero 1e-60", "1.0e-60", F(1, 10**60)))
    out.append(("0.1", "0.1", F(1, 10)))
    out.append(("1e-45 (f32 subnormal range)", "1.0e-45", F(1, 10**45)))
    # Constants produced by arithmetic: folded exactly, rounded once at the end.
    out.append(("0.1 + 0.2", "0.1 + 0.2", F(3, 10)))
    out.append(("1.0 / 3.0", "1.0 / 3.0", F(1, 3)))
    out.append(("(2^-30 tie) as sum", "1.0 + 0.5 * 0.000000059604644775390625", F(1) + F(1, 2) * F(2) ** -24))
    out.append(("1e30 * 1e-31", "1.0e30 * 1.0e-31", F(1, 10)))
    return out


def int_cases_f32():
    """Integer constants given type f32: the pinned compiler rounds via f64 (twice)."""
    def model(n):
        return round_to(round_to(F(n), "f64"), "f32")
    ns = [
        ("2^24+1 (tie)", 2**24 + 1),
        ("2^60+2^36+1 (double-rounding trap)", 2**60 + 2**36 + 1),
        ("-(2^60+2^36+1)", -(2**60 + 2**36 + 1)),
        ("2^60+2^36+2^9 (above f64 grid)", 2**60 + 2**36 + 2**9),
        ("16777217 * 3", 16777217 * 3),
    ]
    return [(lab, str(n) if n >= 0 else f"({n})", F(n), model(n)) for lab, n in ns]


def program(fmt: str):
    lines = [
        f"// Generated by m2/tools/fp_constants.py: {fmt} constants at IEEE-754 rounding boundaries.",
        "// Expected values: exact rational rounding (see the tool); compared with the official compiler.",
        "package main", "", 'foreign import libc "system:System"', "foreign libc {",
        '\tprintf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---', "}", "", "main :: proc() {",
    ]
    expect = []
    for i, (label, lit, exact) in enumerate(cases(fmt)):
        v = round_to(exact, fmt)
        if v is None:
            continue  # overflow cases live in tests/odin/reject
        lines.append(f"\tc{i}: {fmt} = {lit} // {label}")
        lines.append(f'\tprintf("{i} %a\\n", f64(c{i}))')
        expect.append((i, label, v, v))
    if fmt == "f32":
        for j, (label, lit, exact, model) in enumerate(int_cases_f32()):
            k = 1000 + j
            lines.append(f"\tc{k}: f32 = {lit} // integer: {label}")
            lines.append(f'\tprintf("{k} %a\\n", f64(c{k}))')
            expect.append((k, "integer " + label, round_to(exact, "f32"), model))
    lines.append("}")
    return "\n".join(lines) + "\n", expect


def parse_out(text):
    res = {}
    for line in text.splitlines():
        k, v = line.split(" ", 1)
        res[int(k)] = F(float.fromhex(v)) if v.strip() not in ("0x0p+0", "-0x0p+0") else F(0)
    return res


def run(cmd):
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode != 0:
        raise SystemExit(f"{' '.join(cmd)} failed:\n{r.stdout}{r.stderr}")
    return r.stdout


def main():
    os.makedirs(WORK, exist_ok=True)
    write = "--write-corpus" in sys.argv
    total_bad = 0
    for fmt, corpus_name in [("f32", "200_f32_const_rounding.odin"), ("f64", "201_f64_const_rounding.odin")]:
        src, expect = program(fmt)
        path = os.path.join(WORK, corpus_name)
        with open(path, "w") as f:
            f.write(src)
        if write:
            with open(os.path.join(ROOT, "tests", "odin", "run", corpus_name), "w") as f:
                f.write(src)
        run([ODIN, "build", path, "-file", "-o:none", f"-out:{path}.ref"])
        run([ODINC, "build", path, "-o", f"{path}.ours"])
        outs = {"official": parse_out(run([f"{path}.ref"])), "odinc native": parse_out(run([f"{path}.ours"])),
                "odinc interp": parse_out(run([ODINC, "interp", path]))}
        bad = 0
        differs_from_math = []
        for k, label, correct, model in expect:
            for who, o in outs.items():
                if o.get(k) != model:
                    bad += 1
                    print(f"  MISMATCH {fmt} #{k} {label}: {who} {float(o.get(k, F(0))).hex()} expected {float(model).hex()}")
            if correct != model:
                differs_from_math.append((k, label, correct, model))
        print(f"{fmt}: {len(expect)} constants, {bad} mismatches against the model "
              f"(all three implementations checked)")
        for k, label, correct, model in differs_from_math:
            print(f"  note: #{k} {label}: pinned compiler gives {float(model).hex()}, "
                  f"correct rounding would give {float(correct).hex()}")
        total_bad += bad
    sys.exit(1 if total_bad else 0)


if __name__ == "__main__":
    main()
