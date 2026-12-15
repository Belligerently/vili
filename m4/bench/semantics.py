#!/usr/bin/env python3
"""M4: compare Vili's name resolution with the official compiler's `-export-semantics`.

Run from the project root with the system python3 in isolated mode:
    python3 -I m4/bench/semantics.py LABEL [FILTER]

For every valid program of the corpus (tests/odin/run, tests/odin/runtime and the package
directories of tests/odin/package, except reject_*):
  * official: `odin check ... -export-semantics:json`, which lists every identifier
    occurrence (uses and definitions) of the program's own files with the entity it
    denotes (name, kind, declaring file and offset, type);
  * Vili: `vili check --export-uses` (crates/vili/src/semantics.rs), the same records from
    Vili's checker tables;
and compares them occurrence by occurrence, keyed by (file, byte offset):
  * resolution: same name, same kind, same declaration (file and offset; built-ins and
    imports, which upstream exports without a position, by name);
  * type: the entity's type string (Vili's spelling against upstream's `type_to_string`);
  * coverage: occurrences only one side exports, by kind.
Declaration paths under `base/` are compared from `base/` on (the official binary and Vili
read the same pinned runtime from two copies of the tree).

Writes m4/results/semantics/LABEL/{summary.json,mismatches.txt}.
"""
import collections
import json
import os
import re
import subprocess
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
VILI = os.environ.get("VILI_BIN") or os.path.join(ROOT, "target", "release", "vili")
ODIN = os.path.join(ROOT, "third_party", "odin-release", "odin-macos-arm64-nightly+2026-12-01", "odin")
ARGS = [a for a in sys.argv[1:] if not a.startswith("--")]
if not ARGS:
    sys.exit(__doc__)
LABEL = ARGS[0]
FILTER = ARGS[1] if len(ARGS) > 1 else ""
OUT = os.path.join(ROOT, "m4", "results", "semantics", LABEL)
TMP = os.path.join(ROOT, "work", "semantics")


def norm(path):
    if path is None:
        return None
    i = path.rfind("/base/")
    if i >= 0:
        return path[i + 1:]
    return os.path.realpath(path)


def spelling(t):
    """Type strings with the documented spelling differences removed (both sides):
    upstream writes the C convention "cdecl" and a space before the parameter list, writes
    a C variadic parameter `#c_vararg ..any` (Vili `..`), an Odin variadic `..T` (Vili `[]T`,
    its type inside the procedure), `#align 16` (Vili `#align(16)`) and omits enum values."""
    if t is None:
        return None
    t = t.replace('"cdecl"', '"c"').replace("#c_vararg ..any", "..")
    t = re.sub(r'(proc(?: "[a-z]+")?) \(', r"\1(", t)
    t = re.sub(r"\.\.(?=[\w^\[$])", "[]", t)
    t = re.sub(r" = -?\d+", "", t)
    t = re.sub(r"#align\((\d+)\)", r"#align \1", t)
    return t


def inputs():
    t = os.path.join(ROOT, "tests", "odin")
    out = []
    for cat, runtime in (("run", False), ("runtime", True)):
        for f in sorted(os.listdir(os.path.join(t, cat))):
            if f.endswith(".odin"):
                out.append((f"{cat}/{f}", os.path.join(t, cat, f), runtime))
    pk = os.path.join(t, "package")
    for d in sorted(os.listdir(pk)):
        p = os.path.join(pk, d)
        if os.path.isdir(p) and not d.startswith("reject_"):
            out.append((f"package/{d}", p, None))
    return [x for x in out if FILTER in x[0]]


def official(path):
    os.makedirs(TMP, exist_ok=True)
    dest = os.path.join(TMP, "official.json")
    if os.path.exists(dest):
        os.remove(dest)
    cmd = [ODIN, "check", path] + (["-file"] if path.endswith(".odin") else []) + ["-export-semantics:json", f"-export-semantics-file:{dest}", "-max-error-count:1000"]
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode != 0 or not os.path.exists(dest):
        return None, r.stderr.strip()[:300]
    d = json.load(open(dest))
    recs = {}
    for ex in d["exported"]:
        fpath = norm(d["files"][ex["file"]])
        for tag in ("uses", "definitions"):
            xs = ex.get(tag, [])
            for i in range(0, len(xs), 2):
                off, ei = xs[i], xs[i + 1]
                e = d["entities"][ei]
                decl = (norm(d["files"][e["file"]]), e["offset"]) if e["file"] >= 0 else (None, -1)
                ty = d["types"][e["type"]] if e.get("type", -1) >= 0 else None
                recs[(fpath, off)] = (tag, e["name"], e["kind"], decl, ty)
    return recs, None


def vili(path, runtime):
    dest = os.path.join(TMP, "vili.json")
    if os.path.exists(dest):
        os.remove(dest)
    tries = [runtime] if runtime is not None else [False, True]
    err = ""
    for rt in tries:
        cmd = [VILI, "check", path, "--export-uses", dest] + (["--runtime"] if rt else [])
        r = subprocess.run(cmd, capture_output=True, text=True)
        if r.returncode == 0:
            break
        err = r.stderr.strip()[:300]
    else:
        return None, err
    d = json.load(open(dest))
    recs = {}
    for tag in ("uses", "definitions"):
        for path_, off, name, kind, dpath, doff, ty in d[tag]:
            recs.setdefault((norm(path_), off), (tag, name, kind, (norm(dpath), doff), ty))
    return recs, None


def main():
    os.makedirs(OUT, exist_ok=True)
    totals = collections.Counter()
    only_official = collections.Counter()
    only_vili = collections.Counter()
    type_diffs = collections.Counter()
    type_example = {}
    cover_example = {}
    lines = []
    per_program = {}
    for name, path, runtime in inputs():
        o, oerr = official(path)
        if o is None:
            per_program[name] = {"skipped": f"official check failed: {oerr}"}
            continue
        v, verr = vili(path, runtime)
        if v is None:
            per_program[name] = {"skipped": f"vili check failed: {verr}"}
            totals["programs_vili_failed"] += 1
            continue
        c = collections.Counter()
        files = {k[0] for k in o}
        for key, (tag, oname, okind, odecl, oty) in o.items():
            if key not in v:
                c["only_official"] += 1
                only_official[okind] += 1
                cover_example.setdefault(("official", okind, tag), []).append(f"{name} +{key[1]} {oname}")
                continue
            _, vname, vkind, vdecl, vty = v[key]
            c["compared"] += 1
            located = odecl[0] is not None and okind not in ("Import",)
            same = oname == vname and okind == vkind and (not located or odecl == vdecl)
            if same:
                c["resolution_same"] += 1
            else:
                c["resolution_differs"] += 1
                lines.append(f"{name}: {key[0]}+{key[1]} {tag}: official {oname} {okind} {odecl} | vili {vname} {vkind} {vdecl}")
            if oty is not None and vty is not None:
                if oty == vty:
                    c["type_same"] += 1
                elif spelling(oty) == spelling(vty):
                    c["type_same_after_spelling"] += 1
                else:
                    c["type_differs"] += 1
                    type_diffs[(oty, vty)] += 1
                    type_example.setdefault((oty, vty), f"{name} +{key[1]} {oname} ({okind})")
        for key, (tag, vname, vkind, _, _) in v.items():
            if key[0] in files and key not in o:
                c["only_vili"] += 1
                only_vili[vkind] += 1
                cover_example.setdefault(("vili", vkind, tag), []).append(f"{name} +{key[1]} {vname}")
        per_program[name] = dict(c)
        totals.update(c)
        totals["programs"] += 1
    summary = {
        "totals": dict(totals),
        "only_official_by_kind": dict(only_official.most_common()),
        "only_vili_by_kind": dict(only_vili.most_common()),
        "type_differences": [{"official": a, "vili": b, "count": n, "example": type_example[(a, b)]} for (a, b), n in type_diffs.most_common()],
        "coverage_examples": {" ".join(k): v[:8] for k, v in sorted(cover_example.items())},
        "programs": per_program,
    }
    json.dump(summary, open(os.path.join(OUT, "summary.json"), "w"), indent=1)
    open(os.path.join(OUT, "mismatches.txt"), "w").write("\n".join(lines) + "\n")
    print(json.dumps({k: summary[k] for k in ("totals", "only_official_by_kind", "only_vili_by_kind")}, indent=1))
    for d in summary["type_differences"][:40]:
        print(f"type {d['count']:5}  official {d['official']!r}  vili {d['vili']!r}  e.g. {d['example']}")
    for l in lines[:25]:
        print(l)


main()
