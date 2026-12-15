#!/usr/bin/env python3
"""M3B benchmarks: aggregate-heavy and memory-operation-heavy workloads.

Run from the project root with the system python3 in isolated mode, on AC power with the
machine otherwise idle (m3/bench/m3b_timed.sh does this, after the M2/M3A suites):
    python3 -I m3/bench/m3b_bench.py [frontend] [backend] [e2e] [runtime] [--quick]

Workloads
  A1/A2/A3  Generated aggregate-heavy programs of ~1k/10k/100k lines (`difftest sem-emit`
            50/500/5000 snippets, seed 3): pointers and aliasing, slices, strings, struct and
            array copies, procedure groups, multiple results, defer, enums, bit_sets,
            globals. Every program is first built by the official compiler and by every
            vili backend; all executables (and the interpreter) must print the same output.
  RA1-RA5   Runtime programs (f64 matrices, an array of structs through slices, string
            processing, sorting structs, large structs by value with unions and defer),
            validated across every compiler before timing. RA0 is the empty program, for
            subtracting fixed code from sizes.

Sections
  frontend  `difftest frontend` (in-process, counting allocator: phase times, instructions,
            allocations) and `vili check` under /usr/bin/time -l, on A1-A3.
  backend   `difftest bench odin:A_k.odin` per backend on identical verified OIR, plus the
            OIR instruction mix (how much of the OIR is memory operations).
  e2e       hyperfine over `vili build` per backend and official `odin build` (-o:none,
            -o:minimal) on A1-A3, with vili per-phase timings and peak RSS. Not equal work:
            the official compiler also builds base:runtime and supports the whole language.
  runtime   RA1-RA5 built by every compiler, run under hyperfine.

Retry rule (M0): a cell whose CV exceeds 5% is re-measured at most twice; every attempt is
kept and the reported median pools all runs. Results: m3/results/m3b-bench/ (raw/ holds
every measurement; summary.json the medians). VILI_BIN / DIFFTEST_BIN select the binaries.
"""
import json
import os
import re
import statistics
import sys
import time

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
QUICK = "--quick" in sys.argv
# RESULTS_ROOT (M4) redirects the results so later milestones never write under m3/results.
RESULTS = os.path.join(ROOT, "work", "m3bbench-quick") if QUICK else (os.environ.get("RESULTS_ROOT") or os.path.join(ROOT, "m3", "results", "m3b-bench"))
os.environ["BENCH_RESULTS"] = RESULTS
sys.path.insert(0, os.path.join(ROOT, "m2", "bench"))
# The M2 helpers (run, time_l, save, env_record, text_size); bench.py is not modified.
import bench as b2  # noqa: E402

b2.RAW = os.path.join(RESULTS, "raw")
ODIN, VILI, DIFFTEST = b2.ODIN, b2.ODINC, b2.DIFFTEST
BACKENDS = ["native", "native-baseline", "cranelift"]
WORK = os.path.join(ROOT, "work", "m3bbench")
SUMMARY = os.path.join(RESULTS, "summary.json")
SECTIONS = [a for a in sys.argv[1:] if not a.startswith("--")] or ["frontend", "backend", "e2e", "runtime"]
AGG = [("A1", 50), ("A2", 500), ("A3", 5000)]
AGG_SEED = 3
COOLDOWN_S = 2


def agg_path(name):
    return os.path.join(WORK, f"{name}.odin")


def cv(xs):
    return statistics.pstdev(xs) / statistics.mean(xs) if len(xs) > 1 and statistics.mean(xs) else 0.0


def hyperfine(name, cmds, runs, warmup=3, env=None):
    """hyperfine with the retry rule; returns per-label stats over the pooled runs."""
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
            # hyperfine 2 JSON: per-run values under "measurements".
            times = prev["times"] + [m["time_wall_clock"]["value"] for m in x["measurements"]]
            run_times = [m["time_wall_clock"]["value"] for m in x["measurements"]]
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


def build_cmds(src, outdir, tag):
    cmds = {
        "official -o:none": [ODIN, "build", src, "-file", "-o:none", f"-out:{outdir}/{tag}.official_none"],
        "official -o:minimal": [ODIN, "build", src, "-file", "-o:minimal", f"-out:{outdir}/{tag}.official_minimal"],
    }
    for be in BACKENDS:
        cmds[f"vili {be}"] = [VILI, "build", src, "-o", f"{outdir}/{tag}.{be}", "--backend", be]
    return cmds


def exe_of(label, c):
    return c[-1].removeprefix("-out:") if label.startswith("official") else c[c.index("-o") + 1]


def validate(src, outdir, tag, env=None, interp=True):
    """Build with every compiler and compare outputs; returns (ok, outputs, cmds)."""
    cmds = build_cmds(src, outdir, tag)
    outs = {}
    for label, c in cmds.items():
        r = b2.run(c, cwd=outdir)
        if r.returncode != 0:
            return False, {label: r.stderr[-2000:]}, cmds
        e = b2.run([exe_of(label, c)], env=env)
        outs[label] = (e.stdout, e.returncode)
    if interp:
        e = b2.run([VILI, "interp", src], env=env)
        outs["vili interp"] = (e.stdout, e.returncode)
    return len(set(outs.values())) == 1, {k: [v[0][-300:], v[1]] for k, v in outs.items()}, cmds


# ------------------------------------------------------------------ workloads
def make_agg():
    os.makedirs(WORK, exist_ok=True)
    info = {}
    for name, k in AGG:
        r = b2.run([DIFFTEST, "sem-emit", str(k), str(AGG_SEED)])
        assert r.returncode == 0, r.stderr
        with open(agg_path(name), "w") as f:
            f.write(r.stdout)
        info[name] = {"snippets": k, "seed": AGG_SEED, "lines": r.stdout.count("\n"), "bytes": len(r.stdout)}
    return info


def oir_mix(src):
    """Counts of OIR instruction kinds in the verified OIR of `src` (memory vs other)."""
    r = b2.run([VILI, "build", src, "-o", os.path.join(WORK, "mix.out"), "--emit-oir", "-", "--backend", "native"])
    kinds = {}
    for line in r.stdout.splitlines():
        m = re.match(r"\s+(?:v\d+:\w+ = )?([a-z_.]+)", line)
        if m and not line.strip().startswith(("locals", "slots", "func", "b")) or (m and line.strip().startswith(("br", "brif"))):
            kinds[m.group(1)] = kinds.get(m.group(1), 0) + 1
    mem = sum(v for k, v in kinds.items() if k.startswith(("load", "store", "mem.", "slot.", "ptr.", "static.", "data.", "check.")))
    return {"total": sum(kinds.values()), "memory": mem, "kinds": dict(sorted(kinds.items(), key=lambda x: -x[1]))}


# ------------------------------------------------------------------ sections
def sec_frontend(summary):
    res = summary.setdefault("frontend", {})
    for name, k in AGG:
        src = agg_path(name)
        reps = {"A1": 50, "A2": 20, "A3": 5}[name]
        procs = 3 if QUICK else 5
        cells = {}
        for attempt in range(3):
            runs = []
            for i in range(procs):
                r = b2.run(["/usr/bin/time", "-l", DIFFTEST, "frontend", src, str(reps)])
                assert r.returncode == 0, r.stderr
                d = json.loads(r.stdout)
                d["time_l"] = b2.time_l(r.stderr)
                b2.save(f"frontend_{name}_a{attempt}_{i}.json", d)
                runs.append(d)
                time.sleep(1)
            cells.setdefault("runs", []).extend(runs)
            tot = [x["frontend_median_ns"] for x in cells["runs"]]
            if cv(tot) <= 0.05:
                break
        chk = []
        for i in range(procs):
            r = b2.run(["/usr/bin/time", "-l", VILI, "check", src])
            assert r.returncode == 0, r.stderr
            chk.append(b2.time_l(r.stderr))
        b2.save(f"frontend_{name}_check.json", chk)
        first = cells["runs"][0]
        entry = {"vili_check": {"wall_median_s": statistics.median(c["wall_s"] for c in chk), "max_rss_median": statistics.median(c["max_rss_bytes"] for c in chk), "peak_footprint_median": statistics.median(c["peak_footprint_bytes"] or 0 for c in chk)}}
        for key in first:
            vals = [x[key] for x in cells["runs"] if isinstance(x.get(key), (int, float))]
            if vals:
                entry[key] = statistics.median(vals)
        entry["frontend_cv_across_processes"] = cv([x["frontend_median_ns"] for x in cells["runs"]])
        entry["phases_ms"] = {ph: statistics.median(x["phases"][ph]["median_ns"] for x in cells["runs"]) / 1e6 for ph in first["phases"]}
        entry["phase_alloc_bytes"] = {ph: first["phases"][ph].get("alloc_bytes") for ph in first["phases"]}
        entry["runs"] = len(cells["runs"])
        res[name] = entry
        print(
            f"== frontend {name}: {entry['lines']:.0f} lines, {entry['oir_insts']:.0f} OIR insts; median {entry['frontend_median_ns'] / 1e6:.2f} ms "
            f"(cv across processes {entry['frontend_cv_across_processes']:.1%}); {entry['frontend_instructions_median'] / 1e6:.1f}M instructions; "
            f"alloc {entry['frontend_alloc_bytes'] / 1e6:.1f} MB in {entry['frontend_alloc_calls']:.0f} calls; vili check rss {entry['vili_check']['max_rss_median'] / 1e6:.1f} MB",
            flush=True,
        )
        print("   phases ms: " + ", ".join(f"{k} {v:.2f}" for k, v in entry["phases_ms"].items()), flush=True)


def sec_backend(summary):
    res = summary.setdefault("backend", {})
    os.makedirs(os.path.join(WORK, "obj"), exist_ok=True)
    for name, k in AGG:
        src = agg_path(name)
        entry = {"oir_mix": oir_mix(src)}
        reps = {"A1": 20, "A2": 10, "A3": 5}[name]
        for be in BACKENDS + ["none"]:
            obj = os.path.join(WORK, "obj", f"{name}.{be}.o")
            attempts = []
            for attempt in range(3):
                r = b2.run(["/usr/bin/time", "-l", DIFFTEST, "bench", f"odin:{src}", "0", "1", be, str(reps if be != "none" else 1), obj])
                if r.returncode != 0:
                    attempts.append({"error": r.stderr[-1500:]})
                    break
                d = json.loads(r.stdout.strip().splitlines()[-1])
                d["process"] = b2.time_l(r.stderr)
                b2.save(f"backend_{name}_{be}_a{attempt}.json", d)
                attempts.append(d)
                time.sleep(COOLDOWN_S)
                if be == "none" or d.get("cv", 0) <= 0.05:
                    break
            d = dict(attempts[0])
            if len(attempts) > 1 and all("reps_ns" in a for a in attempts):
                pooled = [x for a in attempts for x in a["reps_ns"]]
                d["retry"] = {"attempt_cvs": [a["cv"] for a in attempts], "pooled_median_ns": statistics.median(pooled), "pooled_cv": cv(pooled)}
            entry[be] = d
        res[name] = entry
        if all("median_ns" in entry[x] for x in BACKENDS):
            n, nb, c = entry["native"], entry["native-baseline"], entry["cranelift"]
            print(
                f"== backend {name}: {n['oir_insts']} insts ({entry['oir_mix']['memory']} memory of {entry['oir_mix']['total']} counted); "
                f"ns/inst native {n['ns_per_inst']:.0f} (cv {n['cv']:.1%}), baseline {nb['ns_per_inst']:.0f}, cranelift {c['ns_per_inst']:.0f} (cv {c['cv']:.1%}); "
                f"text {n['text_bytes']} / {nb['text_bytes']} / {c['text_bytes']}",
                flush=True,
            )
        else:
            print(f"== backend {name}: FAILED {json.dumps(entry)[:600]}", flush=True)


def sec_e2e(summary):
    res = summary.setdefault("e2e", {})
    for name, k in AGG:
        src = agg_path(name)
        d = os.path.join(WORK, "e2e", name)
        os.makedirs(d, exist_ok=True)
        ok, outs, cmds = validate(src, d, name)
        if not ok:
            print(f"== e2e {name}: DIFFERENTIAL MISMATCH, not timed: {outs}", flush=True)
            res[name] = {"error": "differential mismatch", "outputs": outs}
            continue
        runs = 3 if QUICK else (5 if name == "A3" else 10)
        hf = hyperfine(f"e2e_{name}", [(label, " ".join(b2.q(x) for x in c)) for label, c in cmds.items()], runs)
        phases = {}
        for be in BACKENDS:
            samples = []
            for i in range(3 if QUICK else 5):
                tj = os.path.join(d, f"timings_{be}_{i}.json")
                r = b2.run(cmds[f"vili {be}"] + ["--timings", tj])
                assert r.returncode == 0, r.stderr
                with open(tj) as f:
                    samples.append(json.load(f))
            phases[be] = {p["name"]: statistics.median(next(x for x in s["phases"] if x["name"] == p["name"])["ns"] for s in samples) / 1e6 for p in samples[0]["phases"]}
            phases[be]["peak_rss_bytes"] = statistics.median(s["peak_rss_bytes"] for s in samples)
        sizes = {label: {"exe_bytes": os.path.getsize(exe_of(label, c)), "text_bytes": b2.text_size(exe_of(label, c))} for label, c in cmds.items()}
        res[name] = {"build": {k: {x: y for x, y in v.items() if x not in ("times", "rss")} for k, v in hf.items()}, "vili_phases_ms": phases, "sizes": sizes}
        b2.save(f"e2e_{name}.json", {"build": hf, "vili_phases_ms": phases, "sizes": sizes})
        print(f"== e2e {name}: " + ", ".join(f"{k} {v['median_s'] * 1e3:.1f} ms (cv {v['cv']:.1%})" for k, v in hf.items()), flush=True)
        time.sleep(COOLDOWN_S)


RT_HEAD = b2.RT_HEAD

RUNTIME = {}


def load_runtime():
    d = os.path.join(ROOT, "m3", "bench", "runtime")
    for f in sorted(os.listdir(d)):
        if f.endswith(".odin.body"):
            name = f[: -len(".odin.body")]
            with open(os.path.join(d, f)) as fh:
                body = fh.read()
            m = re.search(r"^// BENCH_N: (\d+)", body, re.M)
            RUNTIME[name] = (body, int(m.group(1)) if m else 1000)


def sec_runtime(summary):
    res = summary.setdefault("runtime", {})
    load_runtime()
    d = os.path.join(WORK, "runtime")
    os.makedirs(d, exist_ok=True)
    with open(os.path.join(d, "bench_rt.c"), "w") as f:
        f.write(b2.RT_C)
    r = b2.run(["clang", "-O2", "-c", "-arch", "arm64", os.path.join(d, "bench_rt.c"), "-o", os.path.join(d, "bench_rt.o")])
    assert r.returncode == 0, r.stderr
    progs = {k: (RT_HEAD + v[0], v[1]) for k, v in RUNTIME.items()}
    progs["RA0_empty"] = (RT_HEAD + "\nmain :: proc() {\n\tprintf(\"%lld\\n\", bench_n())\n}\n", 1)
    for name, (src, n) in progs.items():
        p = os.path.join(d, f"{name}.odin")
        with open(p, "w") as f:
            f.write(src)
        # The interpreter cannot call the C helper `bench_n`, so it is not an oracle here.
        ok, outs, cmds = validate(p, d, name, env={"BENCH_N": str(n)}, interp=False)
        if not ok:
            print(f"== runtime {name}: DIFFERENTIAL MISMATCH, not timed: {outs}", flush=True)
            res[name] = {"error": "differential mismatch", "outputs": outs}
            continue
        sizes = {label: {"exe_bytes": os.path.getsize(exe_of(label, c)), "text_bytes": b2.text_size(exe_of(label, c))} for label, c in cmds.items()}
        entry = {"bench_n": n, "output": outs["official -o:none"][0].strip(), "sizes": sizes}
        if name != "RA0_empty":
            runs = 3 if QUICK else 10
            hf = hyperfine(f"runtime_{name}", [(label, b2.q(exe_of(label, c))) for label, c in cmds.items()], runs, warmup=2, env={"BENCH_N": str(n)})
            entry["run"] = {k: {x: y for x, y in v.items() if x not in ("times", "rss")} for k, v in hf.items()}
            print(f"== runtime {name} (n={n}): " + ", ".join(f"{k} {v['median_s'] * 1e3:.0f} ms (cv {v['cv']:.1%})" for k, v in hf.items()), flush=True)
            time.sleep(COOLDOWN_S)
        res[name] = entry
        b2.save(f"runtime_{name}.json", entry)


def main():
    os.makedirs(b2.RAW, exist_ok=True)
    summary = {}
    if os.path.exists(SUMMARY):
        with open(SUMMARY) as f:
            summary = json.load(f)
    summary["env"] = b2.env_record()
    summary["binaries"] = {"vili": VILI, "difftest": DIFFTEST}
    summary["workloads"] = make_agg()
    print(f"thermal before: {summary['env']['thermal']!r}", flush=True)
    for s in SECTIONS:
        print(f"## {s}", flush=True)
        {"frontend": sec_frontend, "backend": sec_backend, "e2e": sec_e2e, "runtime": sec_runtime}[s](summary)
        with open(SUMMARY, "w") as f:
            json.dump(summary, f, indent=1)
    summary["thermal_after"] = b2.thermal()
    with open(SUMMARY, "w") as f:
        json.dump(summary, f, indent=1)
    print(f"thermal after: {summary['thermal_after']!r}", flush=True)


if __name__ == "__main__":
    main()
