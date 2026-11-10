"""count block diffs between two world roots (rect only): cmp_worlds.py dim cx0 cz0 cx1 cz1 rootA rootB (roots = dirs containing dimensions/ or world/dimensions/)"""
import sys
sys.path.insert(0,'.')
import anvil, lab
from pathlib import Path
anvil.set_defaults(lab.run_oracle("BlockDefaults", lab.LOCAL/"empty.txt").splitlines())
dim=sys.argv[1]; r=list(map(int,sys.argv[2:6]))
def load(root):
    root=Path(root)
    d=root/'dimensions/minecraft'/dim/'region'
    if not d.exists(): d=root/'world/dimensions/minecraft'/dim/'region'
    return anvil.read_dimension_chunks(d)
A=load(sys.argv[6]); B=load(sys.argv[7])
tot=0; per={}
for cx in range(r[0],r[2]+1):
    for cz in range(r[1],r[3]+1):
        a={s['Y']:anvil.section_blocks(s) or ['minecraft:air']*4096 for s in A[(cx,cz)]['sections']}
        b={s['Y']:anvil.section_blocks(s) or ['minecraft:air']*4096 for s in B[(cx,cz)]['sections']}
        n=sum(1 for y in a if y in b and a[y]!=b[y] for i in range(4096) if a[y][i]!=b[y][i])
        if n: per[(cx,cz)]=n
        tot+=n
print(tot, len(per), sorted(per.items(), key=lambda x:-x[1])[:8])
