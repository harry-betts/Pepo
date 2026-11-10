"""Per-chunk block diff between the cached vanilla and Pumpkin worlds of a worldgen_e2e case.

usage: python3 tools/parity/triage_diff.py <dimension> <seed> <N chunks to list>
Run from tools/parity/ (paths are relative). Lists the N chunks with the fewest (non-zero) diffs and prints every
diff (y z x vanilla pumpkin) for chunks with < 80 diffs: small diffs usually isolate one feature.
"""
import sys, glob, collections
sys.path.insert(0,'.')
import anvil, lab
from pathlib import Path
anvil.set_defaults(lab.run_oracle("BlockDefaults", lab.LOCAL/"empty.txt").splitlines())
dim=sys.argv[1]; seed=sys.argv[2]
W=Path('../../.local/parity/worlds')
v=sorted(W.glob(f'vanilla-{seed}-{dim}-*'), key=lambda q:q.stat().st_mtime)[-1]/'world/dimensions/minecraft'/dim/'region'
p=sorted(W.glob(f'pumpkin-{seed}-{dim}-*'))[-1]/'dimensions/minecraft'/dim/'region'
vc=anvil.read_dimension_chunks(v); pc=anvil.read_dimension_chunks(p)
res=[]
for k in sorted(vc):
    if k not in pc or vc[k].get('Status')!='minecraft:full': continue
    vs={s['Y']:s for s in vc[k]['sections']}; ps={s['Y']:s for s in pc[k]['sections']}
    d=[]
    for y in vs:
        if y not in ps: continue
        a=anvil.section_blocks(vs[y]) or ['minecraft:air']*4096; b=anvil.section_blocks(ps[y]) or ['minecraft:air']*4096
        for i,(x,z) in enumerate(zip(a,b)):
            if x!=z: d.append((y*16+i//256,k[1]*16+(i//16)%16,k[0]*16+i%16,x,z))
    res.append((len(d),k,d))
res.sort()
res=[r for r in res if r[0]>0]
for n,k,d in res[:int(sys.argv[3])]:
    print(k,n)
    if n and n<80:
        for e in d: print('   y%d z%d x%d van=%s pum=%s'%e)
