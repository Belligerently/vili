#!/usr/bin/env python3
"""Markdown tables of a realworld.sh run (M5.5 step 6): per project and category, the totals,
and the first unsupported feature by frequency.
usage: python3 -I m5.5/scripts/realworld_tables.py RUN.tsv"""
import collections
import re
import sys

rows = [l.rstrip('\n').split('\t') for l in open(sys.argv[1])][1:]


def project(t):
    p = t.split('/')
    if p[1] == 'corpus':
        return p[2]
    if p[2] == 'examples':
        return 'Odin examples'
    if p[3] == 'issues':
        return 'Odin tests/issues'
    if p[3] == 'core':
        return 'Odin tests/core'
    return 'Odin tests/' + p[3]


agree = ['same', 'compiles', 'checks', 'tests-same']
wrong = ['differs', 'tests-differ', 'vili-ice', 'vili-link', 'vili-rejects', 'vili-accepts']
other = ['vili-unsupported', 'vili-option', 'timeout-both', 'n/a']
cats = agree + wrong + other
tab = collections.OrderedDict()
for r in rows:
    tab.setdefault(project(r[0]), collections.Counter())[r[2]] += 1
used = [c for c in cats if any(t[c] for t in tab.values())]
print('| Project | Targets | ' + ' | '.join(used) + ' |')
print('|---|---:|' + '---:|' * len(used))
tot = collections.Counter()
for p, c in tab.items():
    tot.update(c)
    print('| %s | %d | %s |' % (p, sum(c.values()), ' | '.join(str(c[x]) for x in used)))
print('| **total** | **%d** | %s |' % (len(rows), ' | '.join('**%d**' % tot[x] for x in used)))
print()
feat = collections.Counter()
for r in rows:
    if r[2] == 'vili-unsupported':
        m = re.search(r'\[unsupported\] (.*)', r[3])
        feat[(m.group(1) if m else r[3])[:110]] += 1
print('| First unsupported feature | Targets |')
print('|---|---:|')
for f, n in feat.most_common():
    print('| %s | %d |' % (f.replace('|', '\\|'), n))
