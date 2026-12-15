#!/usr/bin/env python3
"""Render the M2 benchmark tables (markdown) from m2/results/summary.json.

    python3 -I m2/bench/tables.py > m2/results/tables.md

Every number in the Gate B report's measurement sections comes from this output.
"""
import json
import os
import statistics

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
S = json.load(open(os.path.join(os.environ.get("BENCH_RESULTS") or os.path.join(ROOT, "m2", "results"), "summary.json")))
BACKENDS = ["native", "native-baseline", "cranelift"]


def med(d):
    """Median ns, pooled over retries when a retry happened."""
    return d.get("retry", {}).get("pooled_median_ns", d["median_ns"])


def cv(d):
    return d.get("retry", {}).get("pooled_cv", d["cv"])


def mb(x):
    return f"{x / 1e6:.1f}"


def backend_tables():
    b = S["backend"]
    print("### Backend-only throughput on identical verified OIR\n")
    print("ns/OIR instruction is the median wall time of the warm repetitions divided by the static OIR instruction count. CV is the coefficient of variation, pooled over retries where a cell was re-run. Speedup is Cranelift time ÷ native time.\n")
    print("| Workload | OIR insts | Funcs | native ns/inst (CV) | baseline ns/inst | Cranelift ns/inst (CV) | Speedup vs Cranelift | Baseline ÷ native |")
    print("|---|---:|---:|---:|---:|---:|---:|---:|")
    rows = []
    for key, e in b.items():
        if key == "checks" or not isinstance(e, dict) or not all(x in e and "median_ns" in e[x] for x in BACKENDS):
            continue
        n, nb, c = e["native"], e["native-baseline"], e["cranelift"]
        i = n["oir_insts"]
        rows.append((key, c and med(c) / med(n)))
        print(
            f"| {key} | {i:,} | {n['funcs']:,} | {med(n) / i:.0f} ({cv(n):.1%}) | {med(nb) / i:.0f} | {med(c) / i:.0f} ({cv(c):.1%}) | "
            f"{med(c) / med(n):.1f}× | {med(nb) / med(n):.2f}× |"
        )
    sp = [r[1] for r in rows]
    print(f"\nSpeedup over all {len(sp)} workloads: median {statistics.median(sp):.1f}×, min {min(sp):.1f}×, max {max(sp):.1f}×; geometric mean {statistics.geometric_mean(sp):.1f}×.\n")

    print("### Instructions retired, phases, memory\n")
    print("CPU instructions retired per OIR instruction, from `proc_pid_rusage` and insensitive to clock speed. Phases are medians over the warm repetitions:")
    print("- native: `codegen` is pre-pass + selection + register assignment + encoding + fixups, fused; `object` is Mach-O writing.")
    print("- Cranelift: `translate` is OIR→CLIF; `codegen` is `define_function` (lowering, regalloc2, emission); `object` is `emit`.")
    print("- Allocated bytes are the total requested from the allocator during one cold compile.")
    print("- Peak RSS is the whole process (OIR generation included), from `/usr/bin/time -l`; the `none` column is the same process with no code generation.\n")
    print("| Workload | instr/inst native | instr/inst Cranelift | native codegen / object ms | Cranelift translate / codegen / object ms | alloc MB native | alloc MB Cranelift | peak RSS MB none / native / Cranelift |")
    print("|---|---:|---:|---:|---:|---:|---:|---:|")
    for key, e in b.items():
        if key == "checks" or not isinstance(e, dict) or not all(x in e and "median_ns" in e[x] for x in BACKENDS):
            continue
        n, c = e["native"], e["cranelift"]
        none = e.get("none", {}).get("process", {}).get("max_rss_bytes")
        print(
            f"| {key} | {n['instructions_per_inst']:,.0f} | {c['instructions_per_inst']:,.0f} | {n['codegen_ns'] / 1e6:.1f} / {n['object_ns'] / 1e6:.1f} | "
            f"{c['translate_ns'] / 1e6:.1f} / {c['codegen_ns'] / 1e6:.1f} / {c['object_ns'] / 1e6:.1f} | {mb(n['alloc_bytes'])} | {mb(c['alloc_bytes'])} | "
            f"{mb(none) if none else '–'} / {mb(n['process']['max_rss_bytes'])} / {mb(c['process']['max_rss_bytes'])} |"
        )
    print()
    print("### Machine-code size (`__text`, same OIR)\n")
    print("| Workload | native bytes | baseline bytes | Cranelift bytes | native ÷ Cranelift | bytes per OIR inst (native) |")
    print("|---|---:|---:|---:|---:|---:|")
    for key, e in b.items():
        if key == "checks" or not isinstance(e, dict) or not all(x in e and "median_ns" in e[x] for x in BACKENDS):
            continue
        n, nb, c = e["native"], e["native-baseline"], e["cranelift"]
        print(f"| {key} | {n['text_bytes']:,} | {nb['text_bytes']:,} | {c['text_bytes']:,} | {n['text_bytes'] / c['text_bytes']:.2f} | {n['text_bytes'] / n['oir_insts']:.1f} |")
    print()
    print("### Workload validation (`difftest bench-check`)\n")
    ok = sum(1 for v in b["checks"].values() if v["ok"])
    print(f"{ok}/{len(b['checks'])} generated workloads (kind × size) produce interpreter-identical output under native, native-baseline and Cranelift.\n")


def e2e_tables():
    e = S.get("e2e", {})
    print("### End-to-end `build` (source → linked executable), wall-clock median\n")
    print("This is not equal work. The official compiler also compiles `base:runtime` and uses LLVM. odinc emits `main` directly (subset mode) and no debug info.\n")
    print("| Workload | official -o:none | official -o:minimal | odinc cranelift | odinc native | odinc native-baseline |")
    print("|---|---:|---:|---:|---:|---:|")
    for k, v in e.items():
        if "build" not in v:
            print(f"| {k} | {v.get('error')} |||||")
            continue
        h = v["build"]
        cells = [f"{h[x]['median_s'] * 1e3:.1f} ms (cv {h[x]['cv']:.1%})" for x in ["official -o:none", "official -o:minimal", "odinc cranelift", "odinc native", "odinc native-baseline"]]
        print(f"| {k} | " + " | ".join(cells) + " |")
    print()
    print("odinc phases (median ms of 5 instrumented builds):\n")
    print("| Workload | backend | parse | check | lower | verify | codegen | write_object | link | total of phases | peak RSS MB |")
    print("|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|")
    for k, v in e.items():
        for be, p in v.get("odinc_phases_ms", {}).items():
            tot = sum(p[x] for x in ["startup", "read", "parse", "check", "lower", "verify", "codegen", "write_object", "link"] if x in p)
            print(
                f"| {k} | {be} | {p['parse']:.1f} | {p['check']:.1f} | {p['lower']:.1f} | {p['verify']:.1f} | {p['codegen']:.1f} | {p['write_object']:.1f} | {p['link']:.1f} | {tot:.1f} | {mb(p['peak_rss_bytes'])} |"
            )
    print()
    print("Peak RSS of the whole build (hyperfine median, MB):\n")
    print("| Workload | official -o:none | official -o:minimal | odinc cranelift | odinc native | odinc native-baseline |")
    print("|---|---:|---:|---:|---:|---:|")
    for k, v in e.items():
        if "build" in v:
            h = v["build"]
            print(f"| {k} | " + " | ".join(mb(h[x]["peak_rss_median_bytes"]) for x in ["official -o:none", "official -o:minimal", "odinc cranelift", "odinc native", "odinc native-baseline"]) + " |")
    print()


def runtime_tables():
    r = S.get("runtime", {})
    labels = ["official -o:none", "official -o:minimal", "odinc cranelift", "odinc native", "odinc native-baseline"]
    print("### Generated-code performance (validated: identical stdout from all five)\n")
    print("Median wall time of 10 runs, with the ratio to official `-o:none` in parentheses.\n")
    print("| Workload | n | " + " | ".join(labels) + " |")
    print("|---|---:|" + "---:|" * len(labels))
    ratios = {x: [] for x in labels}
    for k, v in r.items():
        if "run" not in v:
            continue
        base = v["run"]["official -o:none"]["median_s"]
        cells = []
        for x in labels:
            t = v["run"][x]["median_s"]
            ratios[x].append(t / base)
            cells.append(f"{t * 1e3:.0f} ms ({t / base:.2f})")
        print(f"| {k} | {v['bench_n']:,} | " + " | ".join(cells) + " |")
    print("| geometric mean ratio | | " + " | ".join(f"{statistics.geometric_mean(ratios[x]):.2f}" for x in labels) + " |")
    print()
    print("Instructions retired by the executable (millions, one `/usr/bin/time -l` run):\n")
    print("| Workload | " + " | ".join(labels) + " |")
    print("|---|" + "---:|" * len(labels))
    for k, v in r.items():
        if "time_l" in v:
            print(f"| {k} | " + " | ".join(f"{v['time_l'][x]['instructions_retired'] / 1e6:,.0f}" for x in labels) + " |")
    print()
    if "R0_empty" in r:
        e0 = r["R0_empty"]["sizes"]
        print("Machine code attributable to the program: `__text` of the executable minus `__text` of an empty program from the same compiler (bytes; the official compiler's runtime is thus excluded):\n")
        print("| Workload | " + " | ".join(labels) + " |")
        print("|---|" + "---:|" * len(labels))
        for k, v in r.items():
            if k == "R0_empty" or "sizes" not in v:
                continue
            print(f"| {k} | " + " | ".join(f"{v['sizes'][x]['text_bytes'] - e0[x]['text_bytes']:,}" for x in labels) + " |")
        print("| (empty program `__text` / file size) | " + " | ".join(f"{e0[x]['text_bytes']:,} / {e0[x]['exe_bytes']:,}" for x in labels) + " |")
        print()


if __name__ == "__main__":
    print(f"<!-- generated by m2/bench/tables.py from m2/results/summary.json ({S['env']['date']}) -->\n")
    backend_tables()
    e2e_tables()
    runtime_tables()
