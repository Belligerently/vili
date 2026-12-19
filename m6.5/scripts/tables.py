#!/usr/bin/env python3
"""Markdown tables for the M6.5 report from the benchmark results in m6.5/results/bench
(runtime.json, compile.json, wall.json, large.json). Standard library only.

    python3 -I m6.5/scripts/tables.py [RESULTS_DIR] > m6.5/results/bench/tables.md
"""
import json
import os
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
D = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "m6.5", "results", "bench")
V3 = ["vili-alpha1 native", "vili-m6 native", "vili native"]
NAMES = {"vili-alpha1 native": "alpha.1", "vili-m6 native": "M6", "vili native": "M6.5", "vili native-baseline": "native-baseline",
         "vili cranelift": "Cranelift", "official -o:none": "official -o:none", "official -o:minimal": "official -o:minimal",
         "clang -O0": "clang -O0", "clang -O1": "clang -O1", "clang -O2": "clang -O2"}
OTHERS = ["vili native-baseline", "vili cranelift", "official -o:none", "official -o:minimal", "clang -O0", "clang -O1", "clang -O2"]


def load(name):
    p = os.path.join(D, name)
    return json.load(open(p)) if os.path.exists(p) else None


def pct(new, old):
    return f"{(new / old - 1) * 100:+.1f}%"


def table(head, rows):
    out = ["| " + " | ".join(head) + " |", "|" + "|".join("---" if i == 0 else "---:" for i in range(len(head))) + "|"]
    out += ["| " + " | ".join(r) + " |" for r in rows]
    return "\n".join(out)


def three_way(title, data, key, scale, unit, fmt="{:.0f}"):
    rows = []
    for w, r in data.items():
        v = [r[c][key] * scale for c in V3]
        rows.append([w] + [fmt.format(x) for x in v] + [pct(v[2], v[0]), pct(v[2], v[1])])
    return f"### {title}\n\n" + table(["workload", f"alpha.1 ({unit})", f"M6 ({unit})", f"M6.5 ({unit})", "M6.5 vs alpha.1", "M6.5 vs M6"], rows)


def against(title, data, key, scale, fmt, ref="official -o:none"):
    cfgs = [c for c in V3 + OTHERS if any(c in r for r in data.values())]
    rows = []
    for w, r in data.items():
        rows.append([w] + [(fmt.format(r[c][key] * scale) + f" ({r[c][key] / r[ref][key]:.2f}×)") if c in r else "—" for c in cfgs])
    return f"### {title}\n\n" + table(["workload"] + [NAMES[c] for c in cfgs], rows)


def main():
    out = []
    rt = load("runtime.json")
    if rt:
        out.append(three_way("Generated code: instructions retired (millions, median of 3)", rt["workloads"], "instructions", 1e-6, "M"))
        out.append(three_way("Generated code: `__text` bytes", rt["workloads"], "text_bytes", 1, "B"))
        out.append(against("Generated code: instructions retired against official -o:none (millions; ratio)", rt["workloads"], "instructions", 1e-6, "{:.0f}"))
    w = load("wall.json")
    if w:
        out.append(three_way("Generated code: wall time (ms, median of 10, hyperfine)", w["workloads"], "median_s", 1e3, "ms", "{:.1f}"))
        out.append(against("Generated code: wall time against official -o:none (ms; ratio)", w["workloads"], "median_s", 1e3, "{:.1f}"))
        out.append(three_way("Compile: end-to-end build wall time, link included (ms, median of 10)", w["compile"], "median_s", 1e3, "ms"))
        out.append(against("Compile: end-to-end build wall time against official -o:none (ms; ratio)", w["compile"], "median_s", 1e3, "{:.0f}"))
    c = load("compile.json")
    if c:
        out.append(three_way("Compile: instructions retired by the compiler process, link excluded (millions, median of 5)", c["workloads"], "instructions", 1e-6, "M"))
        out.append(three_way("Compile: peak RSS of the compiler process (MiB)", c["workloads"], "peak_rss", 1 / 2**20, "MiB", "{:.1f}"))
        out.append(against("Compile: instructions retired against official -o:none (millions; ratio)", c["workloads"], "instructions", 1e-6, "{:.0f}"))
    lg = load("large.json")
    if lg:
        sizes = lg["sizes"]
        for key, title, scale, fmt in [
            (lambda r: r["build_wall"]["median_s"], "end-to-end build wall time, link included (ms)", 1e3, "{:.0f}"),
            (lambda r: r["compile_excl_link_s"], "compile wall time excluding the link (ms)", 1e3, "{:.0f}"),
            (lambda r: r["instructions"], "instructions retired by the compiler process (millions)", 1e-6, "{:.0f}"),
            (lambda r: r["peak_rss"], "peak RSS of the compiler process (MiB)", 1 / 2**20, "{:.0f}"),
            (lambda r: r["text_bytes"], "`__text` bytes of the executable", 1, "{:.0f}"),
            (lambda r: r["run_wall"]["median_s"], "run time of the generated program (ms)", 1e3, "{:.1f}"),
        ]:
            cfgs = [c for c in V3 + OTHERS if any(c in s["configs"] for s in sizes.values())]
            rows = []
            for n, s in sizes.items():
                r = s["configs"]
                ref = key(r["official -o:none"])
                rows.append([f"{n} procs ({s['odin_lines']} lines)"] + [(fmt.format(key(r[c]) * scale) + f" ({key(r[c]) / ref:.2f}×)") if c in r else "—" for c in cfgs])
            out.append(f"### Generated programs: {title}; ratio to official -o:none\n\n" + table(["size"] + [NAMES[c] for c in cfgs], rows))
        # Phase times (ms, medians) per compiler for the largest size.
        for n, s in sizes.items():
            ph = []
            for cfg in V3 + ["official -o:none", "official -o:minimal"]:
                p = s["configs"][cfg]["phases_ms"]
                ph.append([NAMES[cfg], ", ".join(f"{k} {v:.0f}" for k, v in p.items() if k not in ("Total Time",))])
            out.append(f"### Phase times, {n} procedures (ms, median)\n\n" + table(["compiler", "phases"], ph))
    print("\n\n".join(out))


if __name__ == "__main__":
    main()
