#!/usr/bin/env python3
"""Deterministic synthetic Odin project generator for M0 benchmarks.

Design goals (approved M0 methodology, section 15.0):
  * All generated code is reachable from `main` (no dead-code elimination by
    Odin's minimum-dependency set).
  * All results feed a checksum printed at exit, and every computation depends
    on runtime input (argument count and argument bytes), so neither the Odin
    checker's constant evaluation nor LLVM can fold the work away.
  * The call graph is a DAG with bounded fan-out (inner procs call only leaf
    procs), so runtime stays linear in program size.
  * Exercises: packages/imports, structs, enums + switch, parametric
    polymorphism (one instantiation per package-distinct type), multiple
    return values, defer, fixed arrays, slices, loops, bit ops, wrapping u64.
  * Edit hooks (marker comments) for incremental-edit scenarios e3/e4/e5.

Usage: gen_synthetic.py OUT_DIR --packages N --procs P [--seed S]
Writes OUT_DIR/main.odin, OUT_DIR/common/, OUT_DIR/p0000/ ..., and
OUT_DIR/manifest.json with counts.
"""
import argparse
import json
import os
import random


def gen_common(d):
    return """package common

SCALE :: 3 // EDIT_E5

Kind :: enum u8 { Alpha, Beta, Gamma, Delta }

State :: struct {
\tacc:   u64,
\tsteps: u64,
\thist:  [8]u64,
\tkind:  Kind,
}

mix :: proc "contextless" (a, b: u64) -> u64 {
\tx := a ~ (b * 0x9E3779B97F4A7C15)
\tx ~= x >> 29
\tx *= 0xBF58476D1CE4E5B9
\tx ~= x >> 32
\treturn x + SCALE
}

// Parametric procedure: instantiated once per distinct package type.
fold :: proc "contextless" (xs: []$T, seed: T) -> T {
\tr := seed
\tfor x, i in xs {
\t\tr = (r ~ x) * T(i + 3) + T(SCALE)
\t}
\treturn r
}

split :: proc "contextless" (x: u64) -> (lo: u64, hi: u64) {
\treturn x & 0xFFFF_FFFF, x >> 32
}

record :: proc "contextless" (s: ^State, v: u64) {
\ts.hist[s.steps & 7] = v
\ts.steps += 1
\ts.acc = mix(s.acc, v)
}
"""


def gen_package(idx, procs, deps, rng):
    name = f"p{idx:04d}"
    lines = [f"package {name}", "", 'import "../common"']
    for dep in deps:
        lines.append(f'import "../p{dep:04d}"')
    lines += ["", f"Val :: distinct u64", "",
              f"Rec :: struct {{ a: u64, b: u32, c: [4]u16, k: common.Kind }}", ""]
    n_leaf = max(2, procs // 2)
    n_inner = procs - n_leaf
    leaves = [f"leaf_{i}" for i in range(n_leaf)]
    # Leaf procedures: no calls except common helpers; exported so dependents can call them.
    for i in range(n_leaf):
        k1, k2, k3 = rng.randrange(1, 1 << 30), rng.randrange(1, 64), rng.randrange(1, 1 << 20)
        edit = "  // EDIT_E3" if (idx == 0 and i == 0) else ""
        sig = "(x: u64, s: ^common.State) -> u64"
        e4 = " // EDIT_E4" if (idx == 0 and i == 1) else ""
        lines += [
            f"leaf_{i} :: proc{sig} {{{e4}",
            f"\tr := Rec{{a = x ~ {k1}, b = u32(x >> {k2 % 31 + 1}), k = common.Kind(x & 3)}}",
            f"\tr.c[x & 3] = u16(x * {k3 % 65000 + 1}){edit}",
            "\tlo, hi := common.split(r.a)",
            "\tv: u64",
            "\tswitch r.k {",
            f"\tcase .Alpha: v = lo * {rng.randrange(3, 99)} + hi",
            f"\tcase .Beta:  v = (lo ~ hi) << {rng.randrange(1, 13)}",
            f"\tcase .Gamma: v = lo + hi * {rng.randrange(3, 99)} + u64(r.b)",
            f"\tcase .Delta: v = common.mix(lo, hi) + u64(r.c[x & 3])",
            "\t}",
            f"\tfor j in 0..<(x & 7) + 1 {{ v = v * {rng.randrange(3, 1 << 16) | 1} + u64(j) }}",
            "\tcommon.record(s, v)",
            "\treturn v",
            "}", "",
        ]
    # Inner procedures: call up to 3 leaf procs (own or dependency packages).
    for i in range(n_inner):
        callees = []
        for _ in range(rng.randrange(1, 4)):
            if deps and rng.random() < 0.4:
                dep = rng.choice(deps)
                callees.append(f"p{dep:04d}.leaf_{rng.randrange(0, 2)}")
            else:
                callees.append(rng.choice(leaves))
        body = [
            f"inner_{i} :: proc(x: u64, s: ^common.State) -> u64 {{",
            "\tbuf: [16]Val",
            "\tdefer common.record(s, u64(buf[0]))",
            "\tacc := x",
        ]
        for j, c in enumerate(callees):
            body.append(f"\tacc = common.mix(acc, {c}(acc + {j}, s))")
        body += [
            "\tfor k in 0..<len(buf) { buf[k] = Val(acc >> uint(k & 31)) + Val(k) }",
            f"\tf := common.fold(buf[:(x & 15) + 1], Val({rng.randrange(1, 1 << 30)}))",
            "\treturn acc ~ u64(f)",
            "}", "",
        ]
        lines += body
    # Entry: calls every proc in the package (keeps everything reachable).
    lines += ["entry :: proc(x: u64, s: ^common.State) -> u64 {", "\tacc := x"]
    for i in range(n_leaf):
        lines.append(f"\tacc = common.mix(acc, leaf_{i}(acc, s))")
    for i in range(n_inner):
        lines.append(f"\tacc = common.mix(acc, inner_{i}(acc, s))")
    lines += ["\treturn acc", "}", ""]
    return name, "\n".join(lines), n_leaf + n_inner + 1


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("out")
    ap.add_argument("--packages", type=int, required=True)
    ap.add_argument("--procs", type=int, required=True)
    ap.add_argument("--seed", type=int, default=20261213)
    a = ap.parse_args()
    rng = random.Random(a.seed)
    os.makedirs(os.path.join(a.out, "common"), exist_ok=True)
    with open(os.path.join(a.out, "common", "common.odin"), "w") as f:
        f.write(gen_common(a.out))
    total_procs = 0
    total_lines = 0
    for idx in range(a.packages):
        deps = sorted(rng.sample(range(idx), min(3, idx))) if idx else []
        name, src, n = gen_package(idx, a.procs, deps, rng)
        os.makedirs(os.path.join(a.out, name), exist_ok=True)
        with open(os.path.join(a.out, name, f"{name}.odin"), "w") as f:
            f.write(src)
        total_procs += n
        total_lines += src.count("\n") + 1
    m = ["package main", "", 'import "core:fmt"', 'import "core:os"', 'import "common"']
    m += [f'import "p{i:04d}"' for i in range(a.packages)]
    m += ["", "main :: proc() {",
          "\t// Runtime-dependent input: argument count and argument bytes.",
          "\tseed := u64(len(os.args)) * 0x100000001B3",
          "\tfor arg in os.args[1:] { for c in transmute([]u8)arg { seed = seed * 31 + u64(c) } }",
          "\ts: common.State",
          "\tacc := seed"]
    m += [f"\tacc = common.mix(acc, p{i:04d}.entry(acc, &s))" for i in range(a.packages)]
    m += ["\tfmt.printf(\"checksum=%x steps=%d acc=%x\\n\", acc, s.steps, s.acc)", "}", ""]
    with open(os.path.join(a.out, "main.odin"), "w") as f:
        f.write("\n".join(m))
    total_lines += len(m) + gen_common("").count("\n")
    manifest = {"packages": a.packages, "procs_per_package": a.procs, "seed": a.seed,
                "generated_procs": total_procs, "generated_lines": total_lines,
                "edit_hooks": {"e3": "p0000/p0000.odin EDIT_E3 (leaf body)",
                               "e4": "p0000/p0000.odin EDIT_E4 (exported signature)",
                               "e5": "common/common.odin EDIT_E5 (widely imported constant)"}}
    with open(os.path.join(a.out, "manifest.json"), "w") as f:
        json.dump(manifest, f, indent=2)
    print(json.dumps(manifest))


if __name__ == "__main__":
    main()
