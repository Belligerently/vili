#!/usr/bin/env python3
"""M4 benchmarks: compilation and generated code with the real base:runtime.

Run from the project root with the system python3 in isolated mode:
    python3 -I m4/bench/m4_bench.py [counts] [e2e] [runtime] [--quick]
`counts` is power-independent (instructions retired and peak RSS) and may run on battery;
`e2e` and `runtime` measure wall time and require AC power (m4/bench/m4_timed.sh runs them
with the M2 and M3 suites).

Equivalent work vs subset comparisons
  Since M4, `vili build --runtime` loads, checks and compiles the official base:runtime with
  the program, as the official compiler always does: both compile the same sources to an
  executable with the same behaviour (validated below). Labels "vili <backend>" are these
  runtime builds. The work is still not identical:
    * the official compiler implements the whole language and links its own startup code,
      Vili a subset;
    * each compiler applies its own minimum dependency set (both compile only what the
      program reaches);
    * official -o:none uses LLVM at -O0; Vili's native backend has its own pipeline.
  "vili native (subset)" is the M1-M3 mode without the runtime: Vili compiles only the
  program and emits `main` directly. Comparing it with official is a subset comparison,
  shown for continuity with M2/M3 and to measure the cost of the runtime.

Workloads
  R0     `main :: proc() {}`: the fixed cost of the runtime.
  R1     hello world through runtime.print_string.
  S3-S5  M1 scalar synthetic programs, ~1k/10k/100k lines (work/m1bench).
  A1-A3  M3B aggregate-heavy programs, ~1k/10k/100k lines (work/m3bbench, `difftest
         sem-emit` 50/500/5000 seed 3).
  Generated code (section runtime): RA1-RA5 (m3/bench/runtime, M3B) and RM1-RM3
  (m4/bench/runtime: maps, dynamic arrays, strings/any through the runtime), built in
  runtime mode by every compiler. Every executable must produce the official output
  before anything is measured.

Results: m4/results/m4-bench/ (raw/ holds every measurement, summary.json the medians).
VILI_BIN selects the Vili binary.
"""
import json
import os
import re
import statistics
import sys
import time

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
QUICK = "--quick" in sys.argv
RESULTS = os.path.join(ROOT, "work", "m4bench-quick") if QUICK else os.path.join(ROOT, "m4", "results", "m4-bench")
os.environ["BENCH_RESULTS"] = RESULTS
sys.path.insert(0, os.path.join(ROOT, "m2", "bench"))
import bench as b2  # noqa: E402  (the M2 helpers: run, time_l, save, env_record, text_size)

b2.RAW = os.path.join(RESULTS, "raw")
ODIN, VILI = b2.ODIN, b2.ODINC
BACKENDS = ["native", "native-baseline", "cranelift"]
WORK = os.path.join(ROOT, "work", "m4bench")
SUMMARY = os.path.join(RESULTS, "summary.json")
SECTIONS = [a for a in sys.argv[1:] if not a.startswith("--")] or ["counts", "e2e", "runtime"]
COOLDOWN_S = 2
COUNT_REPS = 3 if QUICK else 5

R0 = "package main\n\nmain :: proc() {}\n"
R1 = 'package main\n\nimport "base:runtime"\n\nmain :: proc() {\n\truntime.print_string("Hellope!\\n")\n}\n'


def workloads():
    w = {}
    for name, src in (("R0", R0), ("R1", R1)):
        p = os.path.join(WORK, f"{name}.odin")
        with open(p, "w") as f:
            f.write(src)
        w[name] = p
    for name, f in (("S3", "S3_synth_1k"), ("S4", "S4_synth_10k"), ("S5", "S5_synth_100k")):
        w[name] = os.path.join(ROOT, "work", "m1bench", f"{f}.odin")
    for name in ("A1", "A2", "A3"):
        w[name] = os.path.join(ROOT, "work", "m3bbench", f"{name}.odin")
    for p in w.values():
        assert os.path.exists(p), f"missing workload {p} (run the M2/M3 suites once to generate it)"
    return w


def cv(xs):
    return statistics.pstdev(xs) / statistics.mean(xs) if len(xs) > 1 and statistics.mean(xs) else 0.0


def build_cmds(src, outdir, tag, subset=True):
    cmds = {
        "official -o:none": [ODIN, "build", src, "-file", "-o:none", f"-out:{outdir}/{tag}.official_none"],
        "official -o:minimal": [ODIN, "build", src, "-file", "-o:minimal", f"-out:{outdir}/{tag}.official_minimal"],
    }
    for be in BACKENDS:
        cmds[f"vili {be}"] = [VILI, "build", "--runtime", src, "-o", f"{outdir}/{tag}.{be}", "--backend", be]
    if subset:
        cmds["vili native (subset)"] = [VILI, "build", src, "-o", f"{outdir}/{tag}.subset", "--backend", "native"]
    return cmds


def exe_of(label, cmd):
    if label.startswith("official"):
        return next(a for a in cmd if a.startswith("-out:"))[5:]
    return cmd[cmd.index("-o") + 1]


def validate(src, outdir, tag, subset=True, env=None):
    """Build with every compiler and compare stdout, stderr and status; returns (ok, outputs, cmds)."""
    cmds = build_cmds(src, outdir, tag, subset)
    outs = {}
    for label, c in cmds.items():
        r = b2.run(c, cwd=outdir)
        if r.returncode != 0:
            return False, {label: r.stderr[-2000:]}, cmds
        e = b2.run([exe_of(label, c)], env=env)
        outs[label] = (e.stdout, e.stderr, e.returncode)
    return len(set(outs.values())) == 1, {k: [v[0][-300:], v[1][-300:], v[2]] for k, v in outs.items()}, cmds


def hyperfine(name, cmds, runs, warmup=3, env=None):
    """hyperfine with the M0 retry rule (a cell with CV > 5% is re-measured at most twice;
    every attempt is kept and the median pools all runs)."""
    res = {}
    for attempt in range(3):
        todo = [(label, c) for label, c in cmds if attempt == 0 or res[label]["cv"] > 0.05]
        if not todo:
            break
        out = os.path.join(b2.RAW, f"hyperfine_{name}{'' if attempt == 0 else f'_retry{attempt}'}.json")
        args = ["hyperfine", "-N", "--warmup", str(warmup), "--runs", str(runs), "--export-json", out]
        for label, c in todo:
            args += ["-n", label, c]
        r = b2.run(args, env=env)
        if r.returncode != 0:
            raise RuntimeError(r.stderr)
        with open(out) as f:
            data = json.load(f)
        for x in data["results"]:
            label = x.get("name") or x["command"]
            prev = res.get(label, {"times": [], "attempt_cvs": [], "rss": []})
            run_times = [m["time_wall_clock"]["value"] for m in x["measurements"]]
            times = prev["times"] + run_times
            rss = prev["rss"] + [x["summary"]["memory_peak_resident"]["median"]]
            res[label] = {
                "times": times,
                "attempt_cvs": prev["attempt_cvs"] + [cv(run_times)],
                "rss": rss,
                "median_s": statistics.median(times),
                "min_s": min(times),
                "cv": cv(times),
                "peak_rss_median_bytes": statistics.median(rss),
                "instructions_median": x["summary"].get("instructions", {}).get("median"),
            }
    return res


def vili_phases(cmd, d, tag):
    samples = []
    for i in range(COUNT_REPS):
        tj = os.path.join(d, f"timings_{tag}_{i}.json")
        r = b2.run(cmd + ["--timings", tj])
        assert r.returncode == 0, r.stderr
        with open(tj) as f:
            samples.append(json.load(f))
    names = [p["name"] for p in samples[0]["phases"]]

    def med(name, key):
        vals = [next(x for x in s["phases"] if x["name"] == name).get(key) for s in samples]
        vals = [v for v in vals if v is not None]
        return statistics.median(vals) if vals else None

    return {n: {"ms": med(n, "ns") / 1e6, "instructions": med(n, "instructions")} for n in names}


# ------------------------------------------------------------------ section: counts
def sec_counts(summary):
    """Instructions retired and peak RSS of each build (/usr/bin/time -l, median of
    COUNT_REPS), and Vili's per-phase breakdown. Independent of power state."""
    res = summary.setdefault("counts", {})
    for name, src in workloads().items():
        d = os.path.join(WORK, "counts", name)
        os.makedirs(d, exist_ok=True)
        subset = name != "R1"
        ok, outs, cmds = validate(src, d, name, subset)
        if not ok:
            print(f"== counts {name}: DIFFERENTIAL MISMATCH, not measured: {outs}", flush=True)
            res[name] = {"error": "differential mismatch", "outputs": outs}
            continue
        entry = {"lines": sum(1 for _ in open(src)), "build": {}, "sizes": {}}
        for label, c in cmds.items():
            reps = []
            for _ in range(COUNT_REPS):
                r = b2.run(["/usr/bin/time", "-l"] + c, cwd=d)
                assert r.returncode == 0, r.stderr[-500:]
                reps.append(b2.time_l(r.stderr))
            entry["build"][label] = {
                "instructions_median": statistics.median(x["instructions_retired"] for x in reps),
                "max_rss_median_bytes": statistics.median(x["max_rss_bytes"] for x in reps),
                "wall_median_s": statistics.median(x["wall_s"] for x in reps),
                "reps": reps,
            }
            exe = exe_of(label, c)
            entry["sizes"][label] = {"exe_bytes": os.path.getsize(exe), "text_bytes": b2.text_size(exe)}
        entry["vili_phases"] = {be: vili_phases(cmds[f"vili {be}"], d, be) for be in ("native", "cranelift")}
        if subset:
            entry["vili_phases"]["native (subset)"] = vili_phases(cmds["vili native (subset)"], d, "subset")
        res[name] = {k: v for k, v in entry.items()}
        b2.save(f"counts_{name}.json", entry)
        print(
            f"== counts {name}: "
            + ", ".join(f"{k} {v['instructions_median'] / 1e6:.0f}M instr / {v['max_rss_median_bytes'] / 2**20:.0f} MiB" for k, v in entry["build"].items()),
            flush=True,
        )
        for v in res[name]["build"].values():
            v.pop("reps", None)


# ------------------------------------------------------------------ section: e2e
def sec_e2e(summary):
    res = summary.setdefault("e2e", {})
    for name, src in workloads().items():
        d = os.path.join(WORK, "e2e", name)
        os.makedirs(d, exist_ok=True)
        ok, outs, cmds = validate(src, d, name, name != "R1")
        if not ok:
            print(f"== e2e {name}: DIFFERENTIAL MISMATCH, not timed: {outs}", flush=True)
            res[name] = {"error": "differential mismatch", "outputs": outs}
            continue
        runs = 3 if QUICK else (5 if name in ("S5", "A3") else 10)
        hf = hyperfine(f"e2e_{name}", [(label, " ".join(b2.q(x) for x in c)) for label, c in cmds.items()], runs)
        res[name] = {"build": {k: {x: y for x, y in v.items() if x not in ("times", "rss")} for k, v in hf.items()}}
        b2.save(f"e2e_{name}.json", {"build": hf})
        print(f"== e2e {name}: " + ", ".join(f"{k} {v['median_s'] * 1e3:.1f} ms (cv {v['cv']:.1%})" for k, v in hf.items()), flush=True)
        time.sleep(COOLDOWN_S)


# ------------------------------------------------------------------ section: runtime
def sec_runtime(summary):
    res = summary.setdefault("runtime", {})
    d = os.path.join(WORK, "runtime")
    os.makedirs(d, exist_ok=True)
    with open(os.path.join(d, "bench_rt.c"), "w") as f:
        f.write(b2.RT_C)
    r = b2.run(["clang", "-O2", "-c", "-arch", "arm64", os.path.join(d, "bench_rt.c"), "-o", os.path.join(d, "bench_rt.o")])
    assert r.returncode == 0, r.stderr
    progs = {}
    for sub in (os.path.join(ROOT, "m3", "bench", "runtime"), os.path.join(ROOT, "m4", "bench", "runtime")):
        for f in sorted(os.listdir(sub)):
            if f.endswith(".odin.body"):
                with open(os.path.join(sub, f)) as fh:
                    body = fh.read()
                m = re.search(r"^// BENCH_N: (\d+)", body, re.M)
                progs[f[: -len(".odin.body")]] = (b2.RT_HEAD + body, int(m.group(1)) if m else 1000)
    for name, (src, n) in progs.items():
        p = os.path.join(d, f"{name}.odin")
        with open(p, "w") as f:
            f.write(src)
        ok, outs, cmds = validate(p, d, name, subset=False, env={"BENCH_N": str(n)})
        if not ok:
            print(f"== runtime {name}: DIFFERENTIAL MISMATCH, not timed: {outs}", flush=True)
            res[name] = {"error": "differential mismatch", "outputs": outs}
            continue
        sizes = {label: {"exe_bytes": os.path.getsize(exe_of(label, c)), "text_bytes": b2.text_size(exe_of(label, c))} for label, c in cmds.items()}
        entry = {"bench_n": n, "output": outs["official -o:none"][0].strip(), "sizes": sizes}
        runs = 3 if QUICK else 10
        hf = hyperfine(f"runtime_{name}", [(label, b2.q(exe_of(label, c))) for label, c in cmds.items()], runs, warmup=2, env={"BENCH_N": str(n)})
        entry["run"] = {k: {x: y for x, y in v.items() if x not in ("times", "rss")} for k, v in hf.items()}
        print(f"== runtime {name} (n={n}): " + ", ".join(f"{k} {v['median_s'] * 1e3:.0f} ms (cv {v['cv']:.1%})" for k, v in hf.items()), flush=True)
        res[name] = entry
        b2.save(f"runtime_{name}.json", entry)
        time.sleep(COOLDOWN_S)


def main():
    timed = [s for s in SECTIONS if s in ("e2e", "runtime")]
    if timed and not QUICK and "AC Power" not in b2.run(["pmset", "-g", "batt"]).stdout:
        sys.exit(f"sections {timed} measure wall time and need AC power (M0 method); 'counts' does not")
    os.makedirs(b2.RAW, exist_ok=True)
    os.makedirs(WORK, exist_ok=True)
    summary = {}
    if os.path.exists(SUMMARY):
        with open(SUMMARY) as f:
            summary = json.load(f)
    summary.setdefault("env", {})[time.strftime("%Y-%m-%dT%H:%M:%S")] = {**b2.env_record(), "sections": SECTIONS, "vili": VILI}
    for s in SECTIONS:
        {"counts": sec_counts, "e2e": sec_e2e, "runtime": sec_runtime}[s](summary)
        with open(SUMMARY, "w") as f:
            json.dump(summary, f, indent=1)
    print(f"thermal after: {b2.thermal()!r}", flush=True)


if __name__ == "__main__":
    main()
