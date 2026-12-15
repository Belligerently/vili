#!/usr/bin/env python3
"""Compare the timed M3A runs of the frozen M2 build and the M3A build (same session, AC
power): m3/results/{m2-reproduction,frontend}/{m2-build,m3a-build}/summary.json.

    python3 -I m3/bench/compare_timed.py > m3/results/m3a-timed-comparison.md

Standard library only. Ratios are M3A / M2 (below 1.0 is faster or smaller). CVs are
reported as measured; cells above 5% after the bench scripts' retries are marked.
"""
import json
import os

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def load(kind, label):
    with open(os.path.join(ROOT, "m3", "results", kind, label, "summary.json")) as f:
        return json.load(f)


def cv_mark(cv):
    return f"{cv * 100:.1f}%" + (" (!)" if cv > 0.05 else "")


def main():
    a, b = load("m2-reproduction", "m2-build"), load("m2-reproduction", "m3a-build")
    fa, fb = load("frontend", "m2-build"), load("frontend", "m3a-build")
    print("# M3A timed comparison: frozen M2 build vs M3A build\n")
    print("Both builds measured in one session on AC power (m3/results/m3a-timed.log).")
    print("Ratio = M3A / M2; (!) marks a CV above 5% after the bench scripts' bounded retries.\n")

    print("## Frontend (m3/bench/frontend.py)\n")
    print("| workload | M2 frontend ms | M3A frontend ms | ratio | M2 alloc MB | M3A alloc MB | M2 alloc calls | M3A alloc calls | M2 max RSS MB | M3A max RSS MB | CV M2 / M3A |")
    print("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|")
    for w in fa["workloads"]:
        x, y = fa["workloads"][w], fb["workloads"].get(w)
        if not y:
            continue
        print(
            f"| {w} | {x['frontend_ns'] / 1e6:.3f} | {y['frontend_ns'] / 1e6:.3f} | {y['frontend_ns'] / x['frontend_ns']:.2f} | "
            f"{x['frontend_alloc_bytes'] / 1e6:.2f} | {y['frontend_alloc_bytes'] / 1e6:.2f} | {x['frontend_alloc_calls']} | {y['frontend_alloc_calls']} | "
            f"{x['max_rss'] / 1e6:.1f} | {y['max_rss'] / 1e6:.1f} | {cv_mark(x['frontend_cv'])} / {cv_mark(y['frontend_cv'])} |"
        )
    print("\nPer phase (median ms, M2 → M3A):\n")
    print("| workload | " + " | ".join(["lex", "parse", "check", "lower", "verify"]) + " |")
    print("|---|" + "---:|" * 5)
    for w in fa["workloads"]:
        x, y = fa["workloads"][w], fb["workloads"].get(w)
        if not y:
            continue
        cells = []
        for ph in ["lex", "parse", "check", "lower", "verify"]:
            px, py = x["phases"].get(ph), y["phases"].get(ph)
            cells.append(f"{px['median_ns'] / 1e6:.3f} → {py['median_ns'] / 1e6:.3f}" if px and py else "-")
        print(f"| {w} | " + " | ".join(cells) + " |")

    print("\n## Backend (bench.py backend; ns per OIR instruction, median)\n")
    print("| cell | native M2 | native M3A | ratio | baseline M2 | baseline M3A | cranelift M2 | cranelift M3A | native CV M2 / M3A |")
    print("|---|---:|---:|---:|---:|---:|---:|---:|---|")
    for cell, v in a["backend"].items():
        if cell == "checks" or cell not in b["backend"]:
            continue
        w = b["backend"][cell]
        n0, n1 = v.get("native"), w.get("native")
        if not n0 or not n1:
            continue
        nb0, nb1 = v.get("native-baseline", {}), w.get("native-baseline", {})
        c0, c1 = v.get("cranelift", {}), w.get("cranelift", {})
        print(
            f"| {cell} | {n0['ns_per_inst']:.1f} | {n1['ns_per_inst']:.1f} | {n1['ns_per_inst'] / n0['ns_per_inst']:.2f} | "
            f"{nb0.get('ns_per_inst', 0):.1f} | {nb1.get('ns_per_inst', 0):.1f} | {c0.get('ns_per_inst', 0):.1f} | {c1.get('ns_per_inst', 0):.1f} | "
            f"{cv_mark(n0['cv'])} / {cv_mark(n1['cv'])} |"
        )

    print("\n## End to end (bench.py e2e; build wall time, median ms)\n")
    print("| workload | compiler | M2 build | M3A build | ratio | CV M2 / M3A |")
    print("|---|---|---:|---:|---:|---|")
    for wl, v in a["e2e"].items():
        if wl not in b["e2e"]:
            continue
        for comp, x in v["build"].items():
            if not comp.startswith("odinc"):
                continue
            y = b["e2e"][wl]["build"][comp]
            print(f"| {wl} | {comp} | {x['median_s'] * 1e3:.1f} | {y['median_s'] * 1e3:.1f} | {y['median_s'] / x['median_s']:.2f} | {cv_mark(x['cv'])} / {cv_mark(y['cv'])} |")

    print("\n## Generated-code runtime (bench.py runtime; median ms)\n")
    print("| workload | backend | M2 build | M3A build | ratio | text bytes M2 / M3A |")
    print("|---|---|---:|---:|---:|---|")
    for wl, v in a["runtime"].items():
        if wl not in b["runtime"] or "run" not in v:
            continue
        for comp, x in v["run"].items():
            if not comp.startswith("odinc"):
                continue
            y = b["runtime"][wl]["run"][comp]
            sx, sy = v["sizes"][comp]["text_bytes"], b["runtime"][wl]["sizes"][comp]["text_bytes"]
            print(f"| {wl} | {comp} | {x['median_s'] * 1e3:.1f} | {y['median_s'] * 1e3:.1f} | {y['median_s'] / x['median_s']:.2f} | {sx} / {sy} |")


if __name__ == "__main__":
    main()
