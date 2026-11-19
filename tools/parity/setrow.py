"""python3 tools/parity/setrow.py ROW-ID L1 'note' : set a catalog row's level (Partial) and evidence note."""
import sys
rid, lv, note = sys.argv[1:4]
p = 'docs/parity/AREA_CATALOG.md'
L = open(p).read().split('\n')
for i, l in enumerate(L):
    c = [x.strip() for x in l.split('|')]
    if len(c) > 5 and c[1] == rid:
        L[i] = '| %s | %s | Partial | %s | %s |' % (rid, c[2], lv, note)
        break
else:
    sys.exit('row not found')
open(p, 'w').write('\n'.join(L))
