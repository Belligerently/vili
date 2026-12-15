#!/usr/bin/env python3
"""M3A deterministic comparison: two Vili builds on the M2 benchmark matrix, by counts.

    python3 -I m3/bench/counts.py OLD_DIR NEW_DIR OUT_DIR [--reps N]

OLD_DIR and NEW_DIR each contain `vili` and `difftest` (for M3A: work/baseline-bin, the
frozen M2 build, and the M3A release build). Unlike m2/bench/bench.py this measures no wall
time, so it is valid on battery power and under background load:
  * backend (`difftest bench KIND SIZE 1 BACKEND REPS`): retired instructions (median of
    REPS in-process repetitions), bytes and calls allocated, object and text bytes, for
    every M2 kind at 10k/100k/1M OIR instructions, the M1 synthetic programs S3-S5 and
    every backend (native, native-baseline, cranelift);
  * frontend (`difftest frontend FILE REPS`): instructions and allocations per phase;
  * peak RSS of `vili check` and `vili build --backend native` (/usr/bin/time -l; the
    smaller of two runs).
Every raw JSON line is kept in OUT_DIR/raw.jsonl; OUT_DIR/counts.md has the tables.
Correctness of the same workloads is checked separately (`difftest bench-check`).
"""
import json
import os
import re
import subprocess
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
args = [a for a in sys.argv[1:] if not a.startswith("--")]
if len(args) != 3:
    sys.exit(__doc__)
OLD, NEW, OUT = (os.path.abspath(a) for a in args)
REPS = int(sys.argv[sys.argv.index("--reps") + 1]) if "--reps" in sys.argv else 3
KINDS = ["small", "large", "branch", "arith", "float", "call", "pressure"]
SIZES = [10_000, 100_000, 1_000_000]
BACKENDS = ["native", "native-baseline", "cranelift"]
SYNTH = [os.path.join("work", "m1bench", f) for f in ("S3_synth_1k.odin", "S4_synth_10k.odin", "S5_synth_100k.odin")]
os.makedirs(OUT, exist_ok=True)
raw = open(os.path.join(OUT, "raw.jsonl"), "w")


def jrun(cmd):
    r = subprocess.run(cmd, capture_output=True, text=True, cwd=ROOT)
    if r.returncode != 0:
        sys.exit(f"failed: {' '.join(cmd)}\n{r.stderr}")
    d = json.loads(r.stdout.strip().splitlines()[-1])
    return d


def peak_rss(cmd):
    best = None
    for _ in range(2):
        r = subprocess.run(["/usr/bin/time", "-l"] + cmd, capture_output=True, text=True, cwd=ROOT)
        m = re.search(r"(\d+)\s+maximum resident set size", r.stderr)
        if r.returncode != 0 or not m:
            sys.exit(f"failed: {' '.join(cmd)}\n{r.stderr[-500:]}")
        v = int(m.group(1))
        best = v if best is None else min(best, v)
    return best


def pct(a, b):
    return f"{100 * (b - a) / a:+.0f}%" if a else "n/a"


def M(x):
    return f"{x / 1e6:,.1f}M"


lines = ["# M3A counts: M2 build vs M3A build", "",
         f"OLD = `{os.path.relpath(OLD, ROOT)}`, NEW = `{os.path.relpath(NEW, ROOT)}`; instruction counts are medians of {REPS} in-process repetitions.", ""]

# ---- backend
lines += ["## Backend (identical verified OIR)", "",
          "| workload | backend | instructions old → new | Δ | alloc bytes old → new | alloc calls old → new | text bytes old → new |",
          "|---|---|---:|---:|---:|---:|---:|"]
work = [(k, s) for k in KINDS for s in SIZES] + [("odin:" + p, 0) for p in SYNTH]
for kind, size in work:
    for be in BACKENDS:
        res = {}
        for tag, d in (("old", OLD), ("new", NEW)):
            r = jrun([os.path.join(d, "difftest"), "bench", kind, str(size), "1", be, str(REPS)])
            r["_tag"] = tag
            raw.write(json.dumps(r) + "\n")
            res[tag] = r
        o, n = res["old"], res["new"]
        name = kind.split("/")[-1] if kind.startswith("odin:") else f"{kind} {size:,}"
        lines.append(f"| {name} | {be} | {M(o['instructions_median'])} → {M(n['instructions_median'])} | {pct(o['instructions_median'], n['instructions_median'])} | "
                     f"{o['alloc_bytes'] / 1e6:,.1f} → {n['alloc_bytes'] / 1e6:,.1f} MB | {o['alloc_calls']:,} → {n['alloc_calls']:,} | {o['text_bytes']:,} → {n['text_bytes']:,} |")
        print(lines[-1], flush=True)

# ---- frontend
lines += ["", "## Frontend (lex → verified OIR)", "",
          "| program | phase | instructions old → new | Δ | alloc calls old → new | alloc bytes old → new |", "|---|---|---:|---:|---:|---:|"]
for p in SYNTH:
    res = {}
    for tag, d in (("old", OLD), ("new", NEW)):
        r = jrun([os.path.join(d, "difftest"), "frontend", p, str(REPS)])
        r["_tag"] = tag
        raw.write(json.dumps(r) + "\n")
        res[tag] = r
    o, n = res["old"], res["new"]
    name = os.path.basename(p)
    lines.append(f"| {name} | total | {M(o['frontend_instructions_median'])} → {M(n['frontend_instructions_median'])} | {pct(o['frontend_instructions_median'], n['frontend_instructions_median'])} | "
                 f"{o['frontend_alloc_calls']:,} → {n['frontend_alloc_calls']:,} | {o['frontend_alloc_bytes'] / 1e6:,.1f} → {n['frontend_alloc_bytes'] / 1e6:,.1f} MB |")
    for ph in ("lex", "parse", "check", "lower", "verify"):
        po, pn = o["phases"].get(ph), n["phases"].get(ph)
        if not po or not pn:
            continue
        lines.append(f"| | {ph} | {M(po['instructions_median'])} → {M(pn['instructions_median'])} | {pct(po['instructions_median'], pn['instructions_median'])} | "
                     f"{po['alloc_calls']:,} → {pn['alloc_calls']:,} | {po['alloc_bytes'] / 1e6:,.1f} → {pn['alloc_bytes'] / 1e6:,.1f} MB |")
    print("\n".join(lines[-6:]), flush=True)

# ---- peak RSS
lines += ["", "## Peak RSS (smaller of two runs)", "", "| program | command | old | new | Δ |", "|---|---|---:|---:|---:|"]
for p in SYNTH:
    exe = os.path.join(OUT, "a.out")
    for label, sub in (("vili check", ["check", p]), ("vili build --backend native", ["build", p, "-o", exe, "--backend", "native"])):
        o = peak_rss([os.path.join(OLD, "vili")] + sub)
        n = peak_rss([os.path.join(NEW, "vili")] + sub)
        raw.write(json.dumps({"rss": label, "file": p, "old": o, "new": n}) + "\n")
        lines.append(f"| {os.path.basename(p)} | `{label}` | {o / 1e6:.1f} MB | {n / 1e6:.1f} MB | {pct(o, n)} |")
        print(lines[-1], flush=True)
    if os.path.exists(exe):
        os.remove(exe)

open(os.path.join(OUT, "counts.md"), "w").write("\n".join(lines) + "\n")
print(f"wrote {os.path.join(OUT, 'counts.md')}")
