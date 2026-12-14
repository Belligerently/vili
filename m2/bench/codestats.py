#!/usr/bin/env python3
"""Static machine-code statistics of the benchmark objects (work/m2bench/obj/*.o).

    python3 -I m2/bench/codestats.py > m2/results/codestats.md

For each workload and backend this disassembles the object with llvm-objdump (a test-only
tool) and counts:
  * instructions;
  * stack memory operations: loads and stores addressed off sp or x29, excluding the
    frame-record and callee-saved saves/restores (stp/ldp off x29 with negative offsets,
    and the pre/post-indexed frame-record pair). These are spills, reloads,
    stack-home accesses and outgoing stack arguments;
  * frame sizes: 16 for the frame record, plus the immediate of `sub sp, sp, #N`, plus
    16 per pre-indexed callee-saved push (Cranelift; native saves its pairs inside the
    `sub sp` area, so they are already included).
Raw counts are also written to m2/results/raw/codestats.json.
"""
import json
import os
import re
import statistics
import subprocess

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
OBJ = os.path.join(ROOT, "work", "m2bench", "obj")
OBJDUMP = "/opt/homebrew/opt/llvm@22/bin/llvm-objdump"
BACKENDS = ["native", "native-baseline", "cranelift"]

STACK = re.compile(r"\[(sp|x29)(, #-?(0x[0-9a-f]+|\d+))?\]!?|\[(sp|x29)\], #-?(0x[0-9a-f]+|\d+)")


def stats(path):
    out = subprocess.run([OBJDUMP, "-d", "--no-show-raw-insn", "--no-leading-addr", path], capture_output=True, text=True).stdout
    insts = stack = 0
    frames = []
    cur = None
    for line in out.splitlines():
        line = line.strip()
        if not line:
            continue
        if line.startswith("<") and line.endswith(">:"):
            if cur is not None:
                frames.append(cur)
            cur = 0
            continue
        parts = line.split(None, 1)
        if len(parts) < 1 or parts[0].startswith("<") or "file format" in line or line.startswith("Disassembly"):
            continue
        op = parts[0]
        args = parts[1] if len(parts) > 1 else ""
        insts += 1
        if op in ("stp", "ldp") and ("x29, x30" in args):
            if cur is not None:
                cur += 16
            continue
        if op in ("stp", "ldp") and re.search(r"\[x29, #-(0x[0-9a-f]+|\d+)\]", args):
            # Native callee-saved pair: inside the `sub sp` area (already counted), not a spill.
            continue
        if op in ("stp", "ldp") and re.search(r"\[sp, #-(0x[0-9a-f]+|\d+)\]!|\[sp\], #(0x[0-9a-f]+|\d+)", args):
            # pre/post-indexed pushes and pops (Cranelift saves callee-saved registers this way)
            if op == "stp" and cur is not None:
                cur += 16
            continue
        if op == "sub" and args.startswith("sp, sp, #"):
            m = re.match(r"sp, sp, #(0x[0-9a-f]+|\d+)(, lsl #12)?", args)
            if m and cur is not None:
                v = int(m.group(1), 0)
                cur += v << 12 if m.group(2) else v
            continue
        if op.startswith(("ld", "st")) and STACK.search(args):
            stack += 1
    if cur is not None:
        frames.append(cur)
    return {"insts": insts, "stack_mem_ops": stack, "funcs": len(frames), "frame_bytes_median": statistics.median(frames) if frames else 0,
            "frame_bytes_max": max(frames) if frames else 0, "frame_bytes_mean": statistics.mean(frames) if frames else 0}


def main():
    names = sorted({f.rsplit(".", 2)[0] for f in os.listdir(OBJ) if f.endswith(".o")})
    raw = {}
    print("| Workload | backend | instructions | stack loads+stores | % of instructions | frame bytes median / mean / max |")
    print("|---|---|---:|---:|---:|---:|")
    for n in names:
        for be in BACKENDS:
            p = os.path.join(OBJ, f"{n}.{be}.o")
            if not os.path.exists(p):
                continue
            s = stats(p)
            raw[f"{n}.{be}"] = s
            print(f"| {n} | {be} | {s['insts']:,} | {s['stack_mem_ops']:,} | {100 * s['stack_mem_ops'] / max(1, s['insts']):.1f}% | {s['frame_bytes_median']:.0f} / {s['frame_bytes_mean']:.0f} / {s['frame_bytes_max']:,} |")
    with open(os.path.join(ROOT, "m2", "results", "raw", "codestats.json"), "w") as f:
        json.dump(raw, f, indent=1)


if __name__ == "__main__":
    main()
