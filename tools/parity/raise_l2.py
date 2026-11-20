"""python3 tools/parity/raise_l2.py harness:results.txt [harness:results.txt ...]
Promote L1 rows to L2 when every scenario whose docstring head names the row is `ok` in the given result files
(`  name: ok[, N known open]`). Rows named by no scenario or by a failing scenario are left alone."""
import re, sys, datetime
res = {}   # (harness, scenario) -> ok?
names = {} # row -> list of (harness, scenario)
for a in sys.argv[1:]:
    h, f = a.split(':')
    src = open(f'tools/parity/harnesses/{h}.py').read()
    for sc, doc in re.findall(r'def (\w+)\(S\):\s*"""(.*?)"""', src, re.S):
        head = doc.split(':')[0].split('. ')[0]
        for pre, rest in re.findall(r'([A-Z]{3,6})-(\d+[a-z]?(?:[/,]\s*\d*[a-z]*)*)', head):
            for part in re.split(r'[/,\s]+', rest):
                if part: names.setdefault(f'{pre}-{part}', []).append((h, sc))
    for l in open(f):
        m = re.match(r'  (\w+): (.*)$', l.rstrip())
        if m and ('mismatch' in m.group(2) or m.group(2).startswith('ok')):
            res[(h, m.group(1))] = m.group(2).startswith('ok')
p = 'docs/parity/AREA_CATALOG.md'
cat = open(p).read().split('\n')
n = 0
for i, l in enumerate(cat):
    c = [x.strip() for x in l.split('|')]
    if len(c) > 5 and c[4] == 'L1' and c[3] != 'Group' and c[1] in names:
        scs = names[c[1]]
        if all(res.get(s) for s in scs):
            sl = ', '.join(f'`{h}` `{s}`' for h, s in scs)
            c[5] = 'L2 ' + sl + ': full trace identical on both servers apart from documented known differences (' + datetime.date.today().isoformat() + '). Previous: ' + c[5]
            cat[i] = '| ' + c[1] + ' | ' + c[2] + ' | Partial | L2 | ' + c[5] + ' |'
            n += 1
open(p, 'w').write('\n'.join(cat))
print('promoted', n)
