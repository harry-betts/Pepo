for i in 1 2 3 4 5 6 7 8 9 10 11 12; do o=$(python3 tools/parity/progress.py 2>&1 | grep "^Group row" | head -1); [ -z "$o" ] && break; g=$(echo $o | awk '{print $3}'); lv=$(echo $o | grep -o "is L[0-9]" | cut -d' ' -f2); python3 - $g $lv <<'P'
import sys
g,lv=sys.argv[1:]
p='docs/parity/AREA_CATALOG.md'
L=open(p).read().split('\n')
for i,l in enumerate(L):
    c=[x.strip() for x in l.split('|')]
    if len(c)>5 and c[1]==g:
        c[4]=lv; L[i]='| '+' | '.join(c[1:-1])+' |'
open(p,'w').write('\n'.join(L))
P
done; python3 tools/parity/progress.py 2>&1 | grep Total
