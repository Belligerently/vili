#!/usr/bin/env python3
"""M5.5 step 6: the tests/issues invocations of upstream's tests/issues/run.sh, as
realworld.sh targets (TARGET<TAB>MODE<TAB>FLAGS), one per distinct command.

upstream's $COMMON options (-vet, -strict-style, -show-timings, ...) are left out: they do
not change whether a target is accepted. -out: and -o: are left out: realworld.sh builds
with -o:none and its own output paths. -file is added by realworld.sh for file targets.
usage: issues_targets.py RUN_SH > targets.tsv"""
import re
import sys

run_sh = open(sys.argv[1]).read()
# Bash arrays (`NAME=(...)`) used as "${NAME[@]}": their shell text is substituted, so
# realworld.sh's own word splitting sees the same arguments.
for name, body in re.findall(r'^(\w+)=\((.*)\)$', run_sh, re.M):
    run_sh = run_sh.replace('"${%s[@]}"' % name, body)
cmd = re.compile(r'\$ODIN(?:_FULL)? (test|run|build|check) \.\./(\S+)([^\n|)>;&]*)')
# Variables of run.sh's loops and locals that its commands use, with their values there:
# every combination becomes a target. `$QDIR` only names an -out: path (dropped below);
# `$ROOT_OUT` is `odin root`, the Odin tree.
LOOPS = {'target': ['wasi_wasm32', 'wasi_wasm64p32'], 'microarch': ['generic', 'mvp'], 'simd': ['', 'simd128']}
CONSTS = {'ROOT_OUT': '@ROOT@/third_party/odin'}


def expand(text):
    """Every expansion of the loop variables in `text` (bash `$v`, `${v}`, `${v:+X}`)."""
    names = [v for v in LOOPS if re.search(r'\$\{?%s\b' % v, text)]
    if not names:
        return [text]
    v, out = names[0], []
    for val in LOOPS[v]:
        t = re.sub(r'\$\{%s:\+([^}]*)\}' % v, lambda m: m.group(1) if val else '', text)
        t = re.sub(r'\$\{?%s\}?' % v, val, t)
        out += expand(t)
    return out


seen = set()
for m in cmd.finditer(run_sh):
    mode, target, rest = m.group(1), m.group(2), m.group(3)
    for k, v in CONSTS.items():
        rest = rest.replace('$' + k, v)
    for rest in expand(rest):
        flags = []
        for f in re.findall(r"'[^']*'|\"[^\"]*\"|\S+", rest):
            if f in ('$COMMON', '$COMMON_CHECK', '-file') or f.lstrip('"\'').startswith(('-out:', '-o:', '2')):
                continue
            flags.append(f.replace('../', '@ROOT@/third_party/odin/tests/issues/'))
        key = (target.rstrip('/'), mode, ' '.join(flags))
        if key in seen:
            continue
        seen.add(key)
        print('third_party/odin/tests/issues/%s\t%s\t%s' % key)
