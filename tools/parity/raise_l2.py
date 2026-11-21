"""python3 tools/parity/raise_l2.py harness:results.txt [harness:results.txt ...]
Promote L1 rows to L2 when every scenario whose docstring head names the row is `ok` in the given result files
(`  name: ok[, N known open]`). Rows named by no scenario or by a failing scenario are left alone.

Own-harness rows (l2_perf, l2_pers, l2_e2e, l2_save_region, l2_world, l2_stru, ...): `docs/parity/own_harness_rows.json`
maps `row -> [harness, optional regex]` (or a list of such pairs, all must pass). A row is only considered when every
harness it names was passed on the command line. Evidence per pair, from that harness's result file:
  * no regex: the harness summary line `[h] N cases, M mismatches` has M == 0;
  * regex, scenario-style result lines (`  case_name: ok ...` / `N mismatch(es)`): every line whose name matches the regex
    (re.search) is ok (a `no starts` / `no sampled starts` line is not ok) and at least one line matches;
  * regex, per-row summary text (`ROW: 9 same, 0 DIFF`, `ROW: PASS=4, KNOWN=1`, also inside `[h] per row: A: ..; B: ..`):
    the segment that follows the regex match up to the next `;` / line end has no `N DIFF` with N>0, no FAIL, no MISMATCH.
    A pair whose regex is the row id itself may be written `[harness]` only when the harness prints such per-row text:
    use `[harness, "ROW-ID"]` explicitly."""
import re, sys, json, os, datetime

res = {}     # (harness, scenario) -> ok?
names = {}   # row -> list of (harness, scenario)
texts = {}   # harness -> result file text
for a in sys.argv[1:]:
    h, f = a.split(':')
    src = open(f'tools/parity/harnesses/{h}.py').read()
    for sc, doc in re.findall(r'def (\w+)\(S\):\s*"""(.*?)"""', src, re.S):
        head = doc.split(':')[0].split('. ')[0]
        for pre, rest in re.findall(r'([A-Z]{3,6})-(\d+[a-z]?(?:[/,]\s*\d*[a-z]*)*)', head):
            for part in re.split(r'[/,\s]+', rest):
                if part: names.setdefault(f'{pre}-{part}', []).append((h, sc))
    texts[h] = open(f).read()
    for l in texts[h].split('\n'):
        m = re.match(r'  (\w+): (.*)$', l.rstrip())
        if m and ('mismatch' in m.group(2) or m.group(2).startswith('ok')):
            res[(h, m.group(1))] = m.group(2).startswith('ok')


def own_pass(h, rx):
    """-> (ok, description) for one (harness, regex) pair."""
    t = texts[h]
    if not rx:
        m = re.findall(r'^\[' + re.escape(h) + r'\] (\d+) cases, (\d+) mismatches', t, re.M)
        return (bool(m) and int(m[-1][1]) == 0), f'`{h}` 0 mismatches'
    cases = [(m.group(1), m.group(2)) for m in re.finditer(r'^  (\w+): (.*)$', t, re.M)
             if re.search(rx, m.group(1)) and ('mismatch' in m.group(2) or m.group(2).startswith(('ok', 'no ')))]
    if cases:
        return all(c[1].startswith('ok') for c in cases), f'`{h}` {", ".join(c[0] for c in cases)}'
    segs = []
    for m in re.finditer(rx + r':?[ \t]([^;\n]*)', t):
        segs.append(m.group(0))
    if segs:
        bad = any(re.search(r'[1-9]\d* DIFF|FAIL|MISMATCH', s) for s in segs)
        return not bad, f'`{h}` `{rx}`'
    return False, f'`{h}` `{rx}` (no evidence)'


own = {}
mp = 'docs/parity/own_harness_rows.json'
if os.path.exists(mp):
    for row, spec in json.load(open(mp)).items():
        if row.startswith('_'):
            continue
        pairs = spec if spec and isinstance(spec[0], list) else [spec]
        own[row] = [(p[0], p[1] if len(p) > 1 else None) for p in pairs]

p = 'docs/parity/AREA_CATALOG.md'
cat = open(p).read().split('\n')
n = 0
for i, l in enumerate(cat):
    c = [x.strip() for x in l.split('|')]
    if len(c) > 5 and c[4] == 'L1' and c[3] != 'Group' and (c[1] in names or c[1] in own):
        ev, ok = [], True
        if c[1] in names:
            scs = names[c[1]]
            ok = all(res.get(s) for s in scs)
            ev += [f'`{h}` `{s}`' for h, s in scs]
        if ok and c[1] in own:
            if all(h in texts for h, _ in own[c[1]]):
                for h, rx in own[c[1]]:
                    o, d = own_pass(h, rx)
                    ok = ok and o
                    ev.append(d)
            else:
                ok = False
        if ok and ev:
            c[5] = 'L2 ' + ', '.join(ev) + ': full trace identical on both servers apart from documented known differences (' + datetime.date.today().isoformat() + '). Previous: ' + c[5]
            cat[i] = '| ' + c[1] + ' | ' + c[2] + ' | Partial | L2 | ' + c[5] + ' |'
            n += 1
open(p, 'w').write('\n'.join(cat))
print('promoted', n)
