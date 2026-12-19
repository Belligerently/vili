#!/usr/bin/env python3
"""Summarise an Instruments Time Profiler trace by function.

    xcrun xctrace record --template "Time Profiler" --output T.trace --launch -- CMD...
    python3 -I m6.5/scripts/xtprof.py T.trace [--top N] [--filter SUBSTR] [--process NAME] [--under SUBSTR]

With --process, only samples from threads of processes named NAME are counted (for traces
recorded with --all-processes, e.g. a loop of compiles whose link runs in clang/ld).
With --under, only samples whose stack contains a frame matching SUBSTR are counted, so
the percentages are shares of that subtree.

Exports the time-profile table and prints, per function, the share of samples in which it
is the innermost frame (self) and in which it appears anywhere (inclusive). Rust symbols
are shortened (crate paths and hashes removed). Standard library only.
"""
import re
import subprocess
import sys
import xml.etree.ElementTree as ET
from collections import Counter


def short(name):
    name = re.sub(r"::h[0-9a-f]{16}$", "", name)
    name = re.sub(r"<([^<>]*) as ([^<>]*)>", r"\1", name)
    return name[:110]


def main():
    trace = sys.argv[1]
    top = int(sys.argv[sys.argv.index("--top") + 1]) if "--top" in sys.argv else 40
    filt = sys.argv[sys.argv.index("--filter") + 1] if "--filter" in sys.argv else None
    proc = sys.argv[sys.argv.index("--process") + 1] if "--process" in sys.argv else None
    under = sys.argv[sys.argv.index("--under") + 1] if "--under" in sys.argv else None
    threads = {}  # id -> fmt
    xml = subprocess.run(
        ["xcrun", "xctrace", "export", "--input", trace, "--xpath", '/trace-toc/run[@number="1"]/data/table[@schema="time-profile"]'],
        capture_output=True, text=True, check=True).stdout
    root = ET.fromstring(xml)
    frames = {}  # id -> name
    bts = {}  # id -> [frame names]
    self_c, incl_c, n = Counter(), Counter(), 0
    for row in root.iter("row"):
        th = row.find("thread")
        if th is not None:
            if "ref" in th.attrib:
                tfmt = threads.get(th.attrib["ref"], "")
            else:
                tfmt = th.attrib.get("fmt", "")
                threads[th.attrib["id"]] = tfmt
            if proc and f"({proc}, pid" not in tfmt:
                continue
        bt = row.find("tagged-backtrace") if row.find("tagged-backtrace") is not None else row.find("backtrace")
        if bt is None:
            continue
        if "ref" in bt.attrib:
            names = bts.get(bt.attrib["ref"], [])
        else:
            names = []
            for fr in bt.findall("frame"):
                if "ref" in fr.attrib:
                    names.append(frames.get(fr.attrib["ref"], "?"))
                else:
                    nm = short(fr.attrib.get("name", "?"))
                    frames[fr.attrib["id"]] = nm
                    names.append(nm)
            bts[bt.attrib["id"]] = names
        if not names:
            continue
        if under and not any(under in nm for nm in names):
            continue
        n += 1
        self_c[names[0]] += 1
        for nm in set(names):
            incl_c[nm] += 1
    print(f"{n} samples")
    print("== self")
    for nm, c in self_c.most_common(top):
        if not filt or filt in nm:
            print(f"{100 * c / n:5.1f}%  {nm}")
    print("== inclusive")
    for nm, c in incl_c.most_common(top * 3):
        if not filt or filt in nm:
            print(f"{100 * c / n:5.1f}%  {nm}")


if __name__ == "__main__":
    main()
