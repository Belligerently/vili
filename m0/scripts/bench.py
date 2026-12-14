#!/usr/bin/env python3
"""M0 benchmark driver: measures the official Odin compiler (dev-2026-12).

Run with the system python3 in isolated mode, from the project root:
    python3 -I m0/scripts/bench.py <batch> [options]

Batches:
    env       write m0/env/env.json (versions, hardware, SHAs)
    matrix    clean-build matrix: workloads x configs (hyperfine + instrumented runs)
    link      link-only and dsymutil-only timings from captured system calls
    edits     no-op / cached / edit-rebuild scenarios
    threads   thread-count sweep
    runtime   generated-code runtime baseline + synthetic checksum validation

Methodology: m0/README.md and section 15 of the approved plan.
No privileged operations, no system-setting changes. All raw data is kept
under m0/results/raw/<batch>/ (retries included). Deviations are appended to
m0/report/DEVIATIONS.md by hand.
"""
import argparse
import datetime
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
RELEASE_DIR = os.path.join(ROOT, "third_party", "odin-release", "odin-macos-arm64-nightly+2026-12-01")
ODIN = os.environ.get("M0_ODIN", os.path.join(RELEASE_DIR, "odin"))
ODIN_LABEL = os.environ.get("M0_ODIN_LABEL", "release")
UPSTREAM = os.path.join(ROOT, "third_party", "odin")
CORPUS = os.path.join(ROOT, "third_party", "corpus")
WL = os.path.join(ROOT, "m0", "workloads")
RAW = os.environ.get("M0_RAW", os.path.join(ROOT, "m0", "results", "raw"))
WORK = os.path.join(ROOT, "work", "bench")

CV_LIMIT = 0.05
MAX_RETRIES = 2

# ---------------------------------------------------------------- workloads
# id -> (cwd, target args for build/check, extra build-only args, description)
WORKLOADS = {
    "W1_runtime_hello": (os.path.join(WL, "w1_runtime"), ["."], [], "hello via base:runtime print_string"),
    "W2_fmt_hello": (os.path.join(WL, "w2_fmt"), ["."], [], "hello via core:fmt"),
    "W3_demo": (UPSTREAM, ["examples/demo"], [], "examples/demo"),
    "W4_core_all": (UPSTREAM, ["examples/all/all_main.odin", "-file", "-no-entry-point"], None,
                    "every core package (examples/all/all_main.odin), check only"),
    "W5_tests_core": (UPSTREAM, ["tests/core/normal.odin", "-file", "-all-packages",
                                 "-define:ODIN_TEST_FANCY=false"], ["-build-mode:test"],
                      "tests/core/normal.odin -all-packages (test build)"),
    "W6a_ols": (os.path.join(CORPUS, "ols"), ["src/", "-collection:src=src", "-define:VERSION=m0"], [],
                "DanielGavin/ols language server"),
    "W6b_karl2d_snake": (os.path.join(CORPUS, "karl2d"), ["examples/snake"], [], "karl2d snake example"),
    "W6c_http_complete": (os.path.join(CORPUS, "odin-http"), ["examples/complete"], [], "odin-http complete example"),
    "W7a_syn10k": (os.path.join(WL, "synthetic", "10k"), ["."], [], "synthetic ~9k LOC"),
    "W7b_syn100k": (os.path.join(WL, "synthetic", "100k"), ["."], [], "synthetic ~95k LOC"),
    "W7c_syn1m": (os.path.join(WL, "synthetic", "1m"), ["."], [], "synthetic ~937k LOC (optional)"),
}

CONFIGS = {
    "C1_none_debug": ("build", ["-o:none", "-debug"]),
    "C2_none": ("build", ["-o:none"]),
    "C3_minimal": ("build", ["-o:minimal"]),
    "C4_speed": ("build", ["-o:speed"]),
    "C5_check": ("check", []),
}

IMPORTANT_WL = {"W2_fmt_hello", "W3_demo", "W5_tests_core", "W6a_ols", "W6b_karl2d_snake",
                "W6c_http_complete", "W7b_syn100k"}
IMPORTANT_CFG = {"C1_none_debug", "C3_minimal"}


# ---------------------------------------------------------------- helpers
def log(msg):
    print(f"[{datetime.datetime.now():%H:%M:%S}] {msg}", flush=True)


def sh(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, **kw)


def on_ac_power():
    out = sh(["pmset", "-g", "batt"]).stdout
    return "AC Power" in out


def swap_used_mb():
    out = sh(["sysctl", "-n", "vm.swapusage"]).stdout  # total = X used = Y free = Z
    m = re.search(r"used = ([\d.]+)M", out)
    return float(m.group(1)) if m else -1.0


def thermal():
    return sh(["pmset", "-g", "therm"]).stdout.strip()


ALLOW_BATTERY = False


def preflight(allow_battery=False):
    global ALLOW_BATTERY
    ALLOW_BATTERY = allow_battery
    if not os.path.exists(ODIN):
        sys.exit(f"odin not found at {ODIN}")
    if not allow_battery and not on_ac_power():
        sys.exit("ABORT: not on AC power (pmset -g batt). Plug in and re-run.")
    if "lowpowermode         1" in sh(["pmset", "-g"]).stdout:
        sys.exit("ABORT: Low Power Mode is on.")


def q(a):
    return shlex.quote(a)


def odin_cmd(mode, wl, cfg_flags, out_path, extra=()):
    cwd, target, build_extra, _ = WORKLOADS[wl]
    if mode == "check":
        # `odin check` rejects -all-packages (build-only flag); see DEVIATIONS.md
        target = [t for t in target if t != "-all-packages"]
        if build_extra and "-build-mode:test" in build_extra:
            target = target + ["-no-entry-point"]  # test builds get their entry point from the runner
    args = [ODIN, mode] + target + list(cfg_flags)
    if mode == "build":
        args += (build_extra or []) + [f"-out:{out_path}"]
    args += list(extra)
    return cwd, args


def hyperfine(cmd_str, cwd, json_out, runs, warmup, prepare=None, extra=()):
    hf = ["hyperfine", "--style", "basic", "--warmup", str(warmup), "--runs", str(runs),
          "--export-json", json_out]
    if prepare:
        hf += ["--prepare", prepare]
    hf += list(extra) + [cmd_str]
    r = sh(hf, cwd=cwd)
    if r.returncode != 0:
        raise RuntimeError(f"hyperfine failed: {r.stderr[-2000:]}")
    with open(json_out) as f:
        raw = json.load(f)["results"][0]
    return normalize_hf(raw)


def normalize_hf(raw):
    """hyperfine 2.x JSON -> flat summary (wall-clock based, plus CPU/RSS/instructions)."""
    if "summary" not in raw:  # hyperfine 1.x layout
        return raw
    sm = raw["summary"]
    w = sm["time_wall_clock"]
    times = [m["time_wall_clock"]["value"] for m in raw["measurements"]]
    med = statistics.median(times)
    mad = statistics.median([abs(t - med) for t in times])
    out = {"mean": w["mean"], "stddev": w["stddev"], "median": w["median"], "min": w["min"],
           "max": w["max"], "times": times, "mad": mad,
           "cpu_mean": sm["time_cpu"]["mean"], "user_mean": sm["time_user"]["mean"],
           "system_mean": sm["time_system"]["mean"],
           "rss_median_bytes": sm["memory_peak_resident"]["median"],
           "rss_max_bytes": sm["memory_peak_resident"]["max"]}
    if "instructions" in sm:
        out["instructions_median"] = sm["instructions"]["median"]
    if "cpu_cycles" in sm:
        out["cycles_median"] = sm["cpu_cycles"]["median"]
    return out


def cv(res):
    return (res["stddev"] or 0.0) / res["mean"] if res["mean"] else 0.0


def parse_time_l(text):
    d = {}
    m = re.search(r"([\d.]+) real\s+([\d.]+) user\s+([\d.]+) sys", text)
    if m:
        d["real_s"], d["user_s"], d["sys_s"] = map(float, m.groups())
    for key, pat in [("max_rss_bytes", r"(\d+)\s+maximum resident set size"),
                     ("peak_footprint_bytes", r"(\d+)\s+peak memory footprint"),
                     ("instructions_retired", r"(\d+)\s+instructions retired"),
                     ("cycles_elapsed", r"(\d+)\s+cycles elapsed"),
                     ("involuntary_ctx_switches", r"(\d+)\s+involuntary context switches")]:
        m = re.search(pat, text)
        if m:
            d[key] = int(m.group(1))
    return d


def instrumented_run(mode, wl, cfg_flags, outdir, k, rawdir, extra=()):
    """One run under /usr/bin/time -l with Odin's own phase timings exported."""
    shutil.rmtree(outdir, ignore_errors=True)
    os.makedirs(outdir, exist_ok=True)
    tfile = os.path.join(rawdir, f"phases_{k}.json")
    cwd, args = odin_cmd(mode, wl, cfg_flags, os.path.join(outdir, "bin"),
                         list(extra) + ["-show-more-timings", "-export-timings:json",
                                        f"-export-timings-file:{tfile}"])
    t0 = time.perf_counter()
    r = sh(["/usr/bin/time", "-l"] + args, cwd=cwd)
    wall = time.perf_counter() - t0
    with open(os.path.join(rawdir, f"instr_{k}.stderr.txt"), "w") as f:
        f.write(r.stderr)
    with open(os.path.join(rawdir, f"instr_{k}.stdout.txt"), "w") as f:
        f.write(r.stdout)
    if r.returncode != 0:
        raise RuntimeError(f"build failed ({wl}): {r.stdout[-1500:]} {r.stderr[-1500:]}")
    res = parse_time_l(r.stderr)
    res["driver_wall_s"] = wall
    res["swap_used_mb_after"] = swap_used_mb()
    binp = os.path.join(outdir, "bin")
    if mode == "build" and os.path.exists(binp):
        res["binary_bytes"] = os.path.getsize(binp)
        sz = sh(["size", binp]).stdout.splitlines()
        if len(sz) >= 2:
            res["size_cmd"] = sz[1].split()
    return res


def write_json(path, obj):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        json.dump(obj, f, indent=2)


def measure_cell(batch, wl, cfg, flags, mode, n_instr, extra=(), tag=None, runs=10, warmup=3):
    """Instrumented runs, then hyperfine wall-time runs with bounded retries."""
    cell = tag or f"{wl}__{cfg}"
    rawdir = os.path.join(RAW, batch, cell)
    os.makedirs(rawdir, exist_ok=True)
    outdir = os.path.join(WORK, batch, cell)
    log(f"{batch}: {cell}: {n_instr} instrumented runs")
    instr = []
    for k in range(n_instr):
        instr.append(instrumented_run(mode, wl, flags, outdir, k, rawdir, extra))
    first = instr[0].get("real_s", 0)
    if first > 30:
        runs, warmup = 5, 1
    cwd, args = odin_cmd(mode, wl, flags, os.path.join(outdir, "bin"), extra)
    cmd = " ".join(q(a) for a in args)
    prepare = f"rm -rf {q(outdir)} && mkdir -p {q(outdir)}"
    attempts = []
    for attempt in range(MAX_RETRIES + 1):
        if not ALLOW_BATTERY and not on_ac_power():
            sys.exit("ABORT: AC power lost during batch.")
        jo = os.path.join(rawdir, f"hyperfine_attempt{attempt}.json")
        res = hyperfine(cmd, cwd, jo, runs, warmup, prepare)
        attempts.append({k: v for k, v in res.items() if k != "times"} |
                        {"attempt": attempt, "cv": cv(res), "runs": len(res["times"])})
        log(f"  attempt {attempt}: median {res['median']*1000:.1f} ms, cv {cv(res)*100:.1f}%")
        if cv(res) <= CV_LIMIT:
            break
        time.sleep(10)
    summary = {"batch": batch, "cell": cell, "workload": wl, "config": cfg, "mode": mode,
               "flags": list(flags) + list(extra), "command": cmd, "cwd": cwd, "odin": ODIN_LABEL,
               "instrumented": instr, "hyperfine_attempts": attempts,
               "final": attempts[-1], "cv_ok": attempts[-1]["cv"] <= CV_LIMIT,
               "thermal_after": thermal(), "timestamp": datetime.datetime.now().isoformat()}
    write_json(os.path.join(rawdir, "summary.json"), summary)
    return summary


# ---------------------------------------------------------------- batches
def batch_env(_a):
    def first_line(cmd):
        r = sh(cmd)
        return (r.stdout or r.stderr).strip().splitlines()[0] if (r.stdout or r.stderr).strip() else ""
    env = {
        "timestamp": datetime.datetime.now().isoformat(),
        "sw_vers": sh(["sw_vers"]).stdout.strip(),
        "cpu": first_line(["sysctl", "-n", "machdep.cpu.brand_string"]),
        "memsize_bytes": int(first_line(["sysctl", "-n", "hw.memsize"])),
        "ncpu": int(first_line(["sysctl", "-n", "hw.ncpu"])),
        "perf_cores": int(first_line(["sysctl", "-n", "hw.perflevel0.physicalcpu"])),
        "efficiency_cores": int(first_line(["sysctl", "-n", "hw.perflevel1.physicalcpu"])),
        "sdk_version": first_line(["xcrun", "--show-sdk-version"]),
        "sdk_path": first_line(["xcrun", "--show-sdk-path"]),
        "ld": first_line(["ld", "-v"]),
        "clang": first_line(["clang", "--version"]),
        "dsymutil": first_line(["dsymutil", "--version"]),
        "odin_release_version": first_line([ODIN, "version"]),
        "odin_release_report": sh([ODIN, "report"]).stdout,
        "odin_release_tarball_sha256": "bb143e9cfcab34212fe431d40d8b728d75e6d1fd6491d7c0fa91cf97e07ec1fe",
        "odin_release_bundled_llvm": "libLLVM.dylib 20.1.8 (bundled in release libs/)",
        "upstream_sha": first_line(["git", "-C", UPSTREAM, "rev-parse", "HEAD"]),
        "llvm22_config": first_line([os.path.join(sh(["brew", "--prefix", "llvm@22"]).stdout.strip(),
                                                  "bin", "llvm-config"), "--version"]),
        "hyperfine": first_line(["hyperfine", "--version"]),
        "rustc": first_line(["rustc", "-V"]),
        "python": platform.python_version(),
        "power": sh(["pmset", "-g", "batt"]).stdout.strip(),
        "thermal": thermal(),
        "swap": sh(["sysctl", "-n", "vm.swapusage"]).stdout.strip(),
        "corpus": {d: first_line(["git", "-C", os.path.join(CORPUS, d), "rev-parse", "HEAD"])
                   for d in sorted(os.listdir(CORPUS)) if os.path.isdir(os.path.join(CORPUS, d))},
    }
    write_json(os.path.join(ROOT, "m0", "env", "env.json"), env)
    with open(os.path.join(ROOT, "m0", "env", "odin-report.txt"), "w") as f:
        f.write(env["odin_release_report"])
    log("wrote m0/env/env.json")
    assert env["upstream_sha"] == "709b1cf510c95f4890976aae2f57e06e2efde230", "upstream SHA mismatch"
    assert "709b1cf" in env["odin_release_version"], "release binary version mismatch"
    assert env["llvm22_config"] == "22.1.8", "llvm@22 version mismatch"


def batch_matrix(a):
    preflight(a.allow_battery)
    wls = a.workloads.split(",") if a.workloads else [w for w in WORKLOADS if w != "W7c_syn1m"]
    cfgs = a.configs.split(",") if a.configs else list(CONFIGS)
    for wl in wls:
        for cfg in cfgs:
            mode, flags = CONFIGS[cfg]
            if wl == "W4_core_all" and mode != "check":
                continue
            if wl == "W5_tests_core" and mode == "check":
                continue  # ODIN_TEST-only declarations; `odin check` has no test mode (DEVIATIONS.md #11)
            n = 5 if (wl in IMPORTANT_WL and cfg in IMPORTANT_CFG) else 3
            if os.path.exists(os.path.join(RAW, "matrix", f"{wl}__{cfg}", "summary.json")) and not a.force:
                log(f"skip existing {wl}__{cfg}")
                continue
            measure_cell("matrix", wl, cfg, flags, mode, n)
            time.sleep(a.cooldown)


SYSCALL_RE = re.compile(r"\[SYSTEM CALL\] (ld-link|dsymutil)\n(.+)")


def tokenize_cmd(line):
    # POSIX shell-style splitting (handles -l"objc"); shlex never expands $ in names like zmij$1.o
    return shlex.split(line)


def batch_link(a):
    preflight(a.allow_battery)
    wls = a.workloads.split(",") if a.workloads else ["W2_fmt_hello", "W3_demo", "W5_tests_core", "W6a_ols"]
    for wl in wls:
        for cfg in ["C1_none_debug", "C3_minimal"]:
            _, flags = CONFIGS[cfg]
            cell = f"{wl}__{cfg}"
            rawdir = os.path.join(RAW, "link", cell)
            outdir = os.path.join(WORK, "link", cell)
            shutil.rmtree(outdir, ignore_errors=True)
            os.makedirs(outdir, exist_ok=True)
            os.makedirs(rawdir, exist_ok=True)
            binp = os.path.join(outdir, "bin")
            cwd, args = odin_cmd("build", wl, flags, binp, ["-keep-temp-files", "-show-system-calls"])
            r = sh(args, cwd=cwd)
            with open(os.path.join(rawdir, "capture.stdout.txt"), "w") as f:
                f.write(r.stdout + "\n--stderr--\n" + r.stderr)
            calls = {k: v for k, v in SYSCALL_RE.findall(r.stdout + r.stderr)}
            out = {"cell": cell, "workload": wl, "config": cfg, "odin": ODIN_LABEL}
            for kind in ("ld-link", "dsymutil"):
                if kind not in calls:
                    continue
                toks = tokenize_cmd(calls[kind])
                script = os.path.join(rawdir, f"{kind}.sh")
                with open(script, "w") as f:
                    f.write("#!/bin/sh\nexec " + " ".join(q(t) for t in toks) + "\n")
                if kind == "ld-link":
                    prep = f"rm -f {q(binp)}"
                else:
                    prep = f"rm -rf {q(binp + '.dSYM')}"
                log(f"link: {cell}: {kind}")
                res = hyperfine(f"sh {q(script)}", cwd, os.path.join(rawdir, f"{kind}_hyperfine.json"),
                                10, 2, prep)
                out[kind] = {"mean": res["mean"], "median": res["median"], "stddev": res["stddev"],
                             "min": res["min"], "max": res["max"], "cv": cv(res),
                             "object_files": sum(1 for t in toks if t.endswith(".o"))}
            write_json(os.path.join(rawdir, "summary.json"), out)
            time.sleep(a.cooldown)


def toggle(path, a_text, b_text):
    with open(path) as f:
        s = f.read()
    if a_text in s:
        s = s.replace(a_text, b_text, 1)
    elif b_text in s:
        s = s.replace(b_text, a_text, 1)
    else:
        raise RuntimeError(f"toggle markers not found in {path}")
    with open(path, "w") as f:
        f.write(s)


EDITS = {
    # workload -> list of (scenario, relative file, text A, text B)
    "W7b_syn100k": [
        ("e3_leaf_body", "p0000/p0000.odin", "+ 0)  // EDIT_E3", "+ 1)  // EDIT_E3"),
        ("e4_signature", "p0000/p0000.odin", "leaf_1 :: proc(x: u64, s: ^common.State) -> u64 { // EDIT_E4",
         "leaf_1 :: proc(x: u64, s: ^common.State, extra := u64(0)) -> u64 { // EDIT_E4"),
        ("e5_common_const", "common/common.odin", "SCALE :: 3 // EDIT_E5", "SCALE :: 4 // EDIT_E5"),
    ],
}


def prepare_edit_copy(wl):
    cwd, target, _, _ = WORKLOADS[wl]
    dst = os.path.join(ROOT, "work", "edits", wl)
    shutil.rmtree(dst, ignore_errors=True)
    if wl == "W3_demo":
        # copy only the demo package (target path stays examples/demo)
        shutil.copytree(os.path.join(cwd, "examples", "demo"), os.path.join(dst, "examples", "demo"))
    else:
        shutil.copytree(cwd, dst, ignore=shutil.ignore_patterns(".git"))
    return dst


def batch_edits(a):
    preflight(a.allow_battery)
    toggler = os.path.join(ROOT, "m0", "scripts", "toggle.py")
    for wl in (a.workloads.split(",") if a.workloads else ["W3_demo", "W6a_ols", "W7b_syn100k"]):
        src = prepare_edit_copy(wl)
        _, target, build_extra, _ = WORKLOADS[wl]
        if wl == "W7b_syn100k":
            # make the e3 marker line toggleable: append "+ 0)" form
            p = os.path.join(src, "p0000", "p0000.odin")
            with open(p) as f:
                s = f.read()
            s = re.sub(r"\)  // EDIT_E3", " + 0)  // EDIT_E3", s, count=1)
            with open(p, "w") as f:
                f.write(s)
        scen = [("e1_noop", None, None, None), ("e2_noop_cached", None, None, None),
                ("e2b_noop_cached_nodebug", None, None, None)]
        scen += EDITS.get(wl, [])
        if wl == "W3_demo":
            scen.append(("e3_leaf_body", "examples/demo/demo.odin", "fmt.println(\"Hellope\")",
                         "fmt.println(\"Hellope!\")"))
        if wl == "W6a_ols":
            scen.append(("e3_leaf_body", "src/main.odin", "M0_EDIT := 0", "M0_EDIT := 1"))
            p = os.path.join(src, "src", "main.odin")
            with open(p) as f:
                s = f.read()
            # insert a harmless, compiled statement at the start of main's body
            s2 = re.sub(r"(\nmain :: proc\(\) \{\n)", r"\1\tM0_EDIT := 0; _ = M0_EDIT\n", s, count=1)
            if s2 == s:
                log("WARN: could not insert ols edit hook; skipping e3 for ols")
                scen = [x for x in scen if x[0] != "e3_leaf_body"]
            with open(p, "w") as f:
                f.write(s2)
        if wl == "W7b_syn100k":
            scen.append(("e3_leaf_body_cached_nodebug",) + EDITS[wl][0][1:])
        for name, rel, ta, tb in scen:
            cached = "cached" in name
            outdir = os.path.join(WORK, "edits", wl, name)
            os.makedirs(outdir, exist_ok=True)
            binp = os.path.join(outdir, "bin")
            opt = ["-o:none"] if "nodebug" in name else ["-o:none", "-debug"]
            args = [ODIN, "build"] + target + opt + (build_extra or []) + [f"-out:{binp}"]
            if cached:
                args.append("-internal-cached")
            # hyperfine injects HYPERFINE_ITERATION and a randomized-length padding variable into
            # each run's environment; Odin's -internal-cached keys on the environment, so strip them.
            cmd = "env -u HYPERFINE_ITERATION -u HYPERFINE_RANDOMIZED_ENVIRONMENT_OFFSET " + \
                " ".join(q(x) for x in args)
            # prime once (outputs and cache state are preserved for e1/e2)
            pr = sh(args, cwd=src)
            if pr.returncode != 0:
                raise RuntimeError(f"prime failed {wl} {name}: {pr.stdout[-1000:]}")
            rawdir = os.path.join(RAW, "edits", f"{wl}__{name}")
            os.makedirs(rawdir, exist_ok=True)
            state_before = sorted(os.listdir(outdir))
            cache_dirs = [d for d in ("", "..") if os.path.isdir(os.path.join(outdir, d, ".odin-cache"))]
            prepare = None
            if rel and name.startswith("e3_leaf_body_cached"):
                # content-addressed cache: every run must see a never-seen-before source state
                bumper = os.path.join(ROOT, "m0", "scripts", "bump.py")
                prepare = f"python3 -I {q(bumper)} {q(os.path.join(src, rel))}"
            elif rel:
                prepare = f"python3 -I {q(toggler)} {q(os.path.join(src, rel))} {q(ta)} {q(tb)}"
            log(f"edits: {wl}: {name}")
            res = hyperfine(cmd, src, os.path.join(rawdir, "hyperfine.json"), 10, 2, prepare)
            state_after = sorted(os.listdir(outdir))
            write_json(os.path.join(rawdir, "summary.json"), {
                "workload": wl, "scenario": name, "command": cmd, "prepare": prepare,
                "median": res["median"], "mean": res["mean"], "stddev": res["stddev"],
                "min": res["min"], "max": res["max"], "cv": cv(res),
                "outputs_before": state_before, "outputs_after": state_after,
                "cache_dir_found": cache_dirs,
                "cache_listing": sh(["find", os.path.join(src), "-maxdepth", "3", "-name", ".odin-cache"]).stdout,
                "odin": ODIN_LABEL})
            time.sleep(a.cooldown)


def batch_threads(a):
    preflight(a.allow_battery)
    for wl in (a.workloads.split(",") if a.workloads else ["W3_demo", "W5_tests_core", "W6a_ols", "W7b_syn100k"]):
        for cfg in ["C1_none_debug", "C5_check"]:
            mode, flags = CONFIGS[cfg]
            if wl == "W5_tests_core" and mode == "check":
                continue  # see DEVIATIONS.md #11
            for t in (1, 2, 4, 8):
                tag = f"{wl}__{cfg}__t{t}"
                if os.path.exists(os.path.join(RAW, "threads", tag, "summary.json")) and not a.force:
                    continue
                measure_cell("threads", wl, cfg, flags, mode, 3, extra=[f"-thread-count:{t}"], tag=tag,
                             runs=5, warmup=1)
                time.sleep(a.cooldown)


def batch_runtime(a):
    preflight(a.allow_battery)
    rawdir = os.path.join(RAW, "runtime")
    os.makedirs(rawdir, exist_ok=True)
    results = {}
    # 1) synthetic checksum validation across all build configs and two inputs
    for wl in ("W7a_syn10k", "W7b_syn100k"):
        cwd, target, _, _ = WORKLOADS[wl]
        sums = {}
        for cfg in ("C1_none_debug", "C2_none", "C3_minimal", "C4_speed"):
            _, flags = CONFIGS[cfg]
            binp = os.path.join(WORK, "runtime", wl, cfg, "bin")
            os.makedirs(os.path.dirname(binp), exist_ok=True)
            r = sh([ODIN, "build"] + target + flags + [f"-out:{binp}"], cwd=cwd)
            if r.returncode != 0:
                raise RuntimeError(r.stdout[-1000:])
            outs = [sh([binp]).stdout.strip(), sh([binp, "m0-input"]).stdout.strip()]
            syms = sh(["nm", "-U", binp]).stdout
            sums[cfg] = {"no_arg": outs[0], "with_arg": outs[1],
                         "generated_proc_symbols": len(re.findall(r"_p\d{4}::(?:leaf|inner|entry)", syms)),
                         "fold_instantiations": syms.count("common::fold")}
            if cfg in ("C2_none", "C4_speed"):
                log(f"runtime: {wl} {cfg}")
                res = hyperfine(f"{q(binp)} m0-input", cwd, os.path.join(rawdir, f"{wl}__{cfg}.json"), 20, 3)
                sums[cfg]["runtime_median_s"] = res["median"]
                sums[cfg]["runtime_cv"] = cv(res)
        with open(os.path.join(cwd, "manifest.json")) as f:
            man = json.load(f)
        vals = {v["no_arg"] for v in sums.values()}
        results[wl] = {"configs": sums, "manifest": man,
                       "checksums_agree_across_configs": len(vals) == 1,
                       "checksum_changes_with_input": all(v["no_arg"] != v["with_arg"] for v in sums.values()),
                       "all_generated_procs_present_at_o_none":
                           sums["C2_none"]["generated_proc_symbols"] == man["generated_procs"]}
    # 2) tests/benchmark packages (single-threaded runner) at -o:none and -o:speed.
    #    Full tests/benchmark at -o:none ran >9 min in smoke testing, so a fixed subset is used.
    for pkg in ("bytes", "hash", "strings", "runtime"):
        for cfg in ("C2_none", "C4_speed"):
            _, flags = CONFIGS[cfg]
            binp = os.path.join(WORK, "runtime", "tests_benchmark", pkg, cfg, "bin")
            os.makedirs(os.path.dirname(binp), exist_ok=True)
            r = sh([ODIN, "build", f"tests/benchmark/{pkg}", "-build-mode:test",
                    "-define:ODIN_TEST_FANCY=false", "-define:ODIN_TEST_THREADS=1"] + flags + [f"-out:{binp}"],
                   cwd=UPSTREAM)
            if r.returncode != 0:
                raise RuntimeError(r.stdout[-1000:])
            log(f"runtime: tests/benchmark/{pkg} {cfg}")
            rr = sh(["timeout", "300", binp], cwd=UPSTREAM)
            with open(os.path.join(rawdir, f"tests_benchmark_{pkg}__{cfg}.log"), "w") as f:
                f.write(rr.stdout + "\n--stderr--\n" + rr.stderr)
            entry = {"returncode": rr.returncode}
            if rr.returncode == 0:
                res = hyperfine(q(binp), UPSTREAM,
                                os.path.join(rawdir, f"tests_benchmark_{pkg}__{cfg}.json"), 5, 1,
                                extra=["--output=null"])
                entry.update({"median_s": res["median"], "cv": cv(res)})
            results[f"tests_benchmark_{pkg}__{cfg}"] = entry
    write_json(os.path.join(rawdir, "summary.json"), results)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("batch", choices=["env", "matrix", "link", "edits", "threads", "runtime"])
    ap.add_argument("--workloads")
    ap.add_argument("--configs")
    ap.add_argument("--force", action="store_true")
    ap.add_argument("--cooldown", type=float, default=5.0)
    ap.add_argument("--allow-battery", action="store_true",
                    help="development/smoke testing only; results must not be reported")
    a = ap.parse_args()
    {"env": batch_env, "matrix": batch_matrix, "link": batch_link, "edits": batch_edits,
     "threads": batch_threads, "runtime": batch_runtime}[a.batch](a)


if __name__ == "__main__":
    main()
