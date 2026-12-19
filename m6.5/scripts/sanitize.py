#!/usr/bin/env python3
"""Replace the repository path with `<repo>` and the home directory with `~` in result
files (hyperfine JSON keeps full command lines; logs keep paths). Standard library only.

    python3 -I m6.5/scripts/sanitize.py FILE_OR_DIR...
"""
import os
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
HOME = os.path.expanduser("~")


def fix(p):
    try:
        s = open(p, encoding="utf-8").read()
    except UnicodeDecodeError:
        return
    t = s.replace(ROOT, "<repo>").replace(HOME, "~")
    if t != s:
        open(p, "w", encoding="utf-8").write(t)
        print("sanitized", os.path.relpath(p, ROOT))


for a in sys.argv[1:]:
    if os.path.isdir(a):
        for d, _, fs in os.walk(a):
            for f in fs:
                fix(os.path.join(d, f))
    else:
        fix(a)
