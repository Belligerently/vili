#!/usr/bin/env python3
"""Per-target comparison of two realworld.sh runs (M7.5 step 4): category totals of each run,
and every target whose category changed, grouped by (before -> after).

Targets are matched by (target, mode, occurrence): a target listed twice with different flags
(test_issue_split_globals with and without -debug) is compared position by position.

usage: python3 -I m7.5/scripts/realworld_compare.py BEFORE.tsv AFTER.tsv [LABEL_BEFORE LABEL_AFTER]"""
import collections
import sys


def load(path):
    rows = [l.rstrip('\n').split('\t') for l in open(path)][1:]
    seen = collections.Counter()
    out = collections.OrderedDict()
    for r in rows:
        key = (r[0], r[1])
        seen[key] += 1
        out[(r[0], r[1], seen[key])] = (r[2], r[3] if len(r) > 3 else '')
    return out


before, after = load(sys.argv[1]), load(sys.argv[2])
lb, la = (sys.argv[3], sys.argv[4]) if len(sys.argv) > 4 else ('before', 'after')
agree = ['same', 'compiles', 'checks', 'tests-same']
wrong = ['differs', 'tests-differ', 'vili-ice', 'vili-link', 'vili-rejects', 'vili-accepts']
other = ['vili-unsupported', 'vili-option', 'vili-timeout', 'timeout-both', 'n/a']
order = agree + wrong + other

cb = collections.Counter(c for c, _ in before.values())
ca = collections.Counter(c for c, _ in after.values())
cats = [c for c in order if cb[c] or ca[c]] + sorted((set(cb) | set(ca)) - set(order))
print('| Category | %s | %s | Change |' % (lb, la))
print('|---|---:|---:|---:|')
for c in cats:
    print('| %s | %d | %d | %+d |' % (c, cb[c], ca[c], ca[c] - cb[c]))
print('| **targets** | **%d** | **%d** | |' % (len(before), len(after)))
print()
print('Agreeing with official (%s): %s %d, %s %d.' % (', '.join(agree), lb, sum(cb[c] for c in agree), la, sum(ca[c] for c in agree)))
print()

missing = [k for k in before if k not in after]
added = [k for k in after if k not in before]
if missing or added:
    print('Targets only in %s: %d; only in %s: %d.' % (lb, len(missing), la, len(added)))
    print()

groups = collections.OrderedDict()
for k, (c, d) in after.items():
    if k in before and before[k][0] != c:
        groups.setdefault((before[k][0], c), []).append((k, before[k][1], d))
print('## Targets whose category changed (%d)' % sum(len(v) for v in groups.values()))
print()
for (b, a), items in sorted(groups.items(), key=lambda kv: (order.index(kv[0][1]) if kv[0][1] in order else 99, kv[0][0])):
    print('### %s -> %s (%d)' % (b, a, len(items)))
    print()
    for (t, m, n), db, da in items:
        suffix = ' (#%d)' % n if n > 1 else ''
        print('- `%s` %s%s: %s' % (t, m, suffix, (da or db)[:220].replace('|', '\\|')))
    print()
