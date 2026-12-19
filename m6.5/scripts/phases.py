#!/usr/bin/env python3
"""Per-phase instructions retired (minimum of N runs) for one or more vili binaries.

    python3 -I m6.5/scripts/phases.py [-n N] FILE.odin VILI [VILI...]

Prints one row per binary: millions of instructions per phase from `--timings`, the
compile total (startup through write_object, link excluded) and peak RSS (MiB).
"""
import json
import os
import subprocess
import sys
import tempfile

PH = ["startup", "parse", "check", "lower", "verify", "codegen", "write_object"]


def run(vili, src, tmp):
    t = os.path.join(tmp, "t.json")
    subprocess.run([vili, "build", src, "-o", os.path.join(tmp, "a.out"), "--timings", t], check=True, stdout=subprocess.DEVNULL)
    d = json.load(open(t))
    return {p["name"]: p["instructions"] for p in d["phases"]}, d["peak_rss_bytes"]


def main():
    a = sys.argv[1:]
    n = 3
    if a[0] == "-n":
        n = int(a[1])
        a = a[2:]
    src, vilis = a[0], a[1:]
    print("binary".ljust(28) + "".join(p[:7].rjust(9) for p in PH) + "  compile    rss")
    with tempfile.TemporaryDirectory() as tmp:
        for v in vilis:
            best, rss = {}, 0
            for _ in range(n):
                ph, r = run(v, src, tmp)
                for k, x in ph.items():
                    best[k] = min(best.get(k, x), x)
                rss = max(rss, r)
            tot = sum(best.get(p, 0) for p in PH)
            label = os.path.relpath(v)[-28:]
            print(label.ljust(28) + "".join(f"{best.get(p, 0) / 1e6:9.1f}" for p in PH) + f"{tot / 1e6:9.1f}{rss / 2**20:7.1f}")


if __name__ == "__main__":
    main()
