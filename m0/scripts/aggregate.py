#!/usr/bin/env python3
"""Aggregate M0 raw measurements into CSV files and Markdown tables.

    python3 -I m0/scripts/aggregate.py

Reads   m0/results/raw/{matrix,link,edits,threads,runtime}/  (smoke data is ignored)
Writes  m0/results/summary.csv, m0/results/phases.csv, m0/report/tables.md

Phase groups use Odin's own -export-timings sections. They are *elapsed wall-clock
stage times* measured by the compiler's main thread. Parallel stages (checker, LLVM
per-module work) are therefore wall time, not summed CPU time. Process CPU time
(user+sys) comes from hyperfine / time -l and is reported separately.
"""
import csv
import glob
import json
import os
import re
import statistics

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
RAW = os.environ.get("M0_RAW", os.path.join(ROOT, "m0", "results", "raw"))
OUT = os.environ.get("M0_OUT", os.path.join(ROOT, "m0", "results"))
REPORT = os.environ.get("M0_OUT", os.path.join(ROOT, "m0", "report"))

INIT = {"initialization", "init thread pool", "init universal", "init asm tables", "init checker info",
        "checker info: general", "init proc queues"}
LLVM_SETUP = {"LLVM Initializtion", "LLVM Initialization", "LLVM Create Target Machine"}
LLVM_OPT = {"LLVM Function Pass", "LLVM Module Pass and Verification", "LLVM Verify Procedures"}
# "LLVM Object Generation (N used modules)" is the parallel per-module stage; with -thread-count:1 and
# with -o:speed (single module) Odin instead reports one "LLVM Generate Object: <file>.o" row per module.
LLVM_CODEGEN_PREFIX = ("LLVM Object Generation", "LLVM Generate Object")
LINK = {"ld-link"}
GROUPS = ["init", "parse", "check", "llvm_setup", "llvm_irgen", "llvm_opt", "llvm_codegen", "link", "other"]


def classify(name, in_backend):
    if name in INIT:
        return "init"
    if name == "parse files":
        return "parse"
    if name in LLVM_SETUP:
        return "llvm_setup"
    if name in LLVM_OPT:
        return "llvm_opt"
    if name.startswith(LLVM_CODEGEN_PREFIX):
        return "llvm_codegen"
    if name in LINK:
        return "link"
    if name.startswith("LLVM API Code Gen"):
        return None  # header row (0 ms)
    if in_backend:
        if name.startswith("LLVM") or name.startswith("Finalize objc"):
            return "llvm_irgen"
        return "other"
    return "check"


def phase_groups(path):
    with open(path) as f:
        txt = f.read()
    # Odin's JSON has trailing commas; strip them before parsing.
    txt = re.sub(r",(\s*[\]}])", r"\1", txt)
    d = json.loads(txt)
    g = {k: 0.0 for k in GROUPS}
    total = None
    in_backend = False
    for t in d["timings"]:
        n, ms = t["name"], float(t["millis"])
        if n == "Total Time":
            total = ms
            continue
        if n.startswith("LLVM API Code Gen"):
            in_backend = True
        c = classify(n, in_backend)
        if c:
            g[c] += ms
    totals = {x["name"]: x["count"] for x in d.get("totals", [])}
    return total, g, totals


def med(xs):
    xs = [x for x in xs if x is not None]
    return statistics.median(xs) if xs else None


def load_summaries(batch):
    out = []
    for p in sorted(glob.glob(os.path.join(RAW, batch, "*", "summary.json"))):
        with open(p) as f:
            s = json.load(f)
        s["_dir"] = os.path.dirname(p)
        out.append(s)
    return out


def cell_rows(batch):
    rows = []
    for s in load_summaries(batch):
        phases = sorted(glob.glob(os.path.join(s["_dir"], "phases_*.json")))
        parsed = [phase_groups(p) for p in phases]
        fin = s["final"]
        row = {"batch": batch, "cell": s["cell"], "workload": s["workload"], "config": s["config"],
               "flags": " ".join(s["flags"]),
               "wall_median_ms": fin["median"] * 1000, "wall_mean_ms": fin["mean"] * 1000,
               "wall_cv_pct": fin["cv"] * 100, "wall_mad_ms": fin.get("mad", 0) * 1000,
               "runs": fin["runs"], "attempts": len(s["hyperfine_attempts"]), "cv_ok": s["cv_ok"],
               "cpu_mean_ms": fin.get("cpu_mean", 0) * 1000,
               "cpu_util": (fin.get("cpu_mean", 0) / fin["mean"]) if fin["mean"] else None,
               "rss_median_mb": fin.get("rss_median_bytes", 0) / 1e6,
               "instructions_median": fin.get("instructions_median"),
               "instr_samples": len(parsed),
               "binary_bytes": med([i.get("binary_bytes") for i in s["instrumented"]]),
               "instr_real_median_ms": (med([i.get("real_s") for i in s["instrumented"]]) or 0) * 1000,
               "instr_instructions_median": med([i.get("instructions_retired") for i in s["instrumented"]]),
               "drift_pct": drift_pct(s["_dir"], fin.get("attempt"))}
        if parsed:
            row["odin_total_ms"] = med([p[0] for p in parsed])
            for gname in GROUPS:
                vals = [p[1][gname] for p in parsed]
                row[f"{gname}_ms"] = med(vals)
                row[f"{gname}_min_ms"] = min(vals)
                row[f"{gname}_max_ms"] = max(vals)
            tot = parsed[0][2]
            for k in ("total_packages", "total_files", "total_lines", "total_tokens"):
                row[k] = tot.get(k)
        rows.append(row)
    return rows


def hf_times(path):
    with open(path) as f:
        r = json.load(f)["results"][0]
    ms = r.get("measurements")
    if ms:
        return [m["time_wall_clock"]["value"] for m in ms]
    return r.get("times") or []


def drift_pct(cell_dir, attempt):
    """Median of the last 3 measured runs vs the first 3, in % (sustained-load throttling indicator)."""
    cands = [os.path.join(cell_dir, f"hyperfine_attempt{attempt}.json"), os.path.join(cell_dir, "hyperfine.json")]
    for p in cands:
        if os.path.exists(p):
            t = hf_times(p)
            if len(t) >= 5:
                return 100.0 * (statistics.median(t[-3:]) / statistics.median(t[:3]) - 1.0)
    return None


def write_csv(path, rows):
    if not rows:
        return
    keys = []
    for r in rows:
        for k in r:
            if k not in keys:
                keys.append(k)
    with open(path, "w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=keys)
        w.writeheader()
        w.writerows(rows)


def fmt(x, nd=0):
    if x is None:
        return "–"
    return f"{x:,.{nd}f}"


def main():
    matrix = cell_rows("matrix")
    threads = cell_rows("threads")
    write_csv(os.path.join(OUT, "summary.csv"), matrix + threads)
    links = load_summaries("link")
    edits = load_summaries("edits")
    rt_path = os.path.join(RAW, "runtime", "summary.json")
    runtime = json.load(open(rt_path)) if os.path.exists(rt_path) else {}

    md = ["# M0 generated tables", "",
          "All times are medians. *Wall* is hyperfine end-to-end elapsed time (includes `dsymutil` for `-debug`). "
          "Phase columns come from Odin's `-export-timings` (elapsed stage time on the main thread; parallel stages "
          "are wall time, not summed CPU). *CPU* is user+sys process time. Warm file cache throughout.", ""]

    md += ["## Clean builds: wall time, CPU, memory", "",
           "| Workload | Config | Wall ms | CV % | Drift % | First-runs wall ms | CPU ms | CPU/wall | Peak RSS MB | Binary KB | Lines (Odin count) |",
           "|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for r in matrix:
        md.append(f"| {r['workload']} | {r['config']} | {fmt(r['wall_median_ms'],1)} | {fmt(r['wall_cv_pct'],1)} | "
                  f"{fmt(r['drift_pct'],1)} | {fmt(r['instr_real_median_ms'])} | {fmt(r['cpu_mean_ms'])} | {fmt(r['cpu_util'],2)} | {fmt(r['rss_median_mb'])} | "
                  f"{fmt((r['binary_bytes'] or 0)/1024) if r['binary_bytes'] else '–'} | {fmt(r.get('total_lines'))} |")

    md += ["", "## Phase breakdown (median ms over instrumented runs; share of Odin total)", "",
           "| Workload | Config | n | Total | parse | check | LLVM setup | LLVM IR gen | LLVM opt | LLVM codegen (obj) | link | other | LLVM share | Frontend share |",
           "|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for r in matrix:
        if "odin_total_ms" not in r:
            continue
        t = r["odin_total_ms"] or 1
        llvm = sum(r[f"{g}_ms"] for g in ("llvm_setup", "llvm_irgen", "llvm_opt", "llvm_codegen"))
        fe = r["parse_ms"] + r["check_ms"] + r["init_ms"]
        md.append(f"| {r['workload']} | {r['config']} | {r['instr_samples']} | {fmt(t,1)} | {fmt(r['parse_ms'],1)} | "
                  f"{fmt(r['check_ms'],1)} | {fmt(r['llvm_setup_ms'],1)} | {fmt(r['llvm_irgen_ms'],1)} | "
                  f"{fmt(r['llvm_opt_ms'],1)} | {fmt(r['llvm_codegen_ms'],1)} | {fmt(r['link_ms'],1)} | "
                  f"{fmt(r['other_ms'],1)} | {fmt(100*llvm/t,1)}% | {fmt(100*fe/t,1)}% |")

    dsym = {}
    for s in links:
        if s.get("dsymutil"):
            dsym[(s["workload"], s["config"])] = s["dsymutil"]["median"] * 1000
    md += ["", "## Gate A: upper bounds on end-to-end speedup from replacing the LLVM stages (Amdahl)", "",
           "Computed from the phase medians above (Odin total). *Rest* = everything that is not an LLVM stage "
           "(init, parse, check, link incl. dsymutil). *Max* assumes a zero-cost backend; *10x* and *5x* assume a "
           "backend 10x or 5x faster than all LLVM stages combined; *no dSYM* additionally removes the measured "
           "stand-alone dsymutil time (only where measured). These are bounds, not predictions.", "",
           "| Workload | Config | Total ms | LLVM ms | Rest ms | Max | 10x | 5x | 10x, no dSYM |",
           "|---|---|---:|---:|---:|---:|---:|---:|---:|"]
    for r in matrix:
        if "odin_total_ms" not in r or r["config"] not in ("C1_none_debug", "C3_minimal"):
            continue
        t = r["odin_total_ms"]
        llvm = sum(r[f"{g}_ms"] for g in ("llvm_setup", "llvm_irgen", "llvm_opt", "llvm_codegen"))
        rest = max(t - llvm, 1e-9)
        d = dsym.get((r["workload"], r["config"]))
        nod = f"{t/(rest + llvm/10 - d):.2f}x" if d else "–"
        md.append(f"| {r['workload']} | {r['config']} | {fmt(t,1)} | {fmt(llvm,1)} | {fmt(rest,1)} | {t/rest:.2f}x | "
                  f"{t/(rest+llvm/10):.2f}x | {t/(rest+llvm/5):.2f}x | {nod} |")

    if links:
        md += ["", "## Link-only and dsymutil-only (hyperfine, captured commands)", "",
               "| Cell | .o files | ld-link ms | CV % | dsymutil ms | CV % |", "|---|---:|---:|---:|---:|---:|"]
        for s in links:
            l, d = s.get("ld-link", {}), s.get("dsymutil", {})
            md.append(f"| {s['cell']} | {l.get('object_files','–')} | {fmt(l.get('median',0)*1000,1)} | "
                      f"{fmt(l.get('cv',0)*100,1)} | {fmt(d.get('median',0)*1000,1) if d else '–'} | "
                      f"{fmt(d.get('cv',0)*100,1) if d else '–'} |")

    if edits:
        md += ["", "## Rebuild scenarios (`-o:none -debug` unless marked nodebug)", "",
               "| Workload | Scenario | Wall ms | CV % | Min ms | Drift % |", "|---|---|---:|---:|---:|---:|"]
        for s in edits:
            md.append(f"| {s['workload']} | {s['scenario']} | {fmt(s['median']*1000,1)} | {fmt(s['cv']*100,1)} | "
                      f"{fmt(s['min']*1000,1)} | {fmt(drift_pct(s['_dir'], None),1)} |")

    if threads:
        md += ["", "## Thread scaling", "",
               "| Workload | Config | Threads | Wall ms | CV % | Drift % | CPU ms | CPU/wall | Peak RSS MB | check ms | LLVM codegen ms | Instructions (G) |",
               "|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|"]
        for r in threads:
            tcount = r["cell"].rsplit("__t", 1)[-1]
            md.append(f"| {r['workload']} | {r['config']} | {tcount} | {fmt(r['wall_median_ms'],1)} | "
                      f"{fmt(r['wall_cv_pct'],1)} | {fmt(r['drift_pct'],1)} | {fmt(r['cpu_mean_ms'])} | {fmt(r['cpu_util'],2)} | "
                      f"{fmt(r['rss_median_mb'])} | {fmt(r.get('check_ms'),1)} | {fmt(r.get('llvm_codegen_ms'),1)} | "
                      f"{fmt((r['instr_instructions_median'] or 0)/1e9,1)} |")

    if runtime:
        md += ["", "## Generated-code runtime baseline", "", "| Item | Median s | CV % |", "|---|---:|---:|"]
        for k, v in runtime.items():
            if k.startswith("tests_benchmark"):
                md.append(f"| {k} | {fmt(v.get('median_s'),3)} | {fmt((v.get('cv') or 0)*100,1)} |")
        md += ["", "Synthetic workload validation:", ""]
        for k, v in runtime.items():
            if k.startswith("W7"):
                md.append(f"- {k}: checksums agree across C1–C4: **{v['checksums_agree_across_configs']}**; "
                          f"checksum depends on runtime input: **{v['checksum_changes_with_input']}**; "
                          f"all {v['manifest']['generated_procs']} generated procedures present at -o:none: "
                          f"**{v['all_generated_procs_present_at_o_none']}** "
                          f"(-o:speed keeps {v['configs']['C4_speed']['generated_proc_symbols']} as symbols after inlining).")
    with open(os.path.join(REPORT, "tables.md"), "w") as f:
        f.write("\n".join(md) + "\n")
    print(f"matrix cells: {len(matrix)}, thread cells: {len(threads)}, link cells: {len(links)}, edit cells: {len(edits)}")


if __name__ == "__main__":
    main()
