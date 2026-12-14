#!/usr/bin/env python3
"""Increment the integer in the first '+ N)  // EDIT_E3' marker (a never-seen-before edit)."""
import re
import sys

path = sys.argv[1]
with open(path) as f:
    s = f.read()
s2, n = re.subn(r"\+ (\d+)\)  // EDIT_E3", lambda m: f"+ {int(m.group(1)) + 1})  // EDIT_E3", s, count=1)
if n != 1:
    sys.exit(f"bump: marker not found in {path}")
with open(path, "w") as f:
    f.write(s2)
