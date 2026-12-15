#!/usr/bin/env python3
"""M3A frontend measurements: per-phase time, instructions, allocations and peak memory.

Run from the project root with the system python3 in isolated mode, on AC power with the
machine otherwise idle:
    python3 -I m3/bench/frontend.py LABEL [--procs N] [--quick]

For each workload (the M1 synthetic programs S3-S5 and hello):
  * N separate processes of `difftest frontend FILE REPS` (in-process, counting allocator):
    phase times (lex, parse, check, lower, verify, drop), instructions retired,
    allocated bytes/calls, peak and retained heap per phase;
  * N runs of `vili check FILE` under /usr/bin/time -l: whole-process wall time, peak RSS
    and peak memory footprint of the frontend-only command.
Every raw measurement goes to m3/results/frontend/LABEL/raw/; summary.json collects the
medians. Binaries: VILI_BIN / DIFFTEST_BIN (default target/release/{vili,difftest}).
Retry rule (M0): a cell whose CV exceeds 5% is re-measured at most twice; every run is kept.
"""
import json
import os
import re
import statistics
import subprocess
import sys
import time

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
VILI = os.environ.get("VILI_BIN") or os.path.join(ROOT, "target", "release", "vili")
DIFFTEST = os.environ.get("DIFFTEST_BIN") or os.path.join(ROOT, "target", "release", "difftest")
ARGS = [a for a in sys.argv[1:] if not a.startswith("--")]
if not ARGS:
    sys.exit(__doc__)
LABEL = ARGS[0]
QUICK = "--quick" in sys.argv
PROCS = 3 if QUICK else 5
if "--procs" in sys.argv:
    PROCS = int(sys.argv[sys.argv.index("--procs") + 1])
# RESULTS_ROOT (M4) redirects the results so later milestones never write under m3/results.
OUT = os.path.join(ROOT, "work", "m3bench-quick", LABEL) if QUICK else os.path.join(os.environ.get("RESULTS_ROOT") or os.path.join(ROOT, "m3", "results", "frontend"), LABEL)
RAW = os.path.join(OUT, "raw")
WL = os.path.join(ROOT, "work", "m1bench")
WORKLOADS = [("hello", "hello.odin", 50), ("S3", "S3_synth_1k.odin", 50), ("S4", "S4_synth_10k.odin", 20), ("S5", "S5_synth_100k.odin", 5)]
PHASES = ["lex", "parse", "check", "lower", "verify", "drop"]
COOLDOWN_S = 1


def run(cmd):
    return subprocess.run(cmd, capture_output=True, text=True)


def time_l(err):
    def num(pat):
        m = re.search(pat, err)
        return int(m.group(1)) if m else None

    return {
        "real_s": float(re.search(r"([\d.]+) real", err).group(1)),
        "max_rss": num(r"(\d+)\s+maximum resident set size"),
        "peak_footprint": num(r"(\d+)\s+peak memory footprint"),
        "instructions": num(r"(\d+)\s+instructions retired"),
    }


def cv(xs):
    return statistics.pstdev(xs) / statistics.mean(xs) if len(xs) > 1 and statistics.mean(xs) else 0.0


def frontend_runs(name, path, reps, n, tag):
    out = []
    for i in range(n):
        r = run(["/usr/bin/time", "-l", DIFFTEST, "frontend", path, str(reps)])
        if r.returncode != 0:
            sys.exit(f"difftest frontend {path} failed: {r.stderr}")
        d = json.loads(r.stdout)
        d["time_l"] = time_l(r.stderr)
        with open(os.path.join(RAW, f"frontend_{name}_{tag}{i}.json"), "w") as f:
            json.dump(d, f, indent=1)
        out.append(d)
        time.sleep(COOLDOWN_S)
    return out


def check_runs(name, path, n, tag):
    out = []
    for i in range(n):
        r = run(["/usr/bin/time", "-l", VILI, "check", path])
        if r.returncode != 0:
            sys.exit(f"vili check {path} failed: {r.stderr}")
        d = time_l(r.stderr)
        with open(os.path.join(RAW, f"check_{name}_{tag}{i}.json"), "w") as f:
            json.dump(d, f, indent=1)
        out.append(d)
        time.sleep(COOLDOWN_S)
    return out


def summarize_frontend(runs):
    # The per-process median of each phase, then the median over processes.
    s = {
        "processes": len(runs),
        "frontend_ns": statistics.median(r["frontend_median_ns"] for r in runs),
        "frontend_cv": cv([r["frontend_median_ns"] for r in runs]),
        "frontend_instructions": statistics.median(r["frontend_instructions_median"] for r in runs),
        "frontend_alloc_bytes": runs[0]["frontend_alloc_bytes"],
        "frontend_alloc_calls": runs[0]["frontend_alloc_calls"],
        "footprint_peak_end": statistics.median(r["footprint_peak_end"] for r in runs),
        "max_rss": statistics.median(r["time_l"]["max_rss"] for r in runs),
        "counts": {k: runs[0][k] for k in ("bytes", "lines", "tokens", "exprs", "decls", "oir_insts", "oir_funcs")},
        "phases": {},
    }
    for p in PHASES:
        ph = [r["phases"][p] for r in runs]
        s["phases"][p] = {
            "median_ns": statistics.median(x["median_ns"] for x in ph),
            "cv": cv([x["median_ns"] for x in ph]),
            "instructions": statistics.median(x["instructions_median"] for x in ph),
            "alloc_bytes": ph[0]["alloc_bytes"],
            "alloc_calls": ph[0]["alloc_calls"],
            "peak_live": ph[0]["peak_live"],
            "retained": ph[0]["retained"],
        }
    return s


def main():
    os.makedirs(RAW, exist_ok=True)
    for b in (VILI, DIFFTEST):
        if not os.path.exists(b):
            sys.exit(f"missing binary {b}")
    summary = {
        "label": LABEL,
        "date": time.strftime("%Y-%m-%d %H:%M:%S"),
        "vili": VILI,
        "difftest": DIFFTEST,
        "vili_version": run([VILI, "--version"]).stdout.strip(),
        "procs": PROCS,
        "workloads": {},
    }
    for name, file, reps in WORKLOADS:
        path = os.path.join(WL, file)
        if not os.path.exists(path):
            sys.exit(f"missing workload {path} (regenerate with m1/bench)")
        runs = frontend_runs(name, path, reps, PROCS, "")
        fs = summarize_frontend(runs)
        retries = 0
        while fs["frontend_cv"] > 0.05 and retries < 2:
            retries += 1
            runs += frontend_runs(name, path, reps, PROCS, f"retry{retries}_")
            fs = summarize_frontend(runs)
        fs["retries"] = retries
        checks = check_runs(name, path, PROCS, "")
        fs["vili_check"] = {
            "real_s": statistics.median(c["real_s"] for c in checks),
            "max_rss": statistics.median(c["max_rss"] for c in checks),
            "peak_footprint": statistics.median(c["peak_footprint"] for c in checks),
            "instructions": statistics.median(c["instructions"] for c in checks),
        }
        summary["workloads"][name] = fs
        ph = fs["phases"]
        print(
            f"{name}: frontend {fs['frontend_ns'] / 1e6:.3f} ms (cv {fs['frontend_cv']:.3f}, retries {retries}); "
            + ", ".join(f"{p} {ph[p]['median_ns'] / 1e6:.3f}" for p in PHASES)
            + f"; alloc {fs['frontend_alloc_bytes']} B / {fs['frontend_alloc_calls']} calls; check rss {fs['vili_check']['max_rss']}",
            flush=True,
        )
    with open(os.path.join(OUT, "summary.json"), "w") as f:
        json.dump(summary, f, indent=1)


if __name__ == "__main__":
    main()
