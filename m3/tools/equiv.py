#!/usr/bin/env python3
"""M3A behaviour-preservation check: compare two Vili builds on the same inputs.

    python3 -I m3/tools/equiv.py OLD_VILI NEW_VILI [--fuzz N] [--gen N] [--jobs J]

For every input it requires identical observable behaviour:
  * every .odin file in tests/odin/*, the M1 synthetic programs (work/m1bench) and up to
    --gen generated programs (work/difftest/gen, default all): `vili check` exit status and
    complete stderr (diagnostics, positions, categories, text), and the verified OIR text
    (`--emit-oir`) for accepted programs;
  * accepted tests/odin/run programs and the synthetic programs: the object file of every
    backend (native, native-baseline, cranelift) must be byte-identical;
  * --fuzz N mutated inputs (`difftest fuzz-dump`, default 5000): exit status and stderr;
  * generated OIR benchmark workloads (`difftest bench KIND SIZE SEED BACKEND 1 OBJ`, every
    kind, --bench-seeds seeds, default 3): the object of every backend, produced by the old
    build's difftest (next to OLD_VILI) and the new one (DIFFTEST_BIN), must be identical.
    This covers backend changes on OIR shapes the source programs do not reach.
Output: a summary line per group and every difference (first 40); exit 1 on any difference.
Inputs written to work/m3equiv/. Nothing under tests/ or m*/results is modified.
"""
import concurrent.futures as cf
import glob
import os
import subprocess
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
ARGS = []
_it = iter(sys.argv[1:])
for _a in _it:
    if _a.startswith("--"):
        next(_it, None)  # every option takes a value
    else:
        ARGS.append(_a)
if len(ARGS) != 2:
    sys.exit(__doc__)
OLD, NEW = (os.path.abspath(a) for a in ARGS)


def opt(name, default):
    if name in sys.argv:
        return int(sys.argv[sys.argv.index(name) + 1])
    return default


FUZZ = opt("--fuzz", 5000)
GEN = opt("--gen", 10**9)
JOBS = opt("--jobs", 4)
BENCH_SEEDS = opt("--bench-seeds", 3)
WORK = os.path.join(ROOT, "work", "m3equiv")
DIFFTEST = os.environ.get("DIFFTEST_BIN") or os.path.join(ROOT, "target", "release", "difftest")
BACKENDS = ["native", "native-baseline", "cranelift"]


def run(cmd):
    r = subprocess.run(cmd, capture_output=True)
    return r.returncode, r.stdout, r.stderr


def emit_oir(vili, path):
    out = os.path.join(WORK, "oir", os.path.basename(vili) + "_" + os.path.basename(path) + ".oir")
    code, _, err = run([vili, "check", path, "--emit-oir", out])
    try:
        with open(out, "rb") as f:
            oir = f.read()
        os.remove(out)
    except FileNotFoundError:
        oir = b""
    return code, err.replace(vili.encode(), b"VILI"), oir


def objects(vili, path, tag):
    res = {}
    for be in BACKENDS:
        d = os.path.join(WORK, "obj", tag, be)
        os.makedirs(d, exist_ok=True)
        exe = os.path.join(d, os.path.splitext(os.path.basename(path))[0])
        code, _, err = run([vili, "build", path, "-o", exe, "--backend", be, "--keep-obj"])
        obj = exe + ".o"
        data = b""
        if os.path.exists(obj):
            with open(obj, "rb") as f:
                data = f.read()
            os.remove(obj)
        if os.path.exists(exe):
            os.remove(exe)
        res[be] = (code, data)
    return res


def compare(path, want_objects):
    diffs = []
    a = emit_oir(OLD, path)
    b = emit_oir(NEW, path)
    if a[0] != b[0]:
        diffs.append(f"{path}: exit {a[0]} vs {b[0]}")
    if a[1] != b[1]:
        diffs.append(f"{path}: diagnostics differ:\n  old: {a[1][:300]!r}\n  new: {b[1][:300]!r}")
    if a[2] != b[2]:
        diffs.append(f"{path}: OIR differs ({len(a[2])} vs {len(b[2])} bytes)")
    if want_objects and a[0] == 0 and not diffs:
        oa = objects(OLD, path, "old")
        ob = objects(NEW, path, "new")
        for be in BACKENDS:
            if oa[be] != ob[be]:
                diffs.append(f"{path}: {be} object differs (exit {oa[be][0]} vs {ob[be][0]}, {len(oa[be][1])} vs {len(ob[be][1])} bytes)")
    return diffs


def group(name, files, want_objects):
    diffs = []
    with cf.ThreadPoolExecutor(JOBS) as ex:
        for d in ex.map(lambda p: compare(p, want_objects), files):
            diffs += d
    print(f"== {name}: {len(files)} inputs, {len(diffs)} differences", flush=True)
    return diffs


def bench_objects():
    old_dt = os.path.join(os.path.dirname(OLD), "difftest")
    if not os.path.exists(old_dt):
        print(f"== generated OIR workloads: skipped ({old_dt} not found)")
        return []
    kinds = ["small", "large", "branch", "arith", "float", "call", "pressure"]
    jobs = [(k, seed, be) for k in kinds for seed in range(1, BENCH_SEEDS + 1) for be in BACKENDS]
    odir = os.path.join(WORK, "benchobj")
    os.makedirs(odir, exist_ok=True)

    def one(job):
        k, seed, be = job
        res = []
        for tag, dt in (("old", old_dt), ("new", DIFFTEST)):
            out = os.path.join(odir, f"{k}_{seed}_{be}_{tag}.o")
            code, _, err = run([dt, "bench", k, "2000", str(seed), be, "1", out])
            data = open(out, "rb").read() if code == 0 and os.path.exists(out) else None
            res.append((code, data, err))
        (ca, da, ea), (cb, db, eb) = res
        if ca != cb or da != db:
            return [f"bench {k} 2000 {seed} {be}: object differs (exit {ca} vs {cb}; {len(da or b'')} vs {len(db or b'')} bytes) {eb[:200]!r}"]
        return []

    diffs = []
    with cf.ThreadPoolExecutor(JOBS) as ex:
        for d in ex.map(one, jobs):
            diffs += d
    print(f"== generated OIR workloads (objects x3): {len(jobs)} cases, {len(diffs)} differences", flush=True)
    return diffs


def main():
    os.makedirs(os.path.join(WORK, "oir"), exist_ok=True)
    allfail = []
    t = ROOT + "/tests/odin/"
    allfail += group("tests/odin/run (diagnostics, OIR, objects x3)", sorted(glob.glob(t + "run/*.odin")), True)
    rest = sorted(glob.glob(t + "reject/*.odin") + glob.glob(t + "unsupported/*.odin") + glob.glob(t + "abi/*.odin"))
    allfail += group("tests/odin reject/unsupported/abi (diagnostics, OIR)", rest, False)
    synth = sorted(glob.glob(ROOT + "/work/m1bench/*.odin"))
    allfail += group("synthetic S3-S5 + hello (diagnostics, OIR, objects x3)", synth, True)
    gen = sorted(glob.glob(ROOT + "/work/difftest/gen/*.odin"))[:GEN]
    allfail += group("generated programs (diagnostics, OIR)", gen, False)
    if FUZZ:
        fdir = os.path.join(WORK, "fuzz")
        if not os.path.isdir(fdir) or len(os.listdir(fdir)) < FUZZ:
            r = subprocess.run([DIFFTEST, "fuzz-dump", str(FUZZ), "77", fdir], capture_output=True, text=True)
            if r.returncode != 0:
                sys.exit(f"fuzz-dump failed: {r.stderr}")
        fz = sorted(glob.glob(fdir + "/*.odin"))[:FUZZ]
        allfail += group("fuzz-mutated inputs (diagnostics, OIR)", fz, False)
    if BENCH_SEEDS:
        allfail += bench_objects()
    for d in allfail[:40]:
        print("DIFF " + d)
    print(f"== TOTAL: {len(allfail)} differences")
    sys.exit(1 if allfail else 0)


if __name__ == "__main__":
    main()
