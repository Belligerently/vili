#!/usr/bin/env python3
"""Markdown tables from the `counts` section of m4/results/m4-bench/summary.json (M4 report §6).

    python3 -I m4/bench/counts_table.py > m4/results/m4-bench/counts.md
"""
import json
import pathlib

ROOT = pathlib.Path(__file__).resolve().parents[2]
d = json.loads((ROOT / "m4/results/m4-bench/summary.json").read_text())["counts"]
WL = [w for w in ("R0", "R1", "S3", "S4", "S5", "A1", "A2", "A3") if w in d]
OFF, OFM, NAT, BAS, CL, SUB = (
    "official -o:none", "official -o:minimal", "vili native", "vili native-baseline", "vili cranelift", "vili native (subset)")


def mi(w, cfg):
    b = d[w]["build"].get(cfg)
    return b["instructions_median"] / 1e6 if b else None


def mib(w, cfg):
    b = d[w]["build"].get(cfg)
    return b["max_rss_median_bytes"] / 2**20 if b else None


def f(x, fmt="{:,.0f}"):
    return "—" if x is None else fmt.format(x)


out = []
out.append("**Equal work: both compilers compile and link the program with the same `base:runtime`.** "
           "Instructions retired and peak RSS of the compiler process (median of 5, `/usr/bin/time -l`). "
           "Both compilers link by running `clang`/`ld` as child processes, which these figures do not include "
           "(Vili's R0 phases add up to its whole-process count).\n")
out.append("| Workload | lines | official `-o:none` instr (M) | Vili native instr (M) | ratio | official RSS (MiB) | Vili RSS (MiB) | ratio |")
out.append("|---|---:|---:|---:|---:|---:|---:|---:|")
for w in WL:
    o, n = mi(w, OFF), mi(w, NAT)
    ro, rn = mib(w, OFF), mib(w, NAT)
    out.append(f"| {w} | {d[w]['lines']:,} | {f(o)} | {f(n)} | {o / n:.1f}× | {f(ro)} | {f(rn)} | {ro / rn:.1f}× |")
out.append("")
out.append("**Other configurations** (instructions in millions; same programs, same runtime unless marked):\n")
out.append("| Workload | official `-o:minimal` | Vili native-baseline | Vili Cranelift | Vili native, subset mode (**not equal work**) |")
out.append("|---|---:|---:|---:|---:|")
for w in WL:
    out.append(f"| {w} | {f(mi(w, OFM))} | {f(mi(w, BAS))} | {f(mi(w, CL))} | {f(mi(w, SUB))} |")
out.append("")
out.append("**Where Vili's instructions go** (native backend, with the runtime; `--timings`, millions):\n")
phases = ["startup", "parse", "check", "lower", "verify", "codegen", "write_object", "link"]
out.append("| Workload | " + " | ".join(phases) + " |")
out.append("|---|" + "---:|" * len(phases))
for w in WL:
    ph = d[w]["vili_phases"].get("native", {})
    out.append(f"| {w} | " + " | ".join(f(ph.get(p, {}).get("instructions", 0) / 1e6) for p in phases) + " |")
out.append("")
out.append("The `link` phase counts only Vili's own instructions; `clang` and `ld` run as child processes and are not counted for either compiler.\n")
out.append("**Machine-code size: the `__text` section** (bytes, `size -m`):\n")
cfgs = [OFF, OFM, NAT, BAS, CL, SUB]
out.append("| Workload | " + " | ".join(c.replace("vili ", "Vili ") for c in cfgs) + " |")
out.append("|---|" + "---:|" * len(cfgs))
for w in WL:
    s = d[w]["sizes"]
    out.append(f"| {w} | " + " | ".join(f(s.get(c, {}).get("text_bytes")) for c in cfgs) + " |")
print("\n".join(out))
