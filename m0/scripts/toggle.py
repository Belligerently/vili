#!/usr/bin/env python3
"""Flip a source file between two text variants (used as hyperfine --prepare)."""
import sys

path, a, b = sys.argv[1], sys.argv[2], sys.argv[3]
with open(path) as f:
    s = f.read()
if a in s:
    s = s.replace(a, b, 1)
elif b in s:
    s = s.replace(b, a, 1)
else:
    sys.exit(f"toggle: neither variant found in {path}")
with open(path, "w") as f:
    f.write(s)
