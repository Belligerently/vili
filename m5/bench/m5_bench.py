#!/usr/bin/env python3
"""M5 benchmarks: standard-library-inclusive compilation and generated code.

Run from the project root with the system python3 in isolated mode:
    python3 -I m5/bench/m5_bench.py [counts] [e2e] [runtime] [--quick]
`counts` (instructions retired, peak RSS, Vili phases, sizes) is power-independent; `e2e`
and `runtime` measure wall time and require AC power (M0 method).

What is compared
  Every compiler builds the same unmodified source to an executable: official `odin build`
  at -o:none and -o:minimal, and `vili build --runtime` with each backend (native,
  native-baseline, cranelift; the last two are the M2 baseline and the temporary reference,
  compiled from the same verified OIR as native). Both compilers load, check and compile
  base:runtime and the imported core packages, each with its own minimum dependency set.
  The work is not identical: the official compiler implements the whole language, emits
  debug-free LLVM -O0/-O1 code and links its own startup; Vili implements a subset (M5
  limitations in the report) with its own pipeline. Numbers describe these builds, not
  general compiler speed.

Workloads (compilation)
  H1        `core:fmt` hello world (work/m5/hello/hello.odin, unmodified).
  p01..p12  the practical programs under m5/programs that Vili compiles (directories).
Generated code (section runtime): m5/bench/runtime/RS*.odin (core:slice + map, core:fmt into
a strings.Builder, core:strconv). Every executable must print the official output before
anything is measured; a mismatch is recorded and the workload is not measured.

Results: m5/results/m5-bench/ (raw/ holds every measurement, summary.json the medians).
VILI_BIN selects the Vili binary (default target/release/vili).
"""
import json
import os
import statistics
import sys
import time

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
QUICK = "--quick" in sys.argv
RESULTS = os.path.join(ROOT, "work", "m5bench-quick") if QUICK else os.path.join(ROOT, "m5", "results", "m5-bench")
os.environ["BENCH_RESULTS"] = RESULTS
sys.path.insert(0, os.path.join(ROOT, "m2", "bench"))
import bench as b2  # noqa: E402  (the M2 helpers: run, time_l, save, env_record, text_size, q)

b2.RAW = os.path.join(RESULTS, "raw")
ODIN = b2.ODIN
VILI = os.environ.get("VILI_BIN", os.path.join(ROOT, "target", "release", "vili"))
BACKENDS = ["native", "native-baseline", "cranelift"]
WORK = os.path.join(ROOT, "work", "m5bench")
SUMMARY = os.path.join(RESULTS, "summary.json")
SECTIONS = [a for a in sys.argv[1:] if not a.startswith("--")] or ["counts", "e2e", "runtime"]
COOLDOWN_S = 2
COUNT_REPS = 3 if QUICK else 5
PROGRAMS = ["p01_format", "p02_unicode", "p03_containers", "p04_generics", "p06_file_io", "p08_packages", "p09_callbacks", "p10_errors", "p11_strings_builder", "p12_parse_numbers"]


def workloads():
    w = {"H1": os.path.join(ROOT, "work", "m5", "hello", "hello.odin")}
    for p in PROGRAMS:
        w[p.split("_")[0]] = os.path.join(ROOT, "m5", "programs", p)
    for p in w.values():
        assert os.path.exists(p), f"missing workload {p}"
    return w


def lines_of(src):
    files = [src] if os.path.isfile(src) else [os.path.join(src, f) for f in os.listdir(src) if f.endswith(".odin")]
    return sum(sum(1 for _ in open(f)) for f in files)


def cv(xs):
    return statistics.pstdev(xs) / statistics.mean(xs) if len(xs) > 1 and statistics.mean(xs) else 0.0


def build_cmds(src, outdir, tag):
    file_flag = ["-file"] if os.path.isfile(src) else []
    cmds = {
        "official -o:none": [ODIN, "build", src, *file_flag, "-o:none", f"-out:{outdir}/{tag}.official_none"],
        "official -o:minimal": [ODIN, "build", src, *file_flag, "-o:minimal", f"-out:{outdir}/{tag}.official_minimal"],
    }
    for be in BACKENDS:
        cmds[f"vili {be}"] = [VILI, "build", "--runtime", src, "-o", f"{outdir}/{tag}.{be}", "--backend", be]
    return cmds


def exe_of(label, cmd):
    if label.startswith("official"):
        return next(a for a in cmd if a.startswith("-out:"))[5:]
    return cmd[cmd.index("-o") + 1]


def validate(src, outdir, tag):
    """Build with every compiler and compare stdout, stderr and status (run in `outdir`)."""
    cmds = build_cmds(src, outdir, tag)
    outs = {}
    for label, c in cmds.items():
        r = b2.run(c, cwd=outdir)
        if r.returncode != 0:
            return False, {label: r.stderr[-2000:]}, cmds
        e = b2.run([exe_of(label, c)], cwd=outdir)
        outs[label] = (e.stdout, e.stderr, e.returncode)
    return len(set(outs.values())) == 1, {k: [v[0][-300:], v[1][-300:], v[2]] for k, v in outs.items()}, cmds


def hyperfine(name, cmds, runs, warmup=3, cwd=None):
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
        r = b2.run(args, cwd=cwd)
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
        r = b2.run(cmd + ["--timings", tj], cwd=d)
        assert r.returncode == 0, r.stderr
        with open(tj) as f:
            samples.append(json.load(f))
    names = [p["name"] for p in samples[0]["phases"]]

    def med(name, key):
        vals = [next(x for x in s["phases"] if x["name"] == name).get(key) for s in samples]
        vals = [v for v in vals if v is not None]
        return statistics.median(vals) if vals else None

    return {n: {"ms": med(n, "ns") / 1e6, "instructions": med(n, "instructions")} for n in names}


def sec_counts(summary):
    """Instructions retired and peak RSS of each build (/usr/bin/time -l, median of
    COUNT_REPS), sizes, and Vili's per-phase breakdown. Independent of power state."""
    res = summary.setdefault("counts", {})
    for name, src in workloads().items():
        d = os.path.join(WORK, "counts", name)
        os.makedirs(d, exist_ok=True)
        ok, outs, cmds = validate(src, d, name)
        if not ok:
            print(f"== counts {name}: DIFFERENTIAL MISMATCH, not measured: {outs}", flush=True)
            res[name] = {"error": "differential mismatch", "outputs": outs}
            continue
        entry = {"lines": lines_of(src), "build": {}, "sizes": {}}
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
        entry["vili_phases"] = {be: vili_phases(cmds[f"vili {be}"], d, be) for be in ("native", "cranelift") if be in BACKENDS}
        b2.save(f"counts_{name}.json", entry)
        for v in entry["build"].values():
            v.pop("reps", None)
        res[name] = entry
        print(
            f"== counts {name}: "
            + ", ".join(f"{k} {v['instructions_median'] / 1e6:.0f}M instr / {v['max_rss_median_bytes'] / 2**20:.0f} MiB" for k, v in entry["build"].items()),
            flush=True,
        )


def sec_e2e(summary):
    res = summary.setdefault("e2e", {})
    for name, src in workloads().items():
        d = os.path.join(WORK, "e2e", name)
        os.makedirs(d, exist_ok=True)
        ok, outs, cmds = validate(src, d, name)
        if not ok:
            print(f"== e2e {name}: DIFFERENTIAL MISMATCH, not timed: {outs}", flush=True)
            res[name] = {"error": "differential mismatch", "outputs": outs}
            continue
        runs = 3 if QUICK else 10
        hf = hyperfine(f"e2e_{name}", [(label, " ".join(b2.q(x) for x in c)) for label, c in cmds.items()], runs, cwd=d)
        res[name] = {"build": {k: {x: y for x, y in v.items() if x not in ("times", "rss")} for k, v in hf.items()}}
        b2.save(f"e2e_{name}.json", {"build": hf})
        print(f"== e2e {name}: " + ", ".join(f"{k} {v['median_s'] * 1e3:.1f} ms (cv {v['cv']:.1%})" for k, v in hf.items()), flush=True)
        time.sleep(COOLDOWN_S)


def sec_runtime(summary):
    res = summary.setdefault("runtime", {})
    d = os.path.join(WORK, "runtime")
    os.makedirs(d, exist_ok=True)
    rdir = os.path.join(ROOT, "m5", "bench", "runtime")
    for f in sorted(os.listdir(rdir)):
        if not f.endswith(".odin"):
            continue
        name = f[: -len(".odin")]
        ok, outs, cmds = validate(os.path.join(rdir, f), d, name)
        if not ok:
            print(f"== runtime {name}: DIFFERENTIAL MISMATCH, not timed: {outs}", flush=True)
            res[name] = {"error": "differential mismatch", "outputs": outs}
            continue
        sizes = {label: {"exe_bytes": os.path.getsize(exe_of(label, c)), "text_bytes": b2.text_size(exe_of(label, c))} for label, c in cmds.items()}
        entry = {"output": outs["official -o:none"][0].strip(), "sizes": sizes}
        runs = 3 if QUICK else 10
        hf = hyperfine(f"runtime_{name}", [(label, b2.q(exe_of(label, c))) for label, c in cmds.items()], runs, warmup=2, cwd=d)
        entry["run"] = {k: {x: y for x, y in v.items() if x not in ("times", "rss")} for k, v in hf.items()}
        print(f"== runtime {name}: " + ", ".join(f"{k} {v['median_s'] * 1e3:.0f} ms (cv {v['cv']:.1%})" for k, v in hf.items()), flush=True)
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
    print(f"thermal before: {b2.thermal()!r}", flush=True)
    for s in SECTIONS:
        {"counts": sec_counts, "e2e": sec_e2e, "runtime": sec_runtime}[s](summary)
        with open(SUMMARY, "w") as f:
            json.dump(summary, f, indent=1)
    print(f"thermal after: {b2.thermal()!r}", flush=True)


if __name__ == "__main__":
    main()
