"""M5.5 hardening: the nesting limit (100 levels of syntax tree, upstream
PARSER_MAX_NESTING_DEPTH). For each shape, the deepest N that the official compiler and Vili
accept with `check`; the two must be equal.

    python3 -I m5.5/scripts/nesting_probe.py [SHAPE...]
"""
import os, subprocess, sys, tempfile
R = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
O = os.environ.get("ODIN", R + "/third_party/odin-release/odin-macos-arm64-nightly+2026-12-01/odin")
V = os.environ.get("VILI", R + "/target/release/vili")
D = tempfile.mkdtemp(prefix="vili-nesting-")

def wrap(body, pre=""):
    return f"package main\n{pre}\nmain :: proc() {{\n\ta := 1\n\t_ = a\n{body}\n}}\n"

def nested(open_, close_, inner, n):
    return open_ * n + inner + close_ * n

SHAPES = {
    "binary_chain": lambda n: wrap("\tx := " + " + ".join(["a"] * n) + "\n\t_ = x"),
    "parens": lambda n: wrap("\tx := " + nested("(", ")", "a", n) + "\n\t_ = x"),
    "calls": lambda n: wrap("\tx := " + nested("f(", ")", "a", n) + "\n\t_ = x", "f :: proc(x: int) -> int { return x }"),
    "unary": lambda n: wrap("\tx := " + "~ " * n + "a\n\t_ = x"),
    "compound": lambda n: wrap("\tx := " + nested("[]any{", "}", "1", n) + "\n\t_ = x"),
    "blocks": lambda n: wrap("\t" + nested("{ ", " }", "a = 2", n)),
    "ifs": lambda n: wrap("\t" + nested("if a > 0 { ", " }", "a = 2", n)),
    "else_if": lambda n: wrap("\tif a == 0 { a = 1 }" + "".join(f" else if a == {i+1} {{ a = 1 }}" for i in range(n)) + " else { a = 3 }"),
    "fors": lambda n: wrap("\t" + nested("for _ in 0..<1 { ", " }", "a = 2", n)),
    "switches": lambda n: wrap("\t" + nested("switch a { case 1: ", " }", "a = 2", n)),
    "selectors": lambda n: wrap("\ts: ^S\n\tif s != nil { x := s" + ".s" * n + "; _ = x }", "S :: struct { s: ^S }"),
    "pointer_type": lambda n: wrap("\tp: " + "^" * n + "int\n\t_ = p"),
    "proc_lits": lambda n: wrap("\t" + nested("_ = proc() { ", " }", "b := 1; _ = b", n)),
    "ternary": lambda n: wrap("\tx := " + "a == 1 ? 1 : " * n + "0\n\t_ = x"),
    "index_chain": lambda n: wrap("\tm: " + "[1]" * n + "int\n\tx := m" + "[0]" * n + "\n\t_ = x"),
    "chain_in_blocks": lambda n: wrap("\t" + nested("{ ", " }", "x := " + " + ".join(["a"] * n) + "; _ = x", 10)),
    "when_else": lambda n: wrap("\twhen ODIN_OS == .Windows { a = 1 }" + "".join(f" else when ODIN_OS == .Linux {{ a = {i} }}" for i in range(n)) + " else { a = 3 }"),
}

def ok(cmd, src):
    p = os.path.join(D, "t.odin")
    open(p, "w").write(src)
    r = subprocess.run([cmd, "check", p, "-file"], capture_output=True, text=True, cwd=D)
    out = r.stdout + r.stderr
    if "nested too deeply" in out or "nesting deeper" in out:
        return False
    if r.returncode != 0:
        return "error: " + out.strip().splitlines()[0][-150:]
    return True

def threshold(cmd, f):
    # largest n accepted, scanning down from 130 (accept is monotone in n)
    lo, hi = 1, 140
    if ok(cmd, f(lo)) is not True:
        return f"fails at 1: {ok(cmd, f(lo))}"
    while lo < hi:
        mid = (lo + hi + 1) // 2
        r = ok(cmd, f(mid))
        if r is True:
            lo = mid
        elif r is False:
            hi = mid - 1
        else:
            return f"n={mid}: {r}"
    return lo

only = sys.argv[1:]
bad = 0
for name, f in SHAPES.items():
    if only and name not in only:
        continue
    a, b = threshold(O, f), threshold(V, f)
    flag = "" if a == b else "   <-- DIFFERENT"
    bad += a != b
    print(f"{name:16} official {a}  vili {b}{flag}", flush=True)
print("differences:", bad)
