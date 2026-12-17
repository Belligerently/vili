#!/usr/bin/env python3
"""Sanitized copies of the recorded evidence (M5.5 hardening, R-75).

The results under `m*/results/` and `m0/env/env.json` record the machine they were
measured on: the repository's absolute path (and so the home directory), session scratch
directories, and the battery's IOKit id. The originals are evidence and are never changed.
This script writes a copy of every such file, tracked or untracked (ignored files are
skipped), with those strings replaced by placeholders, into an output directory outside
the tracked tree, plus a manifest of the SHA-256 of each original and its copy:

    release/sanitize_evidence.py [OUT]        (default: work/sanitized-evidence)

Replacements, longest first:
    <repository root>          -> <repo>
    the home directory         -> <home>
    /private/tmp/<path>        -> <tmp>       (session scratch files)
    /var/folders/../T/         -> <tmp>/
    'InternalBattery-0 (id=N)' -> 'InternalBattery-0 (id=<id>)'

Whether the sanitized copies replace the originals before the repository is made
public (which would also need the Git history rewritten for committed evidence) is the
owner's decision; this script changes nothing in the repository.
Standard library only; run with `python3 -I`.
"""

import hashlib
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HOME = os.path.expanduser("~")


def evidence_files():
    """Tracked and untracked (not ignored) files under m*/results/, and m0/env/env.json."""
    out = subprocess.run(
        ["git", "-C", ROOT, "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        check=True,
        capture_output=True,
    ).stdout
    files = sorted({f for f in out.decode("utf-8", "surrogateescape").split("\0") if f})
    pat = re.compile(r"^m[0-9.]+/results/")
    return [f for f in files if pat.match(f) or f == "m0/env/env.json"]


def sanitize(text):
    text = text.replace(ROOT, "<repo>")
    if HOME and HOME != "/":
        text = text.replace(HOME, "<home>")
    text = re.sub(r"/private/tmp/[^\s\"']*", "<tmp>", text)
    text = re.sub(r"/var/folders/[^\s\"']*?/T/", "<tmp>/", text)
    text = re.sub(r"InternalBattery-0 \(id=\d+\)", "InternalBattery-0 (id=<id>)", text)
    return text


def sha(data):
    return hashlib.sha256(data).hexdigest()


def main():
    out_dir = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "work", "sanitized-evidence"))
    inside_repo = out_dir == ROOT or out_dir.startswith(ROOT + os.sep)
    if inside_repo and not out_dir.startswith(os.path.join(ROOT, "work") + os.sep):
        sys.exit("sanitize_evidence: the output must be outside the tracked tree (under work/ or elsewhere)")
    manifest = []
    changed = 0
    for rel in evidence_files():
        src = os.path.join(ROOT, rel)
        if not os.path.isfile(src):
            continue
        with open(src, "rb") as f:
            data = f.read()
        try:
            text = data.decode("utf-8")
        except UnicodeDecodeError:
            new = data  # binary: copied as is, flagged below if it names the home directory
        else:
            new = sanitize(text).encode("utf-8")
        dst = os.path.join(out_dir, rel)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        with open(dst, "wb") as f:
            f.write(new)
        if new != data:
            changed += 1
        manifest.append({"path": rel, "original_sha256": sha(data), "sanitized_sha256": sha(new), "changed": new != data})
    leftover = [m["path"] for m in manifest if HOME.encode() in open(os.path.join(out_dir, m["path"]), "rb").read()]
    with open(os.path.join(out_dir, "MANIFEST.json"), "w") as f:
        json.dump({"files": manifest, "changed": changed, "still_naming_home": leftover}, f, indent=1)
    print(f"sanitize_evidence: {len(manifest)} evidence files copied to {out_dir}, {changed} changed")
    if leftover:
        print(f"sanitize_evidence: {len(leftover)} copies still name the home directory (binary files?): {leftover[:5]}")
        sys.exit(1)


if __name__ == "__main__":
    main()
