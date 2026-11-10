import sys
sys.path.insert(0,'.')
import anvil, lab
from pathlib import Path
anvil.set_defaults(lab.run_oracle("BlockDefaults", lab.LOCAL/"empty.txt").splitlines())
dim=sys.argv[1]; x0,x1,y0,y1,z0,z1=map(int,sys.argv[2:8])
def load(root):
    root=Path(root)
    d=root/'dimensions/minecraft'/dim/'region'
    if not d.exists(): d=root/'world/dimensions/minecraft'/dim/'region'
    return anvil.read_dimension_chunks(d)
W=[load(r) for r in sys.argv[8:]]
sym={'minecraft:magma_block':'M','minecraft:gravel':'g','minecraft:nether_quartz_ore':'q','minecraft:blackstone':'b','minecraft:air':'.','minecraft:netherrack':'n','minecraft:lava':'L','minecraft:basalt':'B','minecraft:soul_sand':'s','minecraft:bedrock':'#'}
def blk(cs,x,y,z):
    c=cs.get((x>>4,z>>4))
    for s in c['sections']:
        if s['Y']==y>>4:
            a=anvil.section_blocks(s) or ['minecraft:air']*4096
            return a[(y&15)*256+(z&15)*16+(x&15)]
for y in range(y0,y1+1):
    print('y',y)
    for z in range(z0,z1+1):
        print(z,'   '.join(''.join(sym.get(blk(cs,x,y,z),'?') for x in range(x0,x1+1)) for cs in W))
