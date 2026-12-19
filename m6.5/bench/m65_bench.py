#!/usr/bin/env python3
"""M6.5 comparative benchmarks, derived from m6/bench/m6_bench.py (same workloads, rules
and checks). Vili M6.5 (native, native-baseline, cranelift), Vili M6 and alpha.1 (native),
official Odin (-o:none, -o:minimal) and Apple Clang (-O0, -O1, -O2) on paired C/Odin
workloads (m6/workloads/pairs) and the M5 Odin standard-library runtime workloads; and
(new in M6.5) wall-clock measurements of the large generated programs.

The M6 and alpha.1 binaries come from $M65_VILI_M6 and $M65_VILI_ALPHA1 (defaults:
work/m65/m6-bin/vili, built from commit 2d66810, and work/m6-base-bin/vili, built from
v0.1.0-alpha.1).

    python3 -I m6.5/bench/m65_bench.py VILI_BIN check            build everything, verify outputs
    python3 -I m6.5/bench/m65_bench.py VILI_BIN runtime          instructions retired, sizes
    python3 -I m6.5/bench/m65_bench.py VILI_BIN compile          compile instructions, peak RSS
    python3 -I m6.5/bench/m65_bench.py VILI_BIN wall [--on-battery]  wall times (hyperfine)
    python3 -I m6.5/bench/m65_bench.py VILI_BIN large [--on-battery] generated programs: wall
                                                                 clock and the rest ($M65_SIZES)

Every measurement is preceded by a differential check: all configurations of a workload
must print the same output (C and Odin alike), or nothing is measured. Results go to
$M65_BENCH_OUT (default m6.5/results/bench), raw files under raw/.

Fairness rules (see m6/report/M6-report.md, section 9, and the M6.5 report): no debug information, no LTO,
inputs from an exported global (no constant folding), results printed (no dead-code
elimination), C compiled with -ffp-contract=off (no fused multiply-add, as Odin), unsigned
C integer types (wrapping, as Odin). Odin keeps its bounds checks; C has none.
"""
import json
import os
import platform
import re
import shlex
import shutil
import statistics
import subprocess
import sys
import time

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
ODIN = os.path.join(ROOT, "third_party", "odin-release", "odin-macos-arm64-nightly+2026-12-01", "odin")
PAIRS = os.path.join(ROOT, "m6", "workloads", "pairs")
STDLIB = {"RS1": "m5/bench/runtime/RS1_sort_map.odin", "RS2": "m5/bench/runtime/RS2_fmt_builder.odin", "RS3": "m5/bench/runtime/RS3_strconv.odin"}
GEN = os.path.join(ROOT, "m6", "workloads", "gen_program.py")

VILI = os.path.abspath(sys.argv[1])
VILIS = {
    "vili": VILI,
    "vili-m6": os.path.abspath(os.environ.get("M65_VILI_M6", os.path.join(ROOT, "work", "m65", "m6-bin", "vili"))),
    "vili-alpha1": os.path.abspath(os.environ.get("M65_VILI_ALPHA1", os.path.join(ROOT, "work", "m6-base-bin", "vili"))),
}
SECTION = sys.argv[2]
ON_BATTERY = "--on-battery" in sys.argv
OUT = os.path.abspath(os.environ.get("M65_BENCH_OUT", os.path.join(ROOT, "m6.5", "results", "bench")))
WORK = os.path.join(ROOT, "work", "m65bench")
RAW = os.path.join(OUT, "raw")

ODIN_CONFIGS = ["vili native", "vili-m6 native", "vili-alpha1 native", "vili native-baseline", "vili cranelift", "official -o:none", "official -o:minimal"]
C_CONFIGS = ["clang -O0", "clang -O1", "clang -O2"]
C_FLAGS = ["-arch", "arm64", "-g0", "-fno-lto", "-ffp-contract=off"]


def run(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, **kw)


def pair_names():
    return sorted(f[:-5] for f in os.listdir(PAIRS) if f.endswith(".odin"))


def build_cmd(config, src, exe, obj_only=False):
    """The command that builds `src` into `exe` under `config` (no debug info, no LTO)."""
    tool, opt = config.split(" ", 1)
    if tool in VILIS:
        return [VILIS[tool], "build", src, "-o", exe, "--backend", opt]
    if tool == "official":
        return [ODIN, "build", src, "-file", opt, "-out:" + exe]
    c = ["clang", *C_FLAGS, opt, src, "-o", exe]
    return c + (["-c"] if obj_only else [])


def compile_only_cmd(config, src, obj):
    """clang compiling to an object with the compiler in-process (`-fintegrated-cc1`), so
    /usr/bin/time counts the compilation: it reports the measured process only, not its
    children, and Apple clang otherwise runs cc1 as a child process."""
    return ["clang", *C_FLAGS, config.split(" ", 1)[1], "-fintegrated-cc1", "-c", src, "-o", obj]


def build(config, src, tag):
    os.makedirs(WORK, exist_ok=True)
    exe = os.path.join(WORK, f"{tag}.{config.replace(' ', '_').replace(':', '')}")
    r = run(build_cmd(config, src, exe))
    if r.returncode != 0:
        raise SystemExit(f"build failed: {config} {src}\n{r.stdout}{r.stderr}")
    return exe


def time_l(cmd):
    """(instructions retired, peak RSS bytes, stdout) of one run under /usr/bin/time -l."""
    r = run(["/usr/bin/time", "-l", *cmd])
    if r.returncode != 0:
        raise SystemExit(f"run failed: {cmd}\n{r.stderr[-2000:]}")
    ins = int(re.search(r"(\d+)\s+instructions retired", r.stderr).group(1))
    rss = int(re.search(r"(\d+)\s+maximum resident set size", r.stderr).group(1))
    return ins, rss, r.stdout


def text_size(exe):
    r = run(["size", "-m", exe])
    m = re.search(r"Section __text: (\d+)", r.stdout)
    return int(m.group(1)) if m else None


def workloads():
    w = {}
    for n in pair_names():
        w[n] = {"odin": os.path.join(PAIRS, n + ".odin"), "c": os.path.join(PAIRS, n + ".c")}
    for n, p in STDLIB.items():
        w[n] = {"odin": os.path.join(ROOT, p)}
    return w


def configs_of(wl):
    """The configurations measured for a workload. `M6_CONFIGS` (comma-separated) restricts
    them, e.g. to time only the baseline compiler's output against an official control;
    official `-o:none` must stay in the list (the reference for checks and ratios)."""
    cfgs = ODIN_CONFIGS + (C_CONFIGS if "c" in wl else [])
    only = os.environ.get("M6_CONFIGS")
    return [c for c in cfgs if c in only.split(",")] if only else cfgs


def src_of(wl, config):
    return wl["c"] if config.startswith("clang") else wl["odin"]


def check_all():
    """Build every (workload, config); all outputs of a workload must be identical."""
    exes, bad = {}, []
    for name, wl in workloads().items():
        outs = {}
        for cfg in configs_of(wl):
            exe = build(cfg, src_of(wl, cfg), name)
            r = run([exe])
            if r.returncode != 0:
                bad.append(f"{name}: {cfg} exited {r.returncode}")
            outs[cfg] = r.stdout
            exes[(name, cfg)] = exe
        ref = outs["official -o:none"]
        diff = [c for c, o in outs.items() if o != ref]
        print(f"== {name}: {len(outs)} configurations, output {ref.strip()[:60]!r}" + (f"  DIFFERS: {diff}" if diff else ""), flush=True)
        if diff:
            bad.append(f"{name}: {diff} differ from official -o:none")
    if bad:
        raise SystemExit("differential check failed:\n" + "\n".join(bad))
    return exes


def env_info():
    return {
        "vili": {k: v for k, v in VILIS.items()},
        "vili_version": {k: run([v, "--version"]).stdout.strip() for k, v in VILIS.items()},
        "official": run([ODIN, "version"]).stdout.strip(),
        "clang": run(["clang", "--version"]).stdout.splitlines()[0],
        "clang_flags": C_FLAGS,
        "machine": platform.machine(),
        "macos": run(["sw_vers", "-productVersion"]).stdout.strip(),
        "power": run(["pmset", "-g", "batt"]).stdout.splitlines()[0],
        "low_power_mode": run(["pmset", "-g"]).stdout.count("lowpowermode         1") > 0,
        "time": time.strftime("%Y-%m-%d %H:%M:%S"),
    }


def save(name, data):
    """Write results with the repository path shown as `<repo>` and the home directory as
    `~`, so committed results carry no machine-specific paths."""
    os.makedirs(OUT, exist_ok=True)
    text = json.dumps(data, indent=1).replace(ROOT, "<repo>").replace(os.path.expanduser("~"), "~")
    with open(os.path.join(OUT, name), "w") as f:
        f.write(text)


def runtime():
    exes = check_all()
    res = {"env": env_info(), "metric": "instructions retired (median of 3 runs) and sizes", "workloads": {}}
    for name, wl in workloads().items():
        row = {}
        for cfg in configs_of(wl):
            exe = exes[(name, cfg)]
            runs = [time_l([exe]) for _ in range(3)]
            ins = statistics.median(r[0] for r in runs)
            row[cfg] = {"instructions": ins, "instructions_runs": [r[0] for r in runs], "peak_rss": statistics.median(r[1] for r in runs), "exe_bytes": os.path.getsize(exe), "text_bytes": text_size(exe)}
        base = row["official -o:none"]["instructions"]
        print(f"== {name}: " + ", ".join(f"{c} {row[c]['instructions'] / 1e6:.0f}M ({row[c]['instructions'] / base:.2f}x)" for c in row), flush=True)
        res["workloads"][name] = row
    # Process start-up and runtime initialisation alone (an empty main), to show it does not
    # dominate any workload.
    st = {}
    empty = {"odin": os.path.join(ROOT, "m6", "workloads", "startup", "empty.odin"), "c": os.path.join(ROOT, "m6", "workloads", "startup", "empty.c")}
    for cfg in ODIN_CONFIGS + C_CONFIGS:
        exe = build(cfg, src_of(empty, cfg), "startup")
        st[cfg] = statistics.median(time_l([exe])[0] for _ in range(3))
    print("== start-up (empty main): " + ", ".join(f"{c} {v / 1e6:.1f}M" for c, v in st.items()), flush=True)
    res["startup_instructions"] = st
    save("runtime.json", res)


def compile_():
    check_all()
    res = {
        "env": env_info(),
        "metric": "instructions retired and peak RSS of the compiler process (median of 5), as /usr/bin/time -l reports them: "
        "child processes are not counted, so Vili's and official Odin's link step (a clang/ld child) is excluded; "
        "clang is measured compiling to an object with -fintegrated-cc1 (no link)",
        "workloads": {},
    }
    tmp = os.path.join(WORK, "cc")
    os.makedirs(tmp, exist_ok=True)
    for name, wl in workloads().items():
        row = {}
        for cfg in configs_of(wl):
            src = src_of(wl, cfg)
            exe = os.path.join(tmp, f"{name}.{cfg.replace(' ', '_').replace(':', '')}")
            cmd = compile_only_cmd(cfg, src, exe + ".o") if cfg.startswith("clang") else build_cmd(cfg, src, exe)
            runs = [time_l(cmd) for _ in range(5)]
            row[cfg] = {"instructions": statistics.median(r[0] for r in runs), "peak_rss": statistics.median(r[1] for r in runs)}
        print(f"== {name}: " + ", ".join(f"{c} {row[c]['instructions'] / 1e6:.0f}M/{row[c]['peak_rss'] / 2**20:.0f}MiB" for c in row), flush=True)
        res["workloads"][name] = row
    save("compile.json", res)


def hf_times(j):
    """Wall times (seconds) from a hyperfine JSON export: hyperfine 2.x writes one record
    per run under `measurements`; 1.x wrote a `times` list."""
    r = json.load(open(j))["results"][0]
    if "times" in r:
        return r["times"]
    return [m["time_wall_clock"]["value"] for m in r["measurements"]]


def on_battery():
    """Whether the Mac runs on battery: the first line of `pmset -g batt` names the power
    source (M6.5: M6's check looked for "Battery" anywhere, which the battery's own line,
    "InternalBattery", always contains)."""
    return "Battery Power" in run(["pmset", "-g", "batt"]).stdout.splitlines()[0]


def wall():
    if on_battery() and not ON_BATTERY:
        raise SystemExit("on battery: wall times need AC power, or --on-battery with the owner's approval (recorded in the results)")
    exes = check_all()
    res = {"env": env_info(), "on_battery_waiver": ON_BATTERY, "workloads": {}}
    os.makedirs(RAW, exist_ok=True)
    for name, wl in workloads().items():
        row = {}
        for cfg in configs_of(wl):
            j = os.path.join(RAW, f"wall-{name}-{cfg.replace(' ', '_').replace(':', '')}.json")
            for attempt in range(3):
                # -N splits the command on whitespace (shell-words), so quote the path.
                run(["hyperfine", "-N", "--warmup", "3", "--runs", "10", "--export-json", j, shlex.quote(exes[(name, cfg)])], check=True)
                times = hf_times(j)
                cv = statistics.pstdev(times) / statistics.mean(times)
                if cv <= 0.05:
                    break
            row[cfg] = {"median_s": statistics.median(times), "mean_s": statistics.mean(times), "cv": cv, "attempts": attempt + 1}
            time.sleep(2)  # cool-down between configurations
        base = row["official -o:none"]["median_s"]
        print(f"== {name}: " + ", ".join(f"{c} {row[c]['median_s'] * 1e3:.1f}ms ({row[c]['median_s'] / base:.2f}x)" for c in row), flush=True)
        res["workloads"][name] = row
    # End-to-end compile wall time (including the link), one build per configuration.
    res["compile"] = {}
    for name, wl in workloads().items():
        row = {}
        for cfg in configs_of(wl):
            exe = os.path.join(WORK, f"wallc-{name}.{cfg.replace(' ', '_').replace(':', '')}")
            j = os.path.join(RAW, f"wallc-{name}-{cfg.replace(' ', '_').replace(':', '')}.json")
            cmd = " ".join(shlex.quote(a) for a in build_cmd(cfg, src_of(wl, cfg), exe))
            run(["hyperfine", "-N", "--warmup", "2", "--runs", "10", "--export-json", j, cmd], check=True)
            times = hf_times(j)
            row[cfg] = {"median_s": statistics.median(times), "cv": statistics.pstdev(times) / statistics.mean(times)}
            time.sleep(2)
        print(f"== compile {name}: " + ", ".join(f"{c} {row[c]['median_s'] * 1e3:.0f}ms" for c in row), flush=True)
        res["compile"][name] = row
    save("wall.json", res)


def official_phases(path):
    """Phase times (ms) from official Odin's `-export-timings:json` file, whose JSON has
    trailing commas: read with a regular expression."""
    return {m.group(1).strip(): float(m.group(2)) for m in re.finditer(r'\{"name": "([^"]+)", "millis": ([0-9.]+)\}', open(path).read())}


def timed_build(cfg, cmd, tmp):
    """One instrumented build: (instructions, peak RSS, wall s excluding the link, phases).
    Vili: `--timings` (total less the link). Official: `-show-timings -export-timings`
    (Total Time less ld-link). Clang: compiling to an object (-c, cc1 in-process), whose
    wall time is the compile without a link."""
    tj = os.path.join(tmp, "timings.json")
    if os.path.exists(tj):
        os.remove(tj)
    tool = cfg.split(" ", 1)[0]
    if tool in VILIS:
        cmd = cmd + ["--timings", tj]
    elif tool == "official":
        cmd = cmd + ["-show-timings", "-export-timings:json", "-export-timings-file:" + tj]
    r = run(["/usr/bin/time", "-l", *cmd])
    if r.returncode != 0:
        raise SystemExit(f"build failed: {cmd}\n{r.stderr[-2000:]}")
    ins = int(re.search(r"(\d+)\s+instructions retired", r.stderr).group(1))
    rss = int(re.search(r"(\d+)\s+maximum resident set size", r.stderr).group(1))
    real = float(re.search(r"([0-9.]+) real", r.stderr).group(1))
    if tool in VILIS:
        d = json.load(open(tj))
        ph = {x["name"]: x["ns"] / 1e6 for x in d["phases"]}
        excl = (d["total_ns"] / 1e6 - ph.get("link", 0)) / 1e3
    elif tool == "official":
        ph = official_phases(tj)
        excl = (ph["Total Time"] - sum(v for k, v in ph.items() if "link" in k)) / 1e3
    else:
        ph, excl = {}, real
    return ins, rss, excl, ph


def hyperfine(cmd, j, warmup, runs):
    run(["hyperfine", "-N", "--warmup", str(warmup), "--runs", str(runs), "--export-json", j, " ".join(shlex.quote(a) for a in cmd)], check=True)
    t = hf_times(j)
    return {"median_s": statistics.median(t), "mean_s": statistics.mean(t), "cv": statistics.pstdev(t) / statistics.mean(t), "runs": len(t)}


def large():
    """Generated paired programs (m6/workloads/gen_program.py) of several sizes: end-to-end
    compile wall time (hyperfine), compile wall time excluding the link, instructions
    retired and peak RSS of the compiler process, phase times, executable sizes and the
    generated program's run time. Every configuration's program must print the same
    output. Clang -O1 and -O2 are measured only up to the sizes in $M65_O1_MAX (8000) and
    $M65_O2_MAX (2000): their optimizer is superlinear on this single huge translation
    unit, which is not representative of normal C programs."""
    if on_battery() and not ON_BATTERY:
        raise SystemExit("on battery: wall times need AC power, or --on-battery with the owner's approval")
    sizes = [int(x) for x in os.environ.get("M65_SIZES", "500,2000,8000,16000").split(",")]
    o1_max, o2_max = int(os.environ.get("M65_O1_MAX", "8000")), int(os.environ.get("M65_O2_MAX", "2000"))
    res = {"env": env_info(), "on_battery_waiver": ON_BATTERY, "sizes": {}}
    gdir = os.path.join(WORK, "gen")
    tmp = os.path.join(WORK, "large-tmp")
    os.makedirs(gdir, exist_ok=True)
    os.makedirs(tmp, exist_ok=True)
    os.makedirs(RAW, exist_ok=True)
    for n in sizes:
        base = os.path.join(gdir, f"g{n}")
        subprocess.run([sys.executable, "-I", GEN, str(n), base], check=True)
        wl = {"odin": base + ".odin", "c": base + ".c"}
        cfgs = ODIN_CONFIGS + ["clang -O0"] + (["clang -O1"] if n <= o1_max else []) + (["clang -O2"] if n <= o2_max else [])
        outs, row = {}, {}
        for cfg in cfgs:
            tag = f"g{n}-{cfg.replace(' ', '_').replace(':', '')}"
            exe = os.path.join(WORK, tag)
            cmd = build_cmd(cfg, src_of(wl, cfg), exe)
            t0 = time.time()
            r = run(cmd)
            t0 = time.time() - t0
            if r.returncode != 0:
                raise SystemExit(f"build failed: {cfg} g{n}\n{r.stdout}{r.stderr}")
            outs[cfg] = run([exe]).stdout
            warm, runs, k = (2, 10, 3) if t0 < 2 else (1, 5, 3) if t0 < 20 else (0, 3, 1)
            e2e = hyperfine(cmd, os.path.join(RAW, f"large-build-{tag}.json"), warm, runs)
            ccmd = compile_only_cmd(cfg, src_of(wl, cfg), exe + ".o") if cfg.startswith("clang") else build_cmd(cfg, src_of(wl, cfg), os.path.join(tmp, "x"))
            tb = [timed_build(cfg, ccmd, tmp) for _ in range(k)]
            phases = {p: statistics.median(t[3][p] for t in tb) for p in tb[0][3]}
            rt = hyperfine([exe], os.path.join(RAW, f"large-run-{tag}.json"), 2, 10)
            row[cfg] = {
                "build_wall": e2e,
                "compile_excl_link_s": statistics.median(t[2] for t in tb),
                "instructions": statistics.median(t[0] for t in tb),
                "peak_rss": statistics.median(t[1] for t in tb),
                "phases_ms": phases,
                "exe_bytes": os.path.getsize(exe),
                "text_bytes": text_size(exe),
                "run_wall": rt,
            }
            print(f"   g{n} {cfg}: build {e2e['median_s'] * 1e3:.0f} ms (cv {e2e['cv']:.1%}), excl. link {row[cfg]['compile_excl_link_s'] * 1e3:.0f} ms, "
                  f"{row[cfg]['instructions'] / 1e6:.0f}M instr, {row[cfg]['peak_rss'] / 2**20:.0f} MiB, run {rt['median_s'] * 1e3:.1f} ms", flush=True)
            time.sleep(2)
        if len(set(outs.values())) != 1:
            raise SystemExit(f"generated {n}: outputs differ: {outs}")
        lines = sum(1 for _ in open(wl["odin"]))
        print(f"== generated {n} procedures ({lines} Odin lines), output {outs['official -o:none'].strip()!r}", flush=True)
        res["sizes"][n] = {"odin_lines": lines, "c_lines": sum(1 for _ in open(wl["c"])), "output": outs["official -o:none"], "configs": row}
        save("large.json", res)


if __name__ == "__main__":
    {"check": check_all, "runtime": runtime, "compile": compile_, "wall": wall, "large": large}[SECTION]()
