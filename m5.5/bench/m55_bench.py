#!/usr/bin/env python3
"""M5.5 release benchmarks (step 9), on the release candidate. The M5 harness
(m5/bench/m5_bench.py) is reused unchanged in method: the same workloads, the same
differential check before any measurement, the same hyperfine retry rule and the same AC
power requirement for wall times, unless --on-battery records the owner's waiver.

Two runs, reported separately:
    python3 -I m5.5/bench/m55_bench.py official VILI_BIN [counts] [e2e] [runtime]
        The release candidate (native-only, VILI_BIN) against official -o:none and -o:minimal.
        Results: m5.5/results/bench/official/.
    python3 -I m5.5/bench/m55_bench.py backends VILI_BIN [counts] [e2e]
        The backends of one development build (native, native-baseline, cranelift), with
        official kept only as the differential oracle. Results: m5.5/results/bench/backends/.
    python3 -I m5.5/bench/m55_bench.py throughput VILI_BIN
        Backend throughput: OIR instructions per second of the codegen phase (median of 5),
        per workload and backend. Results: m5.5/results/bench/throughput.json.

The work is not equal: Vili implements a subset of Odin, checks library code on demand,
emits no debug information and does not optimize. The numbers describe these builds of these
programs only.
"""
import json
import os
import re
import statistics
import subprocess
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
mode, vili = sys.argv[1], os.path.abspath(sys.argv[2])
sections = [a for a in sys.argv[3:] if a != "--on-battery"]
# --on-battery: the owner waived the AC requirement for wall times on 2026-12-16 (Apple
# Silicon runs at the same clocks on battery while Low Power Mode is off). The waiver is
# recorded in the summary; Low Power Mode must still be off.
ON_BATTERY = "--on-battery" in sys.argv[3:]
os.environ["VILI_BIN"] = vili
sys.argv = [sys.argv[0]] + sections
sys.path.insert(0, os.path.join(ROOT, "m5", "bench"))
import m5_bench as m5  # noqa: E402

# M55_BENCH_OUT (M5.5 hardening): another results directory, so that a later measurement
# does not replace the recorded release-candidate results.
out = os.path.abspath(os.environ.get("M55_BENCH_OUT", os.path.join(ROOT, "m5.5", "results", "bench")))


def configure(sub, backends):
    m5.RESULTS = os.path.join(out, sub)
    m5.b2.RAW = os.path.join(m5.RESULTS, "raw")
    m5.SUMMARY = os.path.join(m5.RESULTS, "summary.json")
    m5.WORK = os.path.join(ROOT, "work", "m55bench", sub)
    m5.BACKENDS = backends
    m5.VILI = vili


def throughput():
    backends = [b for b in ("native", "native-baseline", "cranelift") if b in subprocess.run([vili, "--backends"], capture_output=True, text=True).stdout.split()]
    res = {"vili": vili, "backends": backends, "workloads": {}}
    work = os.path.join(ROOT, "work", "m55bench", "throughput")
    os.makedirs(work, exist_ok=True)
    for name, src in m5.workloads().items():
        oir = os.path.join(work, f"{name}.oir")
        subprocess.run([vili, "build", src, "-out:" + os.path.join(work, name), "--emit-oir", oir], check=True, capture_output=True)
        n = sum(1 for line in open(oir) if line.startswith("  ") and not re.match(r"  (locals|slots) ", line))
        entry = {"oir_instructions": n}
        for be in backends:
            ms = []
            for i in range(5):
                tj = os.path.join(work, f"{name}.{be}.{i}.json")
                subprocess.run([vili, "build", src, "-out:" + os.path.join(work, f"{name}.{be}"), "--backend", be, "--timings", tj], check=True, capture_output=True)
                ph = {p["name"]: p for p in json.load(open(tj))["phases"]}
                ms.append(ph["codegen"]["ns"] / 1e6)
            med = statistics.median(ms)
            entry[be] = {"codegen_ms_median": med, "codegen_ms": ms, "minst_per_s": n / med / 1e3}
        res["workloads"][name] = entry
        print(f"== throughput {name}: {n} OIR instructions; " + ", ".join(f"{be} {entry[be]['codegen_ms_median']:.1f} ms = {entry[be]['minst_per_s']:.1f} M/s" for be in backends), flush=True)
    os.makedirs(out, exist_ok=True)
    with open(os.path.join(out, "throughput.json"), "w") as f:
        json.dump(res, f, indent=1)


def run_m5():
    if not ON_BATTERY:
        m5.main()
        return
    if re.search(r"lowpowermode\s+1", subprocess.run(["pmset", "-g"], capture_output=True, text=True).stdout):
        sys.exit("--on-battery: Low Power Mode is on; turn it off or measure on AC power")
    # m5.main without its AC check; everything else is the M5 code path unchanged.
    os.makedirs(m5.b2.RAW, exist_ok=True)
    os.makedirs(m5.WORK, exist_ok=True)
    summary = {}
    if os.path.exists(m5.SUMMARY):
        with open(m5.SUMMARY) as f:
            summary = json.load(f)
    summary.setdefault("env", {})[m5.time.strftime("%Y-%m-%dT%H:%M:%S")] = {**m5.b2.env_record(), "sections": m5.SECTIONS, "vili": m5.VILI, "power_waiver": "wall times on battery by owner decision 2026-12-16; Low Power Mode off"}
    print(f"thermal before: {m5.b2.thermal()!r}", flush=True)
    for s in m5.SECTIONS:
        {"counts": m5.sec_counts, "e2e": m5.sec_e2e, "runtime": m5.sec_runtime}[s](summary)
        with open(m5.SUMMARY, "w") as f:
            json.dump(summary, f, indent=1)
    print(f"thermal after: {m5.b2.thermal()!r}", flush=True)


if mode == "official":
    configure("official", ["native"])
    m5.SECTIONS = sections or ["counts", "e2e", "runtime"]
    run_m5()
elif mode == "backends":
    configure("backends", ["native", "native-baseline", "cranelift"])
    m5.SECTIONS = sections or ["counts", "e2e"]
    run_m5()
elif mode == "throughput":
    throughput()
else:
    sys.exit(__doc__)
