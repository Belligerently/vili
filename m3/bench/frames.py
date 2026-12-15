#!/usr/bin/env python3
"""Stack-frame statistics of arm64 executables (M3B report, item 18).

    python3 -I m3/bench/frames.py LABEL=EXE [LABEL=EXE ...] [--prefix main.]

For every function whose name starts with the prefix (default `main.`; the official
compiler's `main::` form is matched too), i.e. the program's own procedures, from `otool -tv`:
  * frame size: the bytes the prologue allocates. The sum of the immediates of
    `stp ..., [sp, #-N]!` and `sub sp, sp, #N` (with `lsl #12` honoured) before the first
    instruction that is neither, plus `str`/`stp` pre-index forms;
  * instructions, and stack memory operations: loads and stores addressed from sp or x29;
  * all of these summed over the functions, and the frame-size median and maximum.
Prints a Markdown table and writes the details as JSON next to it if --json PATH is given.
"""
import json
import re
import statistics
import subprocess
import sys

args = [a for i, a in enumerate(sys.argv[1:], 1)
        if not a.startswith("--") and sys.argv[i - 1] not in ("--json", "--prefix")]
prefix = "main."
if "--prefix" in sys.argv:
    prefix = sys.argv[sys.argv.index("--prefix") + 1]
json_out = sys.argv[sys.argv.index("--json") + 1] if "--json" in sys.argv else None
if not args:
    sys.exit(__doc__)

FN = re.compile(r"^(_?\S+):$")
INSN = re.compile(r"^[0-9a-f]+\s+(\S+)\s*(.*)$")
STACK_MEM = re.compile(r"^(ldr|str|ldp|stp|ldur|stur|ldrb|strb|ldrh|strh|ldrsb|ldrsh|ldrsw|ldurb|sturb|ldurh|sturh|ldursw)\b")


def imm(s):
    m = re.search(r"#(-?0x[0-9a-f]+|-?\d+)", s)
    return int(m.group(1), 0) if m else 0


def analyse(exe):
    out = subprocess.run(["otool", "-tvV", exe], capture_output=True, text=True).stdout
    funcs = {}
    cur = None
    for line in out.splitlines():
        m = FN.match(line.strip())
        if m:
            name = m.group(1).lstrip("_")
            # vili names procedures `main.f`, the official compiler `main::f`.
            cur = name if name.startswith(prefix) or name.startswith(prefix.rstrip(".") + "::") else None
            if cur:
                funcs[cur] = {"insts": 0, "stack_mem": 0, "frame": 0, "in_prologue": True}
            continue
        if not cur:
            continue
        m = INSN.match(line.strip())
        if not m:
            continue
        op, rest = m.group(1), m.group(2)
        f = funcs[cur]
        f["insts"] += 1
        uses_stack = "[sp" in rest or "[x29" in rest
        if STACK_MEM.match(op) and uses_stack:
            f["stack_mem"] += 1
        if f["in_prologue"]:
            if op in ("stp", "str") and "[sp, #-" in rest and rest.rstrip().endswith("!"):
                f["frame"] += -imm(rest.split("[sp")[1])
            elif op == "sub" and rest.startswith("sp, sp,"):
                n = imm(rest)
                if "lsl #12" in rest:
                    n <<= 12
                f["frame"] += n
            elif op in ("mov", "add") and rest.startswith("x29, sp"):
                pass
            elif op in ("stp", "str") and "[sp" in rest:
                pass  # callee-saved saves inside the allocated area
            else:
                f["in_prologue"] = False
    for f in funcs.values():
        del f["in_prologue"]
    return funcs


rows = {}
for a in args:
    label, exe = a.split("=", 1)
    funcs = analyse(exe)
    frames = [f["frame"] for f in funcs.values()]
    insts = sum(f["insts"] for f in funcs.values())
    stack = sum(f["stack_mem"] for f in funcs.values())
    rows[label] = {
        "functions": len(funcs),
        "instructions": insts,
        "stack_mem_ops": stack,
        "stack_mem_share": stack / insts if insts else 0,
        "frame_total": sum(frames),
        "frame_median": statistics.median(frames) if frames else 0,
        "frame_max": max(frames) if frames else 0,
        "per_function": funcs,
    }

print("| Build | Functions | Instructions | Stack loads/stores | Share | Frame bytes (sum) | Median | Max |")
print("|---|---:|---:|---:|---:|---:|---:|---:|")
for label, r in rows.items():
    print(f"| {label} | {r['functions']} | {r['instructions']} | {r['stack_mem_ops']} | {r['stack_mem_share']:.1%} | {r['frame_total']} | {r['frame_median']:.0f} | {r['frame_max']} |")
if json_out:
    with open(json_out, "w") as f:
        json.dump(rows, f, indent=1)
