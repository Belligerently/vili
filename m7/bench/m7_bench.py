#!/usr/bin/env python3
"""M7 benchmarks.

    python3 -I m7/bench/m7_bench.py VILI_BIN regress     alpha.2 vs this tree on the M6 workloads
    python3 -I m7/bench/m7_bench.py VILI_BIN projects    real projects vs official (wall clock)

`regress` checks that M7 preserved alpha.2's performance. It builds the M6 paired workloads
(m6/workloads/pairs) and the M5 standard-library workloads with this tree's Vili and with
alpha.2 ($M7_VILI_ALPHA2, default work/m7/alpha2/target/release/vili, built from the tag
v0.1.0-alpha.2 by `git archive`), both with the native backend. It measures:
  - compile cost: instructions retired and peak RSS of the compiler process, median of 3;
  - generated code: instructions retired by the program, median of 3, and __text size.
Instructions retired are counted by the CPU and barely vary between runs, so this section
does not depend on the power source or on other load. The same is measured for official Odin
(-o:none, -o:minimal), so the comparison with official is recorded too, including where Vili
is slower. All outputs of a workload must be identical, or nothing is measured.

`projects` measures wall-clock build time (hyperfine: 1 warm-up, 5 runs), compiler peak RSS
and instructions retired (/usr/bin/time -l), and executable size. It builds the unmodified
real projects with Vili (native), alpha.2 (native, recorded as failing where it cannot build
them) and official Odin (-o:none, -o:minimal). Every build gets the same pinned core: and
collections. A batch whose coefficient of variation is above 5% is re-run at most twice;
every batch is kept in the raw data.

Results go to $M7_BENCH_OUT (default m7/results/bench); the repository path is written as
<repo> and the home directory as ~.
"""
import json
import os
import platform
import re
import statistics
import subprocess
import sys
import time

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
ODIN = os.path.join(ROOT, "third_party", "odin-release", "odin-macos-arm64-nightly+2026-12-01", "odin")
ODIN_ROOT = os.path.join(ROOT, "third_party", "odin")
PAIRS = os.path.join(ROOT, "m6", "workloads", "pairs")
STDLIB = {"RS1": "m5/bench/runtime/RS1_sort_map.odin", "RS2": "m5/bench/runtime/RS2_fmt_builder.odin", "RS3": "m5/bench/runtime/RS3_strconv.odin"}
CORPUS = os.path.join(ROOT, "third_party", "corpus")

VILI = os.path.abspath(sys.argv[1])
ALPHA2 = os.path.abspath(os.environ.get("M7_VILI_ALPHA2", os.path.join(ROOT, "work", "m7", "alpha2", "target", "release", "vili")))
SECTION = sys.argv[2]
OUT = os.path.abspath(os.environ.get("M7_BENCH_OUT", os.path.join(ROOT, "m7", "results", "bench")))
WORK = os.path.join(ROOT, "work", "m7bench")
RAW = os.path.join(OUT, "raw")
ENV = dict(os.environ, ODIN_ROOT=ODIN_ROOT)

PROJECTS = {
    # name: (source directory, extra arguments shared by every compiler)
    "ols": (os.path.join(CORPUS, "ols", "src"), ["-collection:src=" + os.path.join(CORPUS, "ols", "src")]),
    "odin-http": (os.path.join(CORPUS, "odin-http", "examples", "minimal"), []),
}
PROJECT_CONFIGS = ["vili native", "vili-alpha2 native", "official -o:none", "official -o:minimal"]


def run(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, env=ENV, **kw)


def vili_of(tool):
    return {"vili": VILI, "vili-alpha2": ALPHA2}[tool]


def build_cmd(config, src, exe, directory=False, extra=()):
    tool, opt = config.split(" ", 1)
    if tool == "official":
        return [ODIN, "build", src, *([] if directory else ["-file"]), opt, "-out:" + exe, *extra]
    return [vili_of(tool), "build", src, "-o", exe, "--backend", opt, *extra]


def time_l(cmd):
    """(instructions retired, peak RSS bytes, stdout) of one run under /usr/bin/time -l, or
    None when the command fails."""
    r = run(["/usr/bin/time", "-l", *cmd])
    if r.returncode != 0:
        return None
    ins = int(re.search(r"(\d+)\s+instructions retired", r.stderr).group(1))
    rss = int(re.search(r"(\d+)\s+maximum resident set size", r.stderr).group(1))
    return ins, rss, r.stdout


def text_size(exe):
    m = re.search(r"Section __text: (\d+)", run(["size", "-m", exe]).stdout)
    return int(m.group(1)) if m else None


def env_info():
    git = lambda *a: subprocess.run(["git", "-C", ROOT, *a], capture_output=True, text=True).stdout.strip()
    return {
        "vili": run([VILI, "--version"]).stdout.strip(),
        "vili_tree": git("rev-parse", "HEAD") + (" + uncommitted changes" if git("status", "--porcelain", "--", "crates") else ""),
        "vili_alpha2": run([ALPHA2, "--version"]).stdout.strip(),
        "official": run([ODIN, "version"]).stdout.strip(),
        "machine": platform.machine(),
        "chip": subprocess.run(["sysctl", "-n", "machdep.cpu.brand_string"], capture_output=True, text=True).stdout.strip(),
        "memory_bytes": int(subprocess.run(["sysctl", "-n", "hw.memsize"], capture_output=True, text=True).stdout.strip()),
        "macos": run(["sw_vers", "-productVersion"]).stdout.strip(),
        "power": run(["pmset", "-g", "batt"]).stdout.splitlines()[0],
        "low_power_mode": run(["pmset", "-g"]).stdout.count("lowpowermode         1") > 0,
        "time": time.strftime("%Y-%m-%d %H:%M:%S"),
    }


def save(name, data):
    os.makedirs(OUT, exist_ok=True)
    text = json.dumps(data, indent=1).replace(ROOT, "<repo>").replace(os.path.expanduser("~"), "~")
    with open(os.path.join(OUT, name), "w") as f:
        f.write(text + "\n")


def workloads():
    w = {n[:-5]: os.path.join(PAIRS, n) for n in sorted(os.listdir(PAIRS)) if n.endswith(".odin")}
    w.update({n: os.path.join(ROOT, p) for n, p in STDLIB.items()})
    return w


def regress():
    os.makedirs(WORK, exist_ok=True)
    res = {"env": env_info(), "metric": "medians of 3: compiler instructions retired and peak RSS; program instructions retired; __text bytes", "workloads": {}}
    bad = []
    for name, src in workloads().items():
        exes, outs, row = {}, {}, {}
        for cfg in ["official -o:none", "official -o:minimal", "vili native", "vili-alpha2 native"]:
            exe = os.path.join(WORK, f"{name}.{cfg.replace(' ', '_').replace(':', '')}")
            comp = [time_l(build_cmd(cfg, src, exe)) for _ in range(3)]
            if any(c is None for c in comp):
                bad.append(f"{name}: {cfg} failed to build")
                continue
            r = subprocess.run([exe], capture_output=True, text=True)
            outs[cfg] = (r.returncode, r.stdout)
            exes[cfg] = exe
            runs = [time_l([exe]) for _ in range(3)]
            row[cfg] = {
                "compile_instructions": statistics.median(c[0] for c in comp),
                "compile_instructions_runs": [c[0] for c in comp],
                "compile_peak_rss": statistics.median(c[1] for c in comp),
                "run_instructions": statistics.median(x[0] for x in runs),
                "run_instructions_runs": [x[0] for x in runs],
                "text_bytes": text_size(exe),
            }
        ref = outs.get("official -o:none")
        diff = [c for c, o in outs.items() if o != ref]
        if diff:
            bad.append(f"{name}: {diff} differ from official -o:none")
            continue
        a, m = row["vili-alpha2 native"], row["vili native"]
        o = row["official -o:none"]
        print(f"== {name}: vs alpha.2: compile {m['compile_instructions'] / a['compile_instructions']:.3f}x, run {m['run_instructions'] / a['run_instructions']:.3f}x, text {m['text_bytes'] / a['text_bytes']:.3f}x; vs official -o:none: compile {m['compile_instructions'] / o['compile_instructions']:.2f}x, run {m['run_instructions'] / o['run_instructions']:.2f}x", flush=True)
        res["workloads"][name] = row
    res["failures"] = bad
    save("regress.json", res)
    if bad:
        raise SystemExit("regress: " + "; ".join(bad))


def hyperfine(cmd, out_json):
    r = subprocess.run(["hyperfine", "--warmup", "1", "--runs", "5", "--export-json", out_json, "--", " ".join(f"'{c}'" for c in cmd)], capture_output=True, text=True, env=ENV)
    if r.returncode != 0:
        return None
    with open(out_json) as f:
        text = f.read()
    with open(out_json, "w") as f:  # no machine-specific paths in the kept raw data
        f.write(text.replace(ROOT, "<repo>").replace(os.path.expanduser("~"), "~"))
    r = json.loads(text)["results"][0]
    if "times" in r:  # hyperfine 1.x
        return r
    # hyperfine 2.x: per-run measurements and a summary per metric.
    times = [m["time_wall_clock"]["value"] for m in r["measurements"]]
    return {"times": times, "median": statistics.median(times), "mean": statistics.mean(times), "stddev": statistics.stdev(times), "min": min(times), "max": max(times)}


def projects():
    os.makedirs(WORK, exist_ok=True)
    os.makedirs(RAW, exist_ok=True)
    res = {"env": env_info(), "method": "hyperfine --warmup 1 --runs 5 (wall clock); /usr/bin/time -l (one run: instructions retired, peak RSS); batches with CV > 5% re-run at most twice", "projects": {}}
    for name, (src, extra) in PROJECTS.items():
        row = {}
        for cfg in PROJECT_CONFIGS:
            exe = os.path.join(WORK, f"proj-{name}.{cfg.replace(' ', '_').replace(':', '')}")
            cmd = build_cmd(cfg, src, exe, directory=True, extra=extra)
            first = time_l(cmd)
            if first is None:
                r = run(cmd)
                row[cfg] = {"builds": False, "error": (r.stderr or r.stdout).strip().splitlines()[0][:300] if (r.stderr or r.stdout).strip() else f"exit {r.returncode}"}
                print(f"== {name}: {cfg}: does not build", flush=True)
                continue
            batches = []
            for attempt in range(3):
                tag = f"{name}.{cfg.replace(' ', '_').replace(':', '')}.{attempt}"
                h = hyperfine(cmd, os.path.join(RAW, f"proj-{tag}.json"))
                cv = statistics.stdev(h["times"]) / statistics.mean(h["times"])
                batches.append({"median_s": h["median"], "mean_s": h["mean"], "stddev_s": h["stddev"], "min_s": h["min"], "max_s": h["max"], "cv": cv, "times_s": h["times"]})
                if cv <= 0.05:
                    break
            final = batches[-1]
            row[cfg] = {"builds": True, "wall_median_s": final["median_s"], "wall_cv": final["cv"], "batches": batches, "instructions": first[0], "peak_rss": first[1], "exe_bytes": os.path.getsize(exe)}
            print(f"== {name}: {cfg}: {final['median_s'] * 1000:.0f} ms (cv {final['cv'] * 100:.1f}%, {len(batches)} batch(es)), rss {first[1] / 2**20:.0f} MiB", flush=True)
        res["projects"][name] = row
    save("projects.json", res)


if __name__ == "__main__":
    {"regress": regress, "projects": projects}[SECTION]()
