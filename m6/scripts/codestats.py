#!/usr/bin/env python3
"""M6 static code statistics for an arm64 Mach-O executable or object.

    python3 -I m6/scripts/codestats.py EXE [--json OUT] [--funcs N] [--only PREFIX]

Disassembles `__text` with `otool -tV` and reports, per function and in total:
  insts            instructions
  frame            bytes of `sub sp, sp, #...` in the prologue (locals and spill area)
  csave            callee-saved register pairs stored in the prologue (stp x19.., d8..)
  sp_ld / sp_st    loads and stores addressed from sp (stack traffic)
  st_reload        a store to [sp, #k] followed directly by a load from [sp, #k]
  addr_fold        `add xA, xB, #k` followed directly by a load or store through [xA]
                   (the offset could have been folded into the access)
  movs             register-to-register moves (`mov`, `fmov` between registers)
  zero_init        `str xzr, [sp...]` and `mov xN, #0x0` before the first branch
  br_next          unconditional branches to the next instruction
  branches         all branches (b, b.cond, cbz/cbnz, tbz/tbnz)
  calls            bl / blr

The patterns are deliberately simple and local: they count code the backend could have
avoided, not proofs of redundancy. Use the same script on every binary being compared.
"""
import json
import re
import subprocess
import sys
from collections import defaultdict

FIELDS = ["insts", "frame", "csave", "sp_ld", "sp_st", "st_reload", "addr_fold", "movs", "zero_init", "br_next", "branches", "calls"]


def disasm(path):
    out = subprocess.run(["otool", "-tV", path], capture_output=True, text=True, check=True).stdout
    funcs, cur = [], None
    for line in out.splitlines():
        if line.endswith(":") and "\t" not in line:
            if line.startswith(path) or line.startswith("(__TEXT"):
                continue
            cur = (line[:-1], [])
            funcs.append(cur)
            continue
        parts = line.split("\t")
        if cur is None or len(parts) < 2:
            continue
        addr = int(parts[0], 16)
        op = parts[1].strip()
        args = parts[2].strip() if len(parts) > 2 else ""
        cur[1].append((addr, op, args))
    return funcs


SP_MEM = re.compile(r"\[sp(?:, #(-?0x[0-9a-f]+|-?\d+))?\]")
REG_MEM = re.compile(r"\[(x\d+)(?:, #(-?0x[0-9a-f]+|-?\d+))?\]")
LDST = ("ldr", "str", "ldp", "stp", "ldur", "stur", "ldrb", "strb", "ldrh", "strh", "ldrsb", "ldrsh", "ldrsw")


def num(s):
    return int(s, 0) if s else 0


def stats(insts):
    s = dict.fromkeys(FIELDS, 0)
    s["insts"] = len(insts)
    seen_branch = False
    for k, (addr, op, args) in enumerate(insts):
        nxt = insts[k + 1] if k + 1 < len(insts) else None
        if op == "sub" and args.startswith("sp, sp, #") and k < 4:
            s["frame"] += num(args.split("#")[1].split(",")[0])
        if op == "stp" and "[x29, #-" in args and k < 16:
            s["csave"] += 1
        if op.startswith(("b.", "cb", "tb")) or op == "b":
            s["branches"] += 1
            seen_branch = True
            if op == "b" and nxt is not None and args.startswith("0x") and int(args.split()[0], 16) == nxt[0]:
                s["br_next"] += 1
        if op in ("bl", "blr"):
            s["calls"] += 1
        m = SP_MEM.search(args)
        if m and op in LDST:
            if op.startswith("ld"):
                s["sp_ld"] += 1
            elif op.startswith("st"):
                s["sp_st"] += 1
                if not seen_branch and args.startswith(("xzr", "wzr")):
                    s["zero_init"] += 1
            if op == "str" and nxt is not None and nxt[1] == "ldr":
                m2 = SP_MEM.search(nxt[2])
                if m2 and num(m2.group(1)) == num(m.group(1)):
                    s["st_reload"] += 1
        if op == "mov" and re.fullmatch(r"[xw]\d+, #0x0", args) and not seen_branch:
            s["zero_init"] += 1
        if (op == "mov" and re.fullmatch(r"[xw]\d+, [xw]\d+", args)) or (op == "fmov" and re.fullmatch(r"[sd]\d+, [sd]\d+", args)):
            s["movs"] += 1
        if op == "add" and nxt is not None and nxt[1] in LDST:
            a = [x.strip() for x in args.split(",")]
            if len(a) == 3 and a[2].startswith("#") and not a[1] == "sp":
                m2 = REG_MEM.search(nxt[2])
                if m2 and m2.group(1) == a[0]:
                    s["addr_fold"] += 1
    return s


def main():
    path = sys.argv[1]
    args = sys.argv[2:]
    out_json = args[args.index("--json") + 1] if "--json" in args else None
    top = int(args[args.index("--funcs") + 1]) if "--funcs" in args else 0
    only = args[args.index("--only") + 1] if "--only" in args else None
    funcs = disasm(path)
    per = {}
    total = defaultdict(int)
    for name, insts in funcs:
        if only and not name.lstrip("_").startswith(only):
            continue
        st = stats(insts)
        per[name] = st
        for k, v in st.items():
            total[k] += v
    total["functions"] = len(per)
    print(" ".join(f"{k}={total[k]}" for k in ["functions"] + FIELDS))
    if top:
        for name, st in sorted(per.items(), key=lambda kv: -kv[1]["insts"])[:top]:
            print(f"  {name[:60]:60} " + " ".join(f"{k}={st[k]}" for k in FIELDS))
    if out_json:
        with open(out_json, "w") as f:
            json.dump({"binary": path, "total": total, "functions": per}, f, indent=1, sort_keys=True)


if __name__ == "__main__":
    main()
