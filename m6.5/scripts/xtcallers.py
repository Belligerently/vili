#!/usr/bin/env python3
"""Which compiler functions call a given leaf (e.g. malloc) in an Instruments trace.

    python3 -I m6.5/scripts/xtcallers.py T.trace PROCESS LEAF_SUBSTR [SKIP_SUBSTR ...]

With UNDER=SUBSTR in the environment, only samples whose stack contains a frame matching
SUBSTR count.

For each sample of process PROCESS whose innermost frame contains LEAF_SUBSTR, reports
the first frame that names a `vili`, `oir` or `codegen_native` function (skipping frames
that contain any SKIP_SUBSTR), with sample counts.
"""
import os
import subprocess
import sys
import xml.etree.ElementTree as ET
from collections import Counter


def main():
    trace, proc, leaf = sys.argv[1:4]
    skip = sys.argv[4:]
    xml = subprocess.run(["xcrun", "xctrace", "export", "--input", trace, "--xpath",
                          '/trace-toc/run[@number="1"]/data/table[@schema="time-profile"]'],
                         capture_output=True, text=True, check=True).stdout
    root = ET.fromstring(xml)
    frames, bts, threads = {}, {}, {}
    out, n = Counter(), 0
    for row in root.iter("row"):
        th = row.find("thread")
        tf = threads.get(th.attrib["ref"], "") if "ref" in th.attrib else th.attrib.get("fmt", "")
        if "id" in th.attrib:
            threads[th.attrib["id"]] = tf
        bt = row.find("tagged-backtrace")
        if bt is None:
            bt = row.find("backtrace")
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
                    nm = fr.attrib.get("name", "?")
                    frames[fr.attrib["id"]] = nm
                    names.append(nm)
            bts[bt.attrib["id"]] = names
        if f"({proc}, pid" not in tf or not names or leaf not in names[0]:
            continue
        if os.environ.get("UNDER") and not any(os.environ["UNDER"] in x for x in names):
            continue
        n += 1
        who = next((x for x in names[1:] if any(c in x for c in ("4vili", "3oir", "codegen_native")) and not any(s in x for s in skip)), "?")
        out[who[:120]] += 1
    print(f"{n} samples")
    for k, c in out.most_common(30):
        print(f"{c:6d}  {k}")


if __name__ == "__main__":
    main()
