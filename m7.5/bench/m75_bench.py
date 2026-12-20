#!/usr/bin/env python3
"""M7.5 benchmarks: alpha.2, M7 and M7.5 against official Odin -o:none and -o:minimal.

    python3 -I m7.5/bench/m75_bench.py VILI_BIN regress    the 12 workloads (instructions, RSS, size, phases)
    python3 -I m7.5/bench/m75_bench.py VILI_BIN wall       the 12 workloads (wall clock: compile and run)
    python3 -I m7.5/bench/m75_bench.py VILI_BIN projects   ols and odin-http (wall clock, RSS, size)

The earlier Vili builds come from $M75_VILI_ALPHA2 and $M75_VILI_M7. Each is built with
`cargo build --release --locked` from a `git archive` export of tag v0.1.0-alpha.2 and of
commit 56e6739 (M7). All Vili builds use the native backend; official Odin is the dev-2026-12
release binary. ODIN_ROOT is the pinned upstream source for every compiler, so all of them
read the same core:.

The workloads are M7's: the 9 M6 paired workloads (m6/workloads/pairs) and the M5
standard-library workloads RS1-RS3. Every build of a workload must print the same output
and exit status as official -o:none, or that workload is not measured.

- regress: compiler instructions retired and peak RSS (median of 3, /usr/bin/time -l);
  instructions retired by the generated program (median of 3); __text bytes; and, from one
  extra Vili build with --timings, the instructions of each compiler phase (the codegen
  phase is the native backend).
- wall: hyperfine, 3 warm-ups and 10 runs, median, for each build and for each generated
  program. A batch whose coefficient of variation is above 5% is re-run at most twice;
  every batch is kept.
- projects: as wall, for building ols and odin-http's minimal example (directories), with
  instructions retired and peak RSS from one /usr/bin/time -l run and the executable size.

Results go to $M75_BENCH_OUT (default m7.5/results/bench); the repository path is written as
<repo> and the home directory as ~.
"""
import json
import os
import platform
import re
import shlex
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

VILI = {
    "m7.5": os.path.abspath(sys.argv[1]),
    "m7": os.path.abspath(os.environ["M75_VILI_M7"]),
    "alpha2": os.path.abspath(os.environ["M75_VILI_ALPHA2"]),
}
SECTION = sys.argv[2]
OUT = os.path.abspath(os.environ.get("M75_BENCH_OUT", os.path.join(ROOT, "m7.5", "results", "bench")))
WORK = os.path.join(ROOT, "work", "m75bench")
RAW = os.path.join(OUT, "raw")
ENV = dict(os.environ, ODIN_ROOT=ODIN_ROOT)


def scrub(text):
    """No machine-specific paths in the kept data: the Vili builds as <vili>, <vili-m7> and
    <vili-alpha2>, the repository as <repo>, the home directory as ~."""
    for k, v in VILI.items():
        text = text.replace(v, "<vili>" if k == "m7.5" else f"<vili-{k}>")
    return text.replace(ROOT, "<repo>").replace(os.path.expanduser("~"), "~")


CONFIGS = ["official -o:none", "official -o:minimal", "vili-m7.5 native", "vili-m7 native", "vili-alpha2 native"]

PROJECTS = {
    # name: (source directory, extra arguments shared by every compiler)
    "ols": (os.path.join(CORPUS, "ols", "src"), ["-collection:src=" + os.path.join(CORPUS, "ols", "src")]),
    "odin-http": (os.path.join(CORPUS, "odin-http", "examples", "minimal"), []),
}


def run(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, env=ENV, **kw)


def build_cmd(config, src, exe, directory=False, extra=()):
    tool, opt = config.split(" ", 1)
    if tool == "official":
        return [ODIN, "build", src, *([] if directory else ["-file"]), opt, "-out:" + exe, *extra]
    return [VILI[tool[len("vili-"):]], "build", src, "-o", exe, "--backend", opt, *extra]


def tag(cfg):
    return cfg.replace(" ", "_").replace(":", "")


def time_l(cmd):
    """(instructions retired, peak RSS bytes, stdout, exit status) of one run under
    /usr/bin/time -l; None when it could not be measured (a build that fails)."""
    r = run(["/usr/bin/time", "-l", *cmd])
    m = re.search(r"(\d+)\s+instructions retired", r.stderr)
    if m is None:
        return None
    rss = int(re.search(r"(\d+)\s+maximum resident set size", r.stderr).group(1))
    return int(m.group(1)), rss, r.stdout, r.returncode


def text_size(exe):
    m = re.search(r"Section __text: (\d+)", run(["size", "-m", exe]).stdout)
    return int(m.group(1)) if m else None


def env_info():
    git = lambda *a: subprocess.run(["git", "-C", ROOT, *a], capture_output=True, text=True).stdout.strip()
    therm = run(["pmset", "-g", "therm"]).stdout.strip()
    return {
        "vili": {k: run([v, "--version"]).stdout.strip() for k, v in VILI.items()},
        "vili_tree": git("rev-parse", "HEAD") + (" + uncommitted changes" if git("status", "--porcelain", "--", "crates") else ""),
        "official": run([ODIN, "version"]).stdout.strip(),
        "machine": platform.machine(),
        "chip": subprocess.run(["sysctl", "-n", "machdep.cpu.brand_string"], capture_output=True, text=True).stdout.strip(),
        "memory_bytes": int(subprocess.run(["sysctl", "-n", "hw.memsize"], capture_output=True, text=True).stdout.strip()),
        "macos": run(["sw_vers", "-productVersion"]).stdout.strip(),
        "power": run(["pmset", "-g", "batt"]).stdout.splitlines()[0],
        "low_power_mode": run(["pmset", "-g"]).stdout.count("lowpowermode         1") > 0,
        "thermal": therm,
        "time": time.strftime("%Y-%m-%d %H:%M:%S"),
    }


def save(name, data):
    os.makedirs(OUT, exist_ok=True)
    text = scrub(json.dumps(data, indent=1))
    with open(os.path.join(OUT, name), "w") as f:
        f.write(text + "\n")


def workloads():
    w = {n[:-5]: os.path.join(PAIRS, n) for n in sorted(os.listdir(PAIRS)) if n.endswith(".odin")}
    w.update({n: os.path.join(ROOT, p) for n, p in STDLIB.items()})
    return w


def phases(cmd):
    """Instructions of each compiler phase, from one build with --timings."""
    path = os.path.join(WORK, "timings.json")
    r = run([*cmd, "--timings", path])
    if r.returncode != 0:
        return None
    with open(path) as f:
        d = json.load(f)
    return {p["name"]: p["instructions"] for p in d["phases"]}


def regress():
    os.makedirs(WORK, exist_ok=True)
    res = {"env": env_info(), "metric": "medians of 3: compiler instructions retired and peak RSS; program instructions retired; __text bytes; per-phase compiler instructions from one --timings build", "workloads": {}}
    bad = []
    for name, src in workloads().items():
        outs, row = {}, {}
        for cfg in CONFIGS:
            exe = os.path.join(WORK, f"{name}.{tag(cfg)}")
            cmd = build_cmd(cfg, src, exe)
            comp = [time_l(cmd) for _ in range(3)]
            if any(c is None or c[3] != 0 for c in comp):
                bad.append(f"{name}: {cfg} failed to build")
                continue
            r = subprocess.run([exe], capture_output=True, text=True)
            outs[cfg] = (r.returncode, r.stdout)
            runs = [time_l([exe]) for _ in range(3)]
            row[cfg] = {
                "compile_instructions": statistics.median(c[0] for c in comp),
                "compile_instructions_runs": [c[0] for c in comp],
                "compile_peak_rss": statistics.median(c[1] for c in comp),
                "run_instructions": statistics.median(x[0] for x in runs),
                "run_instructions_runs": [x[0] for x in runs],
                "text_bytes": text_size(exe),
            }
            if cfg.startswith("vili"):
                row[cfg]["phase_instructions"] = phases(cmd)
        ref = outs.get("official -o:none")
        diff = [c for c, o in outs.items() if o != ref]
        if diff or len(outs) != len(CONFIGS):
            bad.append(f"{name}: {diff} differ from official -o:none")
            continue
        m, s, a, o = (row[c] for c in ["vili-m7.5 native", "vili-m7 native", "vili-alpha2 native", "official -o:none"])
        print(
            f"== {name}: compile vs m7 {m['compile_instructions'] / s['compile_instructions']:.3f}x, vs alpha.2 {m['compile_instructions'] / a['compile_instructions']:.3f}x; "
            f"run vs m7 {m['run_instructions'] / s['run_instructions']:.3f}x; text vs m7 {m['text_bytes'] / s['text_bytes']:.3f}x; "
            f"vs official -o:none: compile {m['compile_instructions'] / o['compile_instructions']:.2f}x, run {m['run_instructions'] / o['run_instructions']:.2f}x",
            flush=True,
        )
        res["workloads"][name] = row
    res["failures"] = bad
    save("regress.json", res)
    if bad:
        raise SystemExit("regress: " + "; ".join(bad))


def hyperfine(cmd, out_json, shell):
    args = ["hyperfine", "--warmup", "3", "--runs", "10", "--export-json", out_json]
    # Both forms parse the command with shell quoting: the repository path may contain spaces.
    args += (["-N"] if not shell else []) + ["--", shlex.join(cmd)]
    r = subprocess.run(args, capture_output=True, text=True, env=ENV)
    if r.returncode != 0:
        return None
    with open(out_json) as f:
        text = f.read()
    with open(out_json, "w") as f:  # no machine-specific paths in the kept raw data
        f.write(scrub(text))
    r = json.loads(text)["results"][0]
    times = r["times"] if "times" in r else [m["time_wall_clock"]["value"] for m in r["measurements"]]
    return {"times": times, "median": statistics.median(times), "mean": statistics.mean(times), "stddev": statistics.stdev(times), "min": min(times), "max": max(times)}


def timed(cmd, label, shell=False):
    """Up to three hyperfine batches: stop at the first with CV <= 5%."""
    batches = []
    for attempt in range(3):
        h = hyperfine(cmd, os.path.join(RAW, f"{label}.{attempt}.json"), shell)
        if h is None:
            return None
        cv = statistics.stdev(h["times"]) / statistics.mean(h["times"])
        batches.append({"median_s": h["median"], "mean_s": h["mean"], "stddev_s": h["stddev"], "min_s": h["min"], "max_s": h["max"], "cv": cv, "times_s": h["times"]})
        if cv <= 0.05:
            break
    f = batches[-1]
    return {"median_s": f["median_s"], "cv": f["cv"], "batches": batches}


def wall():
    os.makedirs(WORK, exist_ok=True)
    os.makedirs(RAW, exist_ok=True)
    res = {"env": env_info(), "method": "hyperfine -N --warmup 3 --runs 10, median; batches with CV > 5% re-run at most twice (all batches kept)", "workloads": {}}
    bad = []
    for name, src in workloads().items():
        row, outs = {}, {}
        for cfg in CONFIGS:
            exe = os.path.join(WORK, f"wall-{name}.{tag(cfg)}")
            cmd = build_cmd(cfg, src, exe)
            c = timed(cmd, f"compile-{name}.{tag(cfg)}")
            if c is None:
                bad.append(f"{name}: {cfg} failed to build")
                continue
            r = subprocess.run([exe], capture_output=True, text=True)
            outs[cfg] = (r.returncode, r.stdout)
            x = timed([exe], f"run-{name}.{tag(cfg)}") if r.returncode == 0 else None
            row[cfg] = {"compile": c, "run": x}
        ref = outs.get("official -o:none")
        diff = [c for c, o in outs.items() if o != ref]
        if diff or len(outs) != len(CONFIGS):
            bad.append(f"{name}: {diff} differ from official -o:none")
            continue
        res["workloads"][name] = row
        ms = lambda cfg, k: (row[cfg][k] or {}).get("median_s", float("nan")) * 1000
        print(f"== {name}: compile ms " + ", ".join(f"{c.split()[0]}{'' if c.startswith('vili') else ' ' + c.split()[1]} {ms(c, 'compile'):.0f}" for c in CONFIGS) + "; run ms " + ", ".join(f"{ms(c, 'run'):.1f}" for c in CONFIGS), flush=True)
    res["failures"] = bad
    save("wall.json", res)
    if bad:
        raise SystemExit("wall: " + "; ".join(bad))


def projects():
    os.makedirs(WORK, exist_ok=True)
    os.makedirs(RAW, exist_ok=True)
    res = {"env": env_info(), "method": "hyperfine --warmup 3 --runs 10 (wall clock, median); /usr/bin/time -l (one run: instructions retired, peak RSS); batches with CV > 5% re-run at most twice (all kept)", "projects": {}}
    for name, (src, extra) in PROJECTS.items():
        row = {}
        for cfg in CONFIGS:
            exe = os.path.join(WORK, f"proj-{name}.{tag(cfg)}")
            cmd = build_cmd(cfg, src, exe, directory=True, extra=extra)
            first = time_l(cmd)
            if first is None or first[3] != 0:
                r = run(cmd)
                text = (r.stderr or r.stdout).strip()
                row[cfg] = {"builds": False, "error": text.splitlines()[0][:300] if text else f"exit {r.returncode}"}
                print(f"== {name}: {cfg}: does not build", flush=True)
                continue
            t = timed(cmd, f"proj-{name}.{tag(cfg)}", shell=True)
            row[cfg] = {"builds": True, "wall_median_s": t["median_s"], "wall_cv": t["cv"], "batches": t["batches"], "instructions": first[0], "peak_rss": first[1], "exe_bytes": os.path.getsize(exe), "text_bytes": text_size(exe)}
            if cfg.startswith("vili"):
                row[cfg]["phase_instructions"] = phases(cmd)
            print(f"== {name}: {cfg}: {t['median_s'] * 1000:.0f} ms (cv {t['cv'] * 100:.1f}%, {len(t['batches'])} batch(es)), rss {first[1] / 2**20:.0f} MiB", flush=True)
        res["projects"][name] = row
    save("projects.json", res)


if __name__ == "__main__":
    {"regress": regress, "wall": wall, "projects": projects}[SECTION]()
