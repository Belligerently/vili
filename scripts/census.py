#!/usr/bin/env python3
"""Codebase census (M7.5): what the lines in this repository are.

Counts every file of a Git revision (or of the working tree) into one of a set of
mutually exclusive categories, and the original Rust compiler code into the components
the source tree actually has. Python standard library only; reads blobs with
`git cat-file`, so a revision is measured exactly, whatever the working tree holds.

Usage:
  scripts/census.py --rev v0.1.0-alpha.2 --json out.json      # a commit or tag
  scripts/census.py --worktree --json out.json                # tracked files as they are on disk
  scripts/census.py --untracked --json out.json               # untracked and ignored files
  scripts/census.py --rev HEAD --files files.csv              # also one row per file

Line kinds (docs/CODEBASE-CENSUS.md explains them):
  physical  every line of a text file (a final line without a newline counts);
  blank     only whitespace;
  comment   only comment text, for languages with comments (Rust, C, Odin, Python,
            shell, TOML, YAML); a line with code and a comment is code;
  code      the rest (source lines of code, SLOC). Prose and data formats (Markdown,
            JSON, CSV, logs) have no SLOC: their lines are counted as physical only.
"""

import argparse
import collections
import csv
import json
import os
import re
import subprocess
import sys

ROOT = subprocess.run(["git", "rev-parse", "--show-toplevel"], capture_output=True, text=True, check=True).stdout.strip()

# ---------------------------------------------------------------- languages and comments

LANG_BY_EXT = {
    ".rs": "Rust", ".odin": "Odin", ".c": "C", ".h": "C", ".py": "Python", ".sh": "Shell",
    ".toml": "TOML", ".yml": "YAML", ".yaml": "YAML", ".md": "Markdown", ".json": "JSON",
    ".csv": "CSV", ".tsv": "TSV", ".txt": "Text", ".log": "Log", ".s": "Assembly",
    ".html": "HTML", ".css": "CSS", ".js": "JavaScript", ".svg": "SVG", ".lock": "Lockfile",
    ".cbor": "Binary data", ".o": "Object file",
}
LANG_BY_NAME = {"LICENSE": "Text", "NOTICE": "Text", "EXPECT": "Text", "Cargo.lock": "Lockfile", ".gitignore": "Config", ".gitattributes": "Config"}
# Line-comment markers and block comments (open, close, nests).
COMMENTS = {
    "Rust": ("//", ("/*", "*/", True)),
    "Odin": ("//", ("/*", "*/", True)),
    "C": ("//", ("/*", "*/", False)),
    "JavaScript": ("//", ("/*", "*/", False)),
    "CSS": (None, ("/*", "*/", False)),
    "Python": ("#", None),
    "Shell": ("#", None),
    "TOML": ("#", None),
    "YAML": ("#", None),
    "Assembly": ("//", ("/*", "*/", False)),
}


def language(path):
    name = os.path.basename(path)
    if name in LANG_BY_NAME:
        return LANG_BY_NAME[name]
    ext = os.path.splitext(name)[1].lower()
    if ext in LANG_BY_EXT:
        return LANG_BY_EXT[ext]
    if not ext:
        return "No extension"
    return ext[1:]


def line_kinds(text, lang):
    """(physical, blank, comment, code, lines) for a text; `lines` lists each line's kind."""
    lines = text.split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    spec = COMMENTS.get(lang)
    kinds = []
    depth = 0
    for raw in lines:
        s = raw.strip()
        if spec is None:
            kinds.append("blank" if not s else "text")
            continue
        line_mark, block = spec
        if not s and depth == 0:
            kinds.append("blank")
            continue
        # Scan the line: does it hold anything outside comments?
        code = False
        i = 0
        while i < len(s):
            if depth > 0:
                close = s.find(block[1], i)
                opn = s.find(block[0], i) if block[2] else -1
                if opn != -1 and (close == -1 or opn < close):
                    depth += 1
                    i = opn + len(block[0])
                    continue
                if close == -1:
                    i = len(s)
                    break
                depth -= 1
                i = close + len(block[1])
                continue
            rest = s[i:]
            if line_mark and rest.startswith(line_mark):
                break
            if block and rest.startswith(block[0]):
                depth = 1
                i += len(block[0])
                continue
            if rest[0].isspace():
                i += 1
                continue
            # Code: skip to the next possible comment start (string contents are not
            # parsed; a comment marker inside a string still makes the line code).
            code = True
            nxt = [p for p in ((s.find(line_mark, i) if line_mark else -1), (s.find(block[0], i) if block else -1)) if p != -1]
            if not nxt:
                break
            i = min(nxt)
            if line_mark and s.startswith(line_mark, i):
                break
        kinds.append("code" if code else ("blank" if not s else "comment"))
    c = collections.Counter(kinds)
    if spec is None:
        return len(lines), c["blank"], 0, 0, kinds
    return len(lines), c["blank"], c["comment"], c["code"], kinds


def rust_test_lines(text, kinds):
    """Indices of lines inside `#[cfg(test)]` items (unit-test modules in source files)."""
    lines = text.split("\n")
    out = set()
    i = 0
    while i < len(lines):
        if lines[i].strip().startswith("#[cfg(test)]"):
            start = i
            depth = 0
            opened = False
            j = i
            while j < len(lines):
                for ch in re.sub(r'"(\\.|[^"\\])*"|//.*', "", lines[j]):
                    if ch == "{":
                        depth += 1
                        opened = True
                    elif ch == "}":
                        depth -= 1
                if opened and depth <= 0:
                    break
                if not opened and j > i and lines[j].rstrip().endswith(";"):
                    break  # `#[cfg(test)] use ...;`
                j += 1
            out.update(range(start, min(j, len(kinds) - 1) + 1))
            i = j + 1
        else:
            i += 1
    return out

# ---------------------------------------------------------------- categories

# Ordered rules: the first match wins, so every file is in exactly one category.
# Under `m*/results/`, by the first directory (or file name): measurement output first,
# then verification output (test-suite runs, fuzzing, surveys, project checks). The
# `m2-reproduction`, `m2-suite` and `m3b-suite` directories are re-runs of benchmark suites.
BENCH_DIRS = ("raw", "bench", "bench-hardening", "m4-bench", "m5-bench", "m3b-bench", "m3b-timed", "frontend", "frontend-counts",
              "m3a-counts", "codestats", "phases", "attribution", "codegen-time", "m2-reproduction", "m2-suite", "m3b-suite")
BENCH_FILES = ("bench.log", "summary.json", "summary.csv", "run.log", "retry.log", "tables.md", "codestats.md", "m3a-timed.log",
               "m3a-timed-comparison.md", "m3b-timed.log", "m3b-frames.json", "m3b-frames.md")


def category(path):
    p = path
    top = p.split("/")[0]
    if top == "third_party":
        return "Upstream Odin and third-party projects (not tracked)"
    if top == "target":
        return "Build output (not tracked)"
    if top == "work":
        return "Local scratch files (not tracked)"
    if p.startswith("crates/") and "/src/" in p and p.endswith(".rs"):
        return "Rust compiler source"  # split further into components and in-file tests
    if p.startswith("crates/") and "/tests/" in p:
        return "Rust integration tests"
    if p.startswith("tests/"):
        if p.endswith((".o",)):
            return "Build output (not tracked)"
        return "Odin regression programs and C ABI fixtures"
    if p.startswith(".github/"):
        return "CI workflows"
    if p.startswith("release/") or p.startswith("docs/release/"):
        return "Release and packaging" if p.startswith("release/") else "Release notes"
    if p.startswith("scripts/"):
        return "Verification and developer scripts"
    if re.match(r"m[0-9.]+/", p):
        rest = p.split("/", 1)[1]
        sub = rest.split("/")[0]
        if sub == "results":
            r = rest[len("results/"):]
            first = r.split("/")[0]
            if ("/" in r and first in BENCH_DIRS) or ("/" not in r and first in BENCH_FILES):
                return "Raw benchmark results"
            return "Raw verification logs"
        if sub == "report":
            return "Milestone research reports"
        if sub in ("scripts", "bench", "tools") or rest.endswith(".sh"):
            return "Benchmark and measurement scripts"
        if sub in ("workloads", "programs"):
            return "Benchmark workloads"
        if sub == "env":
            return "Raw benchmark results"
        if rest.endswith(".md"):
            return "Milestone briefs and READMEs"
        return "Other experimental evidence"  # probes, upstream reproducers, file lists
    if p.startswith("docs/"):
        return "Architecture and development documentation"
    if "/" not in p and p.endswith(".md"):
        return "Project documentation (README, RESEARCH, ...)"
    if p in ("LICENSE", "NOTICE"):
        return "Licence and notices"
    if p.endswith((".toml", ".lock")) or os.path.basename(p) in (".gitignore", ".gitattributes"):
        return "Configuration and manifests"
    return "Other files"

# Components of the original Rust code, by file (the boundaries the source tree has).
PRODUCTION_COMPONENTS = [
    (r"crates/vili/src/lexer\.rs", "Lexer"),
    (r"crates/vili/src/parser\.rs", "Parser"),
    (r"crates/vili/src/ast\.rs", "Syntax tree"),
    (r"crates/vili/src/(source|intern)\.rs", "Source files, positions and interning"),
    (r"crates/vili/src/loader\.rs", "Package loading and build tags"),
    (r"crates/vili/src/(bignum|floatbits)\.rs|crates/vili/src/check/(consteval|constagg)\.rs", "Compile-time evaluation (constants)"),
    (r"crates/vili/src/check/(poly|poly_record)\.rs", "Polymorphism (procedures and records)"),
    (r"crates/vili/src/check/(intrinsics|builtins)\.rs", "Built-in procedures and intrinsics (checking)"),
    (r"crates/vili/src/check/typeinfo\.rs|crates/vili/src/lower/typeinfo\.rs", "Runtime type information"),
    (r"crates/vili/src/check/", "Semantic checker (other)"),
    (r"crates/vili/src/types/", "Type system and layout"),
    (r"crates/vili/src/abi\.rs", "C and Odin calling conventions (ABI)"),
    (r"crates/vili/src/lower", "Frontend lowering to OIR"),
    (r"crates/vili/src/(main|lib|semantics|sys)\.rs", "Command line, build driver and system interface"),
    (r"crates/oir/src/lib\.rs", "OIR representation and builder"),
    (r"crates/oir/src/print\.rs", "OIR printer"),
    (r"crates/oir/src/verify\.rs", "OIR verifier"),
    (r"crates/oir/src/opt\.rs", "OIR optimizer"),
    (r"crates/codegen_native/src/func\.rs", "Native AArch64 code generation (instruction selection and register allocation, one pass)"),
    (r"crates/codegen_native/src/enc\.rs", "Native AArch64 instruction encoding"),
    (r"crates/codegen_native/src/macho\.rs", "Mach-O object writing"),
    (r"crates/codegen_native/src/lib\.rs", "Native backend driver"),
]
DEVELOPMENT_COMPONENTS = [
    (r"crates/oir/src/interp\.rs|crates/vili/src/host\.rs", "OIR interpreter (development reference)"),
    (r"crates/codegen_cranelift/", "Cranelift backend (optional, development)"),
    (r"crates/difftest/src/(abigen|layoutgen|m7gen|oirgen|progen|semgen|encval|fuzz|covfuzz)\.rs", "Differential testing: program generators and fuzzers"),
    (r"crates/difftest/src/(bench|frontbench)\.rs", "Differential testing: benchmark drivers"),
    (r"crates/difftest/src/", "Differential testing: harness"),
]


def component(path):
    for pat, name in PRODUCTION_COMPONENTS:
        if re.match(pat, path):
            return "production", name
    for pat, name in DEVELOPMENT_COMPONENTS:
        if re.match(pat, path):
            return "development", name
    sys.exit(f"census.py: no component for {path}: add it to PRODUCTION_COMPONENTS or DEVELOPMENT_COMPONENTS")

# ---------------------------------------------------------------- sources of files


def git(*args, input=None):
    return subprocess.run(["git", "-C", ROOT, *args], capture_output=True, input=input, check=True).stdout


def files_at(rev):
    """(path, kind, bytes) for every entry of `rev`; kind is blob, symlink or submodule."""
    out = git("ls-tree", "-r", "-z", "--long", "--full-tree", rev)
    entries = []
    for rec in out.split(b"\0"):
        if not rec:
            continue
        meta, path = rec.split(b"\t", 1)
        mode, typ, sha, size = meta.split()
        path = path.decode("utf-8", "surrogateescape")
        if typ == b"commit":
            entries.append((path, "submodule", sha.decode(), 0))
        elif mode == b"120000":
            entries.append((path, "symlink", sha.decode(), int(size)))
        else:
            entries.append((path, "blob", sha.decode(), int(size)))
    return entries


def read_blobs(shas):
    """Contents of blobs, read through one `git cat-file --batch` process."""
    proc = subprocess.Popen(["git", "-C", ROOT, "cat-file", "--batch"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    for sha in shas:
        proc.stdin.write(sha.encode() + b"\n")
        proc.stdin.flush()
        header = proc.stdout.readline().split()
        size = int(header[2])
        data = proc.stdout.read(size)
        proc.stdout.read(1)
        yield data
    proc.stdin.close()
    proc.wait()


def is_binary(data):
    if b"\0" in data[:8192]:
        return True
    try:
        data.decode("utf-8")
        return False
    except UnicodeDecodeError:
        return True

# ---------------------------------------------------------------- counting


def new_bucket():
    return {"files": 0, "bytes": 0, "physical": 0, "blank": 0, "comment": 0, "code": 0, "binary_files": 0}


def add(b, files, nbytes, phys, blank, comment, code, binary):
    b["files"] += files
    b["bytes"] += nbytes
    b["physical"] += phys
    b["blank"] += blank
    b["comment"] += comment
    b["code"] += code
    b["binary_files"] += binary


def census(items, read_lines=True):
    """items: iterable of (path, kind, data or None, nbytes)."""
    cats = collections.defaultdict(new_bucket)
    comps = collections.defaultdict(new_bucket)
    langs = collections.defaultdict(new_bucket)
    dirs = collections.defaultdict(new_bucket)
    total = new_bucket()
    rows = []
    for path, kind, data, nbytes in items:
        cat = category(path)
        lang = language(path)
        d = "/".join(path.split("/")[:2]) if path.count("/") >= 2 else (path.split("/")[0] if "/" in path else "(top level)")
        if kind != "blob" or data is None or is_binary(data) or not read_lines:
            label = {"symlink": "Symbolic link", "submodule": "Submodule"}.get(kind, lang)
            add(cats[cat], 1, nbytes, 0, 0, 0, 0, 1)
            add(langs[label], 1, nbytes, 0, 0, 0, 0, 1)
            add(total, 1, nbytes, 0, 0, 0, 0, 1)
            add(dirs[d], 1, nbytes, 0, 0, 0, 0, 1)
            rows.append((path, cat, label, nbytes, 0, 0, 0, 0, True))
            continue
        text = data.decode("utf-8")
        phys, blank, comment, code, kinds = line_kinds(text, lang)
        if cat == "Rust compiler source":
            tests = rust_test_lines(text, kinds)
            tc = collections.Counter(kinds[i] for i in tests if i < len(kinds))
            t_phys = sum(tc.values())
            # The unit-test modules of source files are counted with the tests.
            add(cats["Rust unit tests (in source files)"], 0, 0, t_phys, tc["blank"], tc["comment"], tc["code"], 0)
            add(cats[cat], 1, nbytes, phys - t_phys, blank - tc["blank"], comment - tc["comment"], code - tc["code"], 0)
            role, name = component(path)
            add(comps[(role, name)], 1, nbytes, phys - t_phys, blank - tc["blank"], comment - tc["comment"], code - tc["code"], 0)
        else:
            add(cats[cat], 1, nbytes, phys, blank, comment, code, 0)
        add(langs[lang], 1, nbytes, phys, blank, comment, code, 0)
        add(total, 1, nbytes, phys, blank, comment, code, 0)
        add(dirs[d], 1, nbytes, phys, blank, comment, code, 0)
        rows.append((path, cat, lang, nbytes, phys, blank, comment, code, False))
    return {"total": total, "categories": dict(cats), "components": {f"{r}: {n}": v for (r, n), v in comps.items()}, "languages": dict(langs), "directories": dict(dirs)}, rows


def items_at(rev):
    entries = files_at(rev)
    blobs = [e for e in entries if e[1] == "blob"]
    contents = dict(zip((e[0] for e in blobs), read_blobs([e[2] for e in blobs])))
    for path, kind, _sha, size in entries:
        yield path, kind, contents.get(path), size


def items_worktree():
    out = git("ls-files", "-z", "--cached")
    for p in out.split(b"\0"):
        if not p:
            continue
        path = p.decode("utf-8", "surrogateescape")
        full = os.path.join(ROOT, path)
        if os.path.islink(full):
            yield path, "symlink", None, len(os.readlink(full))
        elif os.path.isfile(full):
            with open(full, "rb") as f:
                data = f.read()
            yield path, "blob", data, len(data)


def items_untracked(line_limit_dirs=("target",)):
    """Untracked and ignored files: lines are counted except under build output."""
    out = git("ls-files", "-z", "--others")
    paths = []
    for p in out.split(b"\0"):
        if not p:
            continue
        path = p.decode("utf-8", "surrogateescape").rstrip("/")
        full = os.path.join(ROOT, path)
        if os.path.isdir(full) and not os.path.islink(full):
            # A nested Git checkout (`third_party/odin`, the corpus projects), which Git
            # lists as one entry: its files, without its `.git` directory.
            for d, subdirs, files in os.walk(full):
                subdirs[:] = sorted(x for x in subdirs if x != ".git")
                paths.extend(os.path.relpath(os.path.join(d, f), ROOT) for f in sorted(files))
        else:
            paths.append(path)
    for path in paths:
        full = os.path.join(ROOT, path)
        if os.path.islink(full) or not os.path.isfile(full):
            continue
        size = os.path.getsize(full)
        if path.split("/")[0] in line_limit_dirs or size > 64 << 20:
            yield path, "blob", None, size
            continue
        with open(full, "rb") as f:
            yield path, "blob", f.read(), size


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    g = ap.add_mutually_exclusive_group(required=True)
    g.add_argument("--rev")
    g.add_argument("--worktree", action="store_true")
    g.add_argument("--untracked", action="store_true")
    ap.add_argument("--json")
    ap.add_argument("--files")
    a = ap.parse_args()
    if a.rev:
        commit = git("rev-parse", a.rev + "^{commit}").decode().strip()
        result, rows = census(items_at(commit))
        scope = {"kind": "revision", "rev": a.rev, "commit": commit}
    elif a.worktree:
        head = git("rev-parse", "HEAD").decode().strip()
        dirty = bool(git("status", "--porcelain", "--untracked-files=no").strip())
        result, rows = census(items_worktree())
        scope = {"kind": "working tree (tracked files)", "head": head, "modified_tracked_files": dirty}
    else:
        head = git("rev-parse", "HEAD").decode().strip()
        result, rows = census(items_untracked())
        scope = {"kind": "untracked and ignored files", "head": head, "note": "lines are not counted under target/ (build output) or for files over 64 MiB"}
    result["scope"] = scope
    # Reconciliation: categories and languages each sum to the total.
    for key in ("files", "physical", "bytes"):
        cs = sum(v[key] for k, v in result["categories"].items())
        ls = sum(v[key] for v in result["languages"].values())
        assert ls == result["total"][key], (key, ls, result["total"][key])
        assert cs == result["total"][key], (key, cs, result["total"][key])
    if a.json:
        with open(a.json, "w") as f:
            json.dump(result, f, indent=1, sort_keys=True)
    if a.files:
        with open(a.files, "w", newline="") as f:
            w = csv.writer(f)
            w.writerow(["path", "category", "language", "bytes", "physical", "blank", "comment", "code", "binary"])
            w.writerows(rows)
    t = result["total"]
    print(f"{scope}\n{t['files']} files, {t['physical']:,} physical lines, {t['code']:,} code lines, {t['bytes']:,} bytes")
    for k, v in sorted(result["categories"].items(), key=lambda kv: -kv[1]["physical"]):
        share = 100 * v["physical"] / t["physical"] if t["physical"] else 0
        print(f"  {k:58s} {v['files']:6d} files {v['physical']:10,d} lines ({share:5.1f}%) {v['code']:9,d} code")


if __name__ == "__main__":
    main()
