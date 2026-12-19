#!/usr/bin/env python3
"""Median per-phase wall time (ms) and instructions (M) from `--timings`, N runs per binary.

    python3 -I m6.5/scripts/phase_ms.py [-n N] SOURCE VILI [VILI...]

SOURCE is a file or a package directory. The binaries alternate run by run.
"""
import json
import os
import statistics
import subprocess
import sys
import tempfile

PH = ["parse", "check", "lower", "codegen", "link"]


def main():
    a = sys.argv[1:]
    n = 7
    if a[0] == "-n":
        n, a = int(a[1]), a[2:]
    src, vilis = a[0], a[1:]
    ms = {v: {p: [] for p in PH + ["total"]} for v in vilis}
    ins = {v: {p: [] for p in PH} for v in vilis}
    with tempfile.TemporaryDirectory() as tmp:
        for _ in range(n):
            for v in vilis:
                t = os.path.join(tmp, "t.json")
                subprocess.run([v, "build", src, "-o", os.path.join(tmp, "a.out"), "--timings", t], check=True, stdout=subprocess.DEVNULL)
                d = json.load(open(t))
                ph = {p["name"]: p for p in d["phases"]}
                for p in PH:
                    if p in ph:
                        ms[v][p].append(ph[p]["ns"] / 1e6)
                        ins[v][p].append(ph[p]["instructions"] / 1e6)
                ms[v]["total"].append(d["total_ns"] / 1e6)
    print("binary".ljust(28) + "".join(("%s ms" % p[:7]).rjust(12) for p in PH + ["total"]) + "".join(("%s M" % p[:7]).rjust(12) for p in PH))
    for v in vilis:
        row = "".join(("%.1f" % statistics.median(ms[v][p])).rjust(12) if ms[v][p] else "-".rjust(12) for p in PH + ["total"])
        row += "".join(("%.1f" % statistics.median(ins[v][p])).rjust(12) if ins[v][p] else "-".rjust(12) for p in PH)
        print(v[-28:].ljust(28) + row)


main()
