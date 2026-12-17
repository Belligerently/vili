#!/usr/bin/env python3
"""Sanitized copies of the recorded evidence (M5.5 hardening, R-75).

The results under `m*/results/` and `m0/env/env.json` record the machine they were
measured on: the repository's absolute path (and so the home directory), session scratch
directories, and the battery's IOKit id. The originals are evidence and are never changed.
This script writes a copy of every such file, tracked or untracked (ignored files are
skipped), with those strings replaced by placeholders, into an output directory outside
the tracked tree, plus a manifest of the SHA-256 of each original and its copy:

    release/sanitize_evidence.py [OUT]        (default: work/sanitized-evidence)
    release/sanitize_evidence.py --in-place DIR
        Sanitizes the evidence files under DIR in place (used to prepare the public
        repository and, through `git filter-branch`, its history). DIR is walked directly,
        not through Git. The repository path to replace is $SANITIZE_ROOT if set (the
        original checkout's path, when DIR is a temporary copy), else this checkout's.

Replacements, longest first:
    <repository root>          -> <repo>
    the home directory         -> <home>
    /private/tmp/<path>        -> <tmp>       (session scratch files)
    /var/folders/../T/         -> <tmp>/
    'InternalBattery-0 (id=N)' -> 'InternalBattery-0 (id=<id>)'

Every changed file is checked: with the private strings removed from the original and the
placeholders removed from the result, the two must be identical, so no measurement or other
text can change. Copy mode changes nothing in the repository. The public repository was
prepared with --in-place on 2026-12-16; the unsanitized originals are kept privately.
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
    return [f for f in files if PATTERN.match(f) or f == "m0/env/env.json"]


ROOT_TO_REPLACE = os.environ.get("SANITIZE_ROOT") or ROOT
PATTERN = re.compile(r"^m[0-9.]+/results/")


def sanitize(text):
    text = text.replace(ROOT_TO_REPLACE, "<repo>")
    if ROOT != ROOT_TO_REPLACE:
        text = text.replace(ROOT, "<repo>")
    if HOME and HOME != "/":
        text = text.replace(HOME, "<home>")
    text = re.sub(r"/private/tmp/[^\s\"']*", "<tmp>", text)
    text = re.sub(r"/var/folders/[^\s\"']*?/T/", "<tmp>/", text)
    text = re.sub(r"InternalBattery-0 \(id=\d+\)", "InternalBattery-0 (id=<id>)", text)
    return text


def strip_private(text):
    """The original with every private string removed (same order as sanitize)."""
    text = text.replace(ROOT_TO_REPLACE, "")
    if ROOT != ROOT_TO_REPLACE:
        text = text.replace(ROOT, "")
    if HOME and HOME != "/":
        text = text.replace(HOME, "")
    text = re.sub(r"/private/tmp/[^\s\"']*", "", text)
    text = re.sub(r"/var/folders/[^\s\"']*?/T/", "/", text)
    return re.sub(r"InternalBattery-0 \(id=\d+\)", "InternalBattery-0 (id=)", text)


def strip_placeholders(text):
    """The sanitized text with every placeholder removed."""
    text = text.replace("<tmp>/", "/").replace("(id=<id>)", "(id=)")
    for p in ("<repo>", "<home>", "<tmp>"):
        text = text.replace(p, "")
    return text


def checked(rel, data):
    """The sanitized bytes of one file, after proving that only private strings changed."""
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        return data
    new = sanitize(text)
    if new != text and strip_private(text) != strip_placeholders(new):
        sys.exit(f"sanitize_evidence: {rel}: the change is not limited to private strings")
    return new.encode("utf-8")


def in_place(top):
    changed = 0
    for dirpath, dirnames, filenames in os.walk(top):
        dirnames[:] = [d for d in dirnames if d != ".git"]
        for name in filenames:
            path = os.path.join(dirpath, name)
            rel = os.path.relpath(path, top).replace(os.sep, "/")
            if not (PATTERN.match(rel) or rel == "m0/env/env.json") or os.path.islink(path):
                continue
            with open(path, "rb") as f:
                data = f.read()
            new = checked(rel, data)
            if new != data:
                with open(path, "wb") as f:
                    f.write(new)
                changed += 1
            if HOME.encode() in new or ROOT_TO_REPLACE.encode() in new:
                sys.exit(f"sanitize_evidence: {rel} still names the home directory")
    print(f"sanitize_evidence: {changed} evidence files sanitized in place under {top}", file=sys.stderr)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def main():
    if len(sys.argv) == 3 and sys.argv[1] == "--in-place":
        return in_place(os.path.abspath(sys.argv[2]))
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
        new = checked(rel, data)  # binary files are copied as is, flagged below if they name home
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
