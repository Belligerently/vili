#!/usr/bin/env python3
"""M2 benchmarks: original native backend vs Cranelift vs official Odin dev-2026-12.

Run from the project root with the system python3 in isolated mode, on AC power with the
machine otherwise idle:
    python3 -I m2/bench/bench.py [backend] [retry] [e2e] [runtime] [--quick]
(no section names = backend, e2e, runtime; `retry` re-measures high-variance backend
cells afterwards and must be named explicitly).

Sections
  backend  Backend-only comparison on IDENTICAL verified OIR, in-process
           (`difftest bench`): generated OIR shapes at ~10k/100k/1M instructions, the
           M1 synthetic programs S3-S5 lowered by the odinc frontend, and the run corpus.
           Each measurement is a separate process run under /usr/bin/time -l. Every
           generated workload is first checked: the executables built by every backend
           must print exactly what the OIR interpreter prints (`difftest bench-check`).
  e2e      End-to-end `odinc build` per backend vs official `odin build` (-o:none,
           -o:minimal) on S3-S5. Not equal work: the official compiler also compiles
           base:runtime, uses LLVM, and supports the whole language.
  runtime  Generated-code performance: runtime workloads compiled by every compiler,
           validated (identical stdout) before timing.

All raw measurements are kept in m2/results/raw/ (one JSON per measurement, plus the
hyperfine exports); m2/results/summary.json collects them. M0/M1 data is never touched.
"""
import json
import os
import re
import statistics
import subprocess
import sys
import time

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
ODIN = os.path.join(ROOT, "third_party", "odin-release", "odin-macos-arm64-nightly+2026-12-01", "odin")
# M3 additions (behaviour unchanged when unset): VILI_BIN / DIFFTEST_BIN select the binaries,
# BENCH_RESULTS redirects the results directory so later milestones never overwrite m2/results.
ODINC = os.environ.get("VILI_BIN") or os.path.join(ROOT, "target", "release", "vili")  # the compiler binary (named odinc before the Vili rename; result labels keep "odinc" so new runs stay comparable with the recorded data)
DIFFTEST = os.environ.get("DIFFTEST_BIN") or os.path.join(ROOT, "target", "release", "difftest")
WORK = os.path.join(ROOT, "work", "m2bench")
QUICK = "--quick" in sys.argv
# Quick (smoke-test) runs never write into the results directory.
RESULTS = os.path.join(WORK, "quick") if QUICK else (os.environ.get("BENCH_RESULTS") or os.path.join(ROOT, "m2", "results"))
RAW = os.path.join(RESULTS, "raw")
SUMMARY = os.path.join(RESULTS, "summary.json")
SECTIONS = [a for a in sys.argv[1:] if not a.startswith("--")] or ["backend", "e2e", "runtime"]
BACKENDS = ["native", "native-baseline", "cranelift"]
KINDS = ["small", "large", "branch", "arith", "float", "call", "pressure"]
SIZES = [10_000, 100_000] if QUICK else [10_000, 100_000, 1_000_000]
SEED = 1
COOLDOWN_S = 2


def run(cmd, env=None, **kw):
    e = dict(os.environ)
    if env:
        e.update(env)
    return subprocess.run(cmd, capture_output=True, text=True, env=e, **kw)


def time_l(err):
    def num(pat):
        m = re.search(pat, err)
        return int(m.group(1)) if m else None

    m = re.search(r"([\d.]+) real\s+([\d.]+) user\s+([\d.]+) sys", err)
    return {
        "wall_s": float(m.group(1)) if m else None,
        "user_s": float(m.group(2)) if m else None,
        "sys_s": float(m.group(3)) if m else None,
        "max_rss_bytes": num(r"(\d+)\s+maximum resident set size"),
        "peak_footprint_bytes": num(r"(\d+)\s+peak memory footprint"),
        "instructions_retired": num(r"(\d+)\s+instructions retired"),
        "cycles_elapsed": num(r"(\d+)\s+cycles elapsed"),
    }


def save(name, obj):
    with open(os.path.join(RAW, name), "w") as f:
        json.dump(obj, f, indent=1)


def thermal():
    r = run(["pmset", "-g", "therm"])
    return r.stdout.strip()


def env_record():
    def out(cmd):
        try:
            return run(cmd).stdout.strip() or run(cmd).stderr.strip()
        except OSError as e:
            return f"unavailable: {e}"

    return {
        "date": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        "sw_vers": out(["sw_vers"]),
        "cpu": out(["sysctl", "-n", "machdep.cpu.brand_string"]),
        "memsize": out(["sysctl", "-n", "hw.memsize"]),
        "ncpu": out(["sysctl", "-n", "hw.ncpu"]),
        "rustc": out(["rustc", "-V"]),
        "clang": out(["clang", "--version"]).splitlines()[0],
        "ld": out(["ld", "-v"]).splitlines()[0] if out(["ld", "-v"]) else "",
        "odin": out([ODIN, "version"]),
        "odinc_backends": out([ODINC, "--backends"]).split(),
        "hyperfine": out(["hyperfine", "--version"]),
        "power": out(["pmset", "-g", "batt"]),
        "thermal": thermal(),
    }


# ------------------------------------------------------------------ section: backend
def bench_backend(summary):
    os.makedirs(os.path.join(WORK, "obj"), exist_ok=True)
    res = summary.setdefault("backend", {})
    # 1. Validate every generated workload at every size (executables vs interpreter).
    checks = {}
    for kind in KINDS:
        for size in SIZES:
            r = run([DIFFTEST, "bench-check", kind, str(size), str(SEED)])
            line = (r.stdout.strip().splitlines() or ["(no output)"])[-1]
            checks[f"{kind}_{size}"] = {"ok": r.returncode == 0, "line": line}
            print(f"   {line}", flush=True)
    res["checks"] = checks
    save("backend_checks.json", checks)

    workloads = [(k, s) for k in KINDS for s in SIZES]
    m1 = os.path.join(ROOT, "work", "m1bench")
    for name in ["S3_synth_1k", "S4_synth_10k", "S5_synth_100k"]:
        workloads.append((f"odin:{os.path.join(m1, name + '.odin')}", 0))
    workloads.append(("corpus", 0))

    for kind, size in workloads:
        label = kind if not kind.startswith("odin:") else os.path.basename(kind[5:])[:-5]
        key = f"{label}_{size}" if size else label
        if kind in KINDS and not checks.get(key, {}).get("ok"):
            print(f"== {key}: validation failed, not timed", flush=True)
            res[key] = {"error": "validation failed"}
            continue
        reps = 20 if size and size <= 10_000 else (3 if size >= 1_000_000 else 10)
        if QUICK:
            reps = min(reps, 3)
        entry = {}
        for be in BACKENDS + ["none"]:
            obj = os.path.join(WORK, "obj", f"{key}.{be}.o")
            cmd = [DIFFTEST, "bench", kind, str(size), str(SEED), be, str(reps if be != "none" else 1), obj]
            r = run(["/usr/bin/time", "-l"] + cmd)
            if r.returncode != 0:
                print(f"== {key} {be}: FAILED {r.stderr[-500:]}", flush=True)
                entry[be] = {"error": r.stderr[-2000:]}
                continue
            d = json.loads(r.stdout.strip().splitlines()[-1])
            d["process"] = time_l(r.stderr)
            entry[be] = d
            save(f"backend_{key}_{be}.json", d)
            time.sleep(COOLDOWN_S)
        res[key] = entry
        if all(b in entry and "median_ns" in entry[b] for b in BACKENDS):
            n, c, nb = entry["native"], entry["cranelift"], entry["native-baseline"]
            print(
                f"== {key}: {n['oir_insts']} insts; ns/inst native {n['ns_per_inst']:.0f} (cv {n['cv']:.1%}), "
                f"baseline {nb['ns_per_inst']:.0f}, cranelift {c['ns_per_inst']:.0f} (cv {c['cv']:.1%}); "
                f"speedup {c['median_ns'] / n['median_ns']:.1f}x; alloc MB {n['alloc_bytes'] / 1e6:.1f} vs {c['alloc_bytes'] / 1e6:.1f}; "
                f"text {n['text_bytes']} vs {c['text_bytes']}",
                flush=True,
            )


def bench_retry(summary):
    """M0 rule: a measurement whose CV exceeds 5% is re-run at most twice. Every attempt
    is kept; the reported figure is the median over ALL repetitions of all attempts
    (pooled, so no attempt is selected), and the pooled CV is recorded as-is."""
    res = summary.get("backend", {})
    for key, entry in res.items():
        if key == "checks" or not isinstance(entry, dict):
            continue
        for be in BACKENDS:
            d = entry.get(be)
            if not d or "reps_ns" not in d or d["cv"] <= 0.05:
                continue
            attempts = [d]
            for n in (1, 2):
                cmd = [DIFFTEST, "bench", d["kind"], str(d["size"]), str(d["seed"]), be, str(len(d["reps_ns"]))]
                r = run(["/usr/bin/time", "-l"] + cmd)
                if r.returncode != 0:
                    break
                a = json.loads(r.stdout.strip().splitlines()[-1])
                a["process"] = time_l(r.stderr)
                save(f"backend_{key}_{be}_retry{n}.json", a)
                attempts.append(a)
                time.sleep(COOLDOWN_S)
                if a["cv"] <= 0.05:
                    break
            pooled = sorted(x for a in attempts for x in a["reps_ns"])
            mean = sum(pooled) / len(pooled)
            sd = (sum((x - mean) ** 2 for x in pooled) / len(pooled)) ** 0.5
            d["retry"] = {
                "attempt_cvs": [a["cv"] for a in attempts],
                "pooled_reps": len(pooled),
                "pooled_median_ns": statistics.median(pooled),
                "pooled_cv": sd / mean,
                "pooled_instructions_median": statistics.median(a["instructions_median"] for a in attempts),
            }
            print(f"   retry {key} {be}: cvs {[round(c, 3) for c in d['retry']['attempt_cvs']]}, pooled median {d['retry']['pooled_median_ns'] / 1e6:.2f} ms (cv {d['retry']['pooled_cv']:.1%})", flush=True)


# ------------------------------------------------------------------ section: e2e
def hyperfine(name, cmds, runs, warmup=3, env=None):
    out = os.path.join(RAW, f"hyperfine_{name}.json")
    args = ["hyperfine", "-N", "--warmup", str(warmup), "--runs", str(runs), "--export-json", out]
    for label, c in cmds:
        args += ["-n", label, c]
    r = run(args, env=env)
    if r.returncode != 0:
        raise RuntimeError(r.stderr)
    with open(out) as f:
        data = json.load(f)
    res = {}
    for x in data["results"]:
        sm = x["summary"]
        w = sm["time_wall_clock"]
        res[x.get("name") or x["command"]] = {
            "median_s": w["median"], "mean_s": w["mean"], "stddev_s": w["stddev"], "min_s": w["min"], "max_s": w["max"],
            "cv": (w["stddev"] or 0) / w["mean"], "user_mean_s": sm["time_user"]["mean"], "system_mean_s": sm["time_system"]["mean"],
            "peak_rss_median_bytes": sm["memory_peak_resident"]["median"],
            "instructions_median": sm.get("instructions", {}).get("median"),
        }
    return res


def q(s):
    return "'" + s.replace("'", "'\\''") + "'"


def bench_e2e(summary):
    res = summary.setdefault("e2e", {})
    for name in ["S3_synth_1k", "S4_synth_10k", "S5_synth_100k"]:
        src = os.path.join(ROOT, "work", "m1bench", name + ".odin")
        d = os.path.join(WORK, "e2e", name)
        os.makedirs(d, exist_ok=True)
        builds = {
            "official -o:none": [ODIN, "build", src, "-file", "-o:none", f"-out:{d}/official_none"],
            "official -o:minimal": [ODIN, "build", src, "-file", "-o:minimal", f"-out:{d}/official_minimal"],
        }
        for be in BACKENDS:
            builds[f"odinc {be}"] = [ODINC, "build", src, "-o", f"{d}/odinc_{be}", "--backend", be]
        outs = {}
        for label, c in builds.items():
            r = run(c)
            if r.returncode != 0:
                raise RuntimeError(f"{label}: {r.stderr}")
            exe = c[-1].removeprefix("-out:") if label.startswith("official") else c[c.index("-o") + 1]
            e = run([exe])
            outs[label] = (e.stdout, e.returncode)
        if len(set(outs.values())) != 1:
            print(f"== e2e {name}: DIFFERENTIAL MISMATCH, not timed: {outs}", flush=True)
            res[name] = {"error": "differential mismatch", "outputs": {k: list(v) for k, v in outs.items()}}
            continue
        runs = 3 if QUICK else (5 if name.startswith("S5") else 10)
        hf = hyperfine(f"e2e_{name}", [(k, " ".join(q(x) for x in v)) for k, v in builds.items()], runs)
        phases = {}
        for be in BACKENDS:
            samples = []
            for i in range(3 if QUICK else 5):
                tj = os.path.join(d, f"timings_{be}_{i}.json")
                r = run(builds[f"odinc {be}"] + ["--timings", tj])
                assert r.returncode == 0, r.stderr
                with open(tj) as f:
                    samples.append(json.load(f))
            phases[be] = {
                p["name"]: statistics.median(next(x for x in s["phases"] if x["name"] == p["name"])["ns"] for s in samples) / 1e6
                for p in samples[0]["phases"]
            }
            phases[be]["peak_rss_bytes"] = statistics.median(s["peak_rss_bytes"] for s in samples)
        sizes = {}
        for label, c in builds.items():
            exe = c[-1].removeprefix("-out:") if label.startswith("official") else c[c.index("-o") + 1]
            sizes[label] = {"exe_bytes": os.path.getsize(exe), "text_bytes": text_size(exe)}
        res[name] = {"build": hf, "odinc_phases_ms": phases, "sizes": sizes}
        save(f"e2e_{name}.json", res[name])
        line = ", ".join(f"{k} {v['median_s'] * 1e3:.1f} ms" for k, v in hf.items())
        print(f"== e2e {name}: {line}", flush=True)
        print("   codegen ms: " + ", ".join(f"{be} {phases[be]['codegen']:.1f}" for be in BACKENDS), flush=True)
        time.sleep(COOLDOWN_S)


def text_size(path):
    r = run(["size", "-m", path])
    m = re.search(r"Section __text: (\d+)", r.stdout)
    return int(m.group(1)) if m else None


# ------------------------------------------------------------------ section: runtime
RT_C = r"""#include <stdlib.h>
long long bench_n(void) { const char *s = getenv("BENCH_N"); return s ? atoll(s) : 1000; }
"""

RT_HEAD = """package main

foreign import libc "system:System"
foreign import rt "bench_rt.o"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}
foreign rt {
	bench_n :: proc "c" () -> i64 ---
}
"""

RUNTIME = {
    # Integer arithmetic at several widths, division, shifts; one call per iteration.
    "R1_int": ("""
mix :: proc(x: u64, i: u64) -> u64 {
	h := x ~ (i * 0x9E3779B97F4A7C15)
	h ~= h >> 31
	h *= 0xBF58476D1CE4E5B9
	h ~= h >> 27
	return h
}

main :: proc() {
	n := bench_n()
	h: u64 = 1
	s: i32 = 0
	for i in 0..<n {
		h = mix(h, u64(i))
		a := i32(h & 0xffff) - 30000
		b := i32((h >> 16) & 0xff) | 1
		s += a / b + a % b
		s ~= i32(i16(h >> 40)) << 3
	}
	printf("int %llu %d\\n", h, s)
}
""", 20_000_000),
    # Floating point: logistic map, f32/f64 mixing, division.
    "R2_float": ("""
main :: proc() {
	n := bench_n()
	sum: f64 = 0
	x: f64 = 0.5
	y: f32 = 0.25
	for i in 0..<n {
		x = 3.7 * x * (1.0 - x)
		y = y * 0.999 + f32(x) * 0.001
		t := f64(i) * 1.0e-7
		sum += x * t - f64(y) / (1.0 + t)
	}
	printf("float %.6f %.6f %.6f\\n", sum, x, f64(y))
}
""", 20_000_000),
    # Branch-heavy: Collatz lengths plus a switch.
    "R3_branch": ("""
main :: proc() {
	n := bench_n()
	total: u64 = 0
	maxlen: u64 = 0
	for i in 1..=n {
		x := u64(i)
		steps: u64 = 0
		for x != 1 {
			if x & 1 == 0 {
				x >>= 1
			} else {
				x = 3 * x + 1
			}
			steps += 1
		}
		total += steps
		if steps > maxlen {
			maxlen = steps
		}
		switch steps % 5 {
		case 0:
			total += 1
		case 1, 2:
			total ~= steps
		case:
			total += steps >> 1
		}
	}
	printf("branch %llu %llu\\n", total, maxlen)
}
""", 1_500_000),
    # Procedure calls with many arguments (some on the stack), int and float.
    "R4_calls": ("""
f8 :: proc(a, b, c, d, e, f, g, h: i64) -> i64 {
	return a * 3 + b - c * d + (e ~ f) - (g >> 2) + h
}

f10 :: proc(a, b, c, d, e, f, g, h, i, j: i64) -> i64 {
	return f8(a, b, c, d, e, f, g, h) ~ (i + j)
}

fl :: proc(a: i64, x: f64, y: f32) -> f64 {
	return f64(a & 1023) * 0.5 + x * 0.25 + f64(y)
}

main :: proc() {
	n := bench_n()
	acc: i64 = 7
	fx: f64 = 1
	for i in 0..<n {
		acc = f10(acc, i, 3, i & 7, acc >> 3, 11, i, acc, -5, i >> 1)
		fx = fl(acc, fx, f32(i & 15))
	}
	printf("calls %lld %.6f\\n", acc, fx)
}
""", 10_000_000),
    # Recursion.
    "R5_recursion": ("""
fib :: proc(n: i64) -> i64 {
	if n < 2 {
		return n
	}
	return fib(n - 1) + fib(n - 2)
}

is_even :: proc(n: u64) -> bool {
	if n == 0 {
		return true
	}
	return is_odd(n - 1)
}

is_odd :: proc(n: u64) -> bool {
	if n == 0 {
		return false
	}
	return is_even(n - 1)
}

main :: proc() {
	n := bench_n()
	odd: i64 = 0
	for i in 0..<u64(n) * 200 {
		if is_odd(i & 63) {
			odd += 1
		}
	}
	printf("rec %lld %lld\\n", fib(n), odd)
}
""", 36),
    # Global data access in a callee.
    "R6_globals": ("""
g_a: u64 = 1
g_b: i32 = 7
g_c: f64 = 0.5
g_d: u16 = 3

bump :: proc(i: i64) {
	g_a = g_a * 6364136223846793005 + u64(i)
	g_b ~= i32(g_a >> 33)
	g_c = g_c * 0.5 + f64(g_b & 15)
	g_d += u16(g_a >> 60)
}

main :: proc() {
	n := bench_n()
	for i in 0..<n {
		bump(i)
	}
	printf("globals %llu %d %.6f %d\\n", g_a, g_b, g_c, i32(g_d))
}
""", 20_000_000),
}


def rt_mixed():
    """R7: the M1 synthetic call tree (200 procedures; loops, branches, switches),
    with the per-procedure loop count read at run time."""
    sys.path.insert(0, os.path.join(ROOT, "m1", "bench"))
    import bench as m1bench  # noqa: E402  (M1's generator, reused unchanged)

    src = m1bench.synth(200)
    src = src.replace('foreign libc {\n\tprintf', 'foreign import rt "bench_rt.o"\nforeign rt {\n\tbench_n :: proc "c" () -> i64 ---\n}\nforeign libc {\n\tprintf')
    src = src.replace("\th = p_0(h + u64(r), 4)", "\th = p_0(h + u64(r), i32(bench_n()))")
    src = src.replace("for r in 0..<3 {", "for r in 0..<30 {")
    return src, 6000


def bench_runtime(summary):
    res = summary.setdefault("runtime", {})
    d = os.path.join(WORK, "runtime")
    os.makedirs(d, exist_ok=True)
    with open(os.path.join(d, "bench_rt.c"), "w") as f:
        f.write(RT_C)
    r = run(["clang", "-O2", "-c", "-arch", "arm64", os.path.join(d, "bench_rt.c"), "-o", os.path.join(d, "bench_rt.o")])
    assert r.returncode == 0, r.stderr
    progs = {k: (RT_HEAD + v[0], v[1]) for k, v in RUNTIME.items()}
    progs["R7_mixed"] = rt_mixed()
    # Empty program per compiler, to subtract fixed runtime/startup code from sizes.
    progs["R0_empty"] = (RT_HEAD + "\nmain :: proc() {\n\tprintf(\"%lld\\n\", bench_n())\n}\n", 1)
    for name, (src, n) in progs.items():
        p = os.path.join(d, f"{name}.odin")
        with open(p, "w") as f:
            f.write(src)
        exes = {
            "official -o:none": ([ODIN, "build", p, "-file", "-o:none", f"-out:{d}/{name}.official_none"], f"{d}/{name}.official_none"),
            "official -o:minimal": ([ODIN, "build", p, "-file", "-o:minimal", f"-out:{d}/{name}.official_minimal"], f"{d}/{name}.official_minimal"),
        }
        for be in BACKENDS:
            exes[f"odinc {be}"] = ([ODINC, "build", p, "-o", f"{d}/{name}.{be}", "--backend", be], f"{d}/{name}.{be}")
        outs = {}
        for label, (c, exe) in exes.items():
            r = run(c, cwd=d)
            if r.returncode != 0:
                raise RuntimeError(f"{name} {label}: {r.stderr}")
            e = run([exe], env={"BENCH_N": str(n)})
            outs[label] = (e.stdout, e.returncode)
        if len(set(outs.values())) != 1:
            print(f"== runtime {name}: DIFFERENTIAL MISMATCH, not timed: {outs}", flush=True)
            res[name] = {"error": "differential mismatch", "outputs": {k: list(v) for k, v in outs.items()}}
            continue
        sizes = {label: {"exe_bytes": os.path.getsize(exe), "text_bytes": text_size(exe)} for label, (_, exe) in exes.items()}
        entry = {"bench_n": n, "output": outs["official -o:none"][0].strip(), "sizes": sizes}
        if name != "R0_empty":
            runs = 3 if QUICK else 10
            entry["run"] = hyperfine(f"runtime_{name}", [(label, q(exe)) for label, (_, exe) in exes.items()], runs, warmup=2, env={"BENCH_N": str(n)})
            entry["time_l"] = {}
            for label, (_, exe) in exes.items():
                r = run(["/usr/bin/time", "-l", exe], env={"BENCH_N": str(n)})
                entry["time_l"][label] = time_l(r.stderr)
            line = ", ".join(f"{k} {v['median_s'] * 1e3:.0f} ms" for k, v in entry["run"].items())
            print(f"== runtime {name} (n={n}): {line}", flush=True)
            time.sleep(COOLDOWN_S)
        res[name] = entry
        save(f"runtime_{name}.json", entry)


def main():
    os.makedirs(RAW, exist_ok=True)
    os.makedirs(WORK, exist_ok=True)
    summary = {}
    if os.path.exists(SUMMARY):
        with open(SUMMARY) as f:
            summary = json.load(f)
    summary["env"] = env_record()
    summary["quick"] = QUICK
    print(f"thermal before: {summary['env']['thermal']!r}", flush=True)
    for s in SECTIONS:
        print(f"## {s}", flush=True)
        {"backend": bench_backend, "retry": bench_retry, "e2e": bench_e2e, "runtime": bench_runtime}[s](summary)
        with open(SUMMARY, "w") as f:
            json.dump(summary, f, indent=1)
    summary["thermal_after"] = thermal()
    print(f"thermal after: {summary['thermal_after']!r}", flush=True)
    with open(SUMMARY, "w") as f:
        json.dump(summary, f, indent=1)


if __name__ == "__main__":
    main()
