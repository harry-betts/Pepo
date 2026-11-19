import re,sys
import os
S=os.environ.get('PARITY_SCRATCH','/tmp')
pairs=[a.split(':') for a in sys.argv[1:]]
ok={}
for h,f in pairs:
    for l in open(f'{S}/{f}'):
        m=re.match(r'  (\w+): ok\s*$',l)
        if m: ok.setdefault(h,[]).append(m.group(1))
cat=open('docs/parity/AREA_CATALOG.md').read().split('\n')
rows={}
for i,l in enumerate(cat):
    c=[x.strip() for x in l.split('|')]
    if len(c)>5 and re.match(r'[A-Z0-9]+-\d+',c[1]) and c[4]=='L0' and c[3]!='Group': rows[c[1]]=i
upd={}
for h,scs in ok.items():
    src=open(f'tools/parity/harnesses/{h}.py').read()
    for sc in scs:
        m=re.search(r'def '+sc+r'\(S\):\s*"""(.*?)"""',src,re.S)
        if not m: continue
        head=m.group(1).split(':')[0]
        ids=set()
        for pre,rest in re.findall(r'([A-Z]{3,6})-(\d+[a-z]?(?:[/,]\s*\d*[a-z]*)*)',head):
            for part in re.split(r'[/,\s]+',rest):
                if part: ids.add(f'{pre}-{part}')
        for r in ids:
            if r in rows: upd.setdefault(r,(h,sc))
print(upd)
for r,(h,sc) in upd.items():
    i=rows[r]; c=[x.strip() for x in cat[i].split('|')]
    cat[i]='| %s | %s | Partial | L1 | `%s` `%s` passes on both servers (2026-11-18). |'%(r,c[2],h,sc)
open('docs/parity/AREA_CATALOG.md','w').write('\n'.join(cat))
