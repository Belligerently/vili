#!/usr/bin/env python3
"""M6 comparative benchmarks: Vili (native, native-baseline, cranelift), official Odin
(-o:none, -o:minimal) and Apple Clang (-O0, -O1; -O2 reported separately) on paired C/Odin
workloads (m6/workloads/pairs), plus the M5 Odin standard-library runtime workloads.

    python3 -I m6/bench/m6_bench.py VILI_BIN check            build everything, verify outputs
    python3 -I m6/bench/m6_bench.py VILI_BIN runtime          instructions retired, sizes
    python3 -I m6/bench/m6_bench.py VILI_BIN compile          compile instructions, peak RSS
    python3 -I m6/bench/m6_bench.py VILI_BIN wall [--on-battery]  wall times (hyperfine)
    python3 -I m6/bench/m6_bench.py VILI_BIN scaling          generated programs, 3 sizes

Every measurement is preceded by a differential check: all configurations of a workload
must print the same output (C and Odin alike), or nothing is measured. Results go to
$M6_BENCH_OUT (default m6/results/bench/<VILI tag>), raw files under raw/.

Fairness rules (see m6/report/M6-report.md, section 9): no debug information, no LTO,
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
SECTION = sys.argv[2]
ON_BATTERY = "--on-battery" in sys.argv
OUT = os.path.abspath(os.environ.get("M6_BENCH_OUT", os.path.join(ROOT, "m6", "results", "bench")))
WORK = os.path.join(ROOT, "work", "m6bench")
RAW = os.path.join(OUT, "raw")

ODIN_CONFIGS = ["vili native", "vili native-baseline", "vili cranelift", "official -o:none", "official -o:minimal"]
C_CONFIGS = ["clang -O0", "clang -O1", "clang -O2"]
C_FLAGS = ["-arch", "arm64", "-g0", "-fno-lto", "-ffp-contract=off"]


def run(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, **kw)


def pair_names():
    return sorted(f[:-5] for f in os.listdir(PAIRS) if f.endswith(".odin"))


def build_cmd(config, src, exe, obj_only=False):
    """The command that builds `src` into `exe` under `config` (no debug info, no LTO)."""
    tool, opt = config.split(" ", 1)
    if tool == "vili":
        return [VILI, "build", src, "-o", exe, "--backend", opt]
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
    v = run([VILI, "--version"]).stdout.strip()
    return {
        "vili": VILI,
        "vili_version": v,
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


def wall():
    if "Battery" in run(["pmset", "-g", "batt"]).stdout and not ON_BATTERY:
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


def scaling():
    """Generated paired programs of three sizes: compile cost per configuration."""
    res = {"env": env_info(), "sizes": {}}
    gdir = os.path.join(WORK, "gen")
    os.makedirs(gdir, exist_ok=True)
    for n in (500, 2000, 8000):
        base = os.path.join(gdir, f"g{n}")
        subprocess.run([sys.executable, "-I", GEN, str(n), base], check=True)
        wl = {"odin": base + ".odin", "c": base + ".c"}
        outs, row = {}, {}
        for cfg in ODIN_CONFIGS + ["clang -O0", "clang -O1"]:
            exe = f"{base}.{cfg.replace(' ', '_').replace(':', '')}"
            if cfg.startswith("clang"):
                exe = build(cfg, src_of(wl, cfg), os.path.basename(base))
                cmd = compile_only_cmd(cfg, src_of(wl, cfg), exe + ".o")
            else:
                cmd = build_cmd(cfg, src_of(wl, cfg), exe)
            runs = [time_l(cmd) for _ in range(3)]
            outs[cfg] = run([exe]).stdout
            row[cfg] = {"instructions": statistics.median(r[0] for r in runs), "peak_rss": statistics.median(r[1] for r in runs), "text_bytes": text_size(exe)}
        if len(set(outs.values())) != 1:
            raise SystemExit(f"generated {n}: outputs differ: {outs}")
        lines = sum(1 for _ in open(wl["odin"]))
        print(f"== generated {n} procedures ({lines} lines): " + ", ".join(f"{c} {row[c]['instructions'] / 1e6:.0f}M" for c in row), flush=True)
        res["sizes"][n] = {"odin_lines": lines, "configs": row}
    save("scaling.json", res)


if __name__ == "__main__":
    {"check": check_all, "runtime": runtime, "compile": compile_, "wall": wall, "scaling": scaling}[SECTION]()
