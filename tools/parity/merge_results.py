"""python3 tools/parity/merge_results.py BASEPREFIX NEWPREFIX OUTPREFIX: per scenario line, take the NEW result when present, else the BASE one,
so targeted reruns can be fed to raise_l2.py as if they were a full run."""
import re, glob, os, sys
base, new, out = sys.argv[1:4]
for f in glob.glob(f".local/parity/queue/{base}_*.out"):
    h = os.path.basename(f)[len(base) + 1:-4]
    nf = f".local/parity/queue/{new}_{h}.out"
    newlines = {}
    if os.path.exists(nf):
        for l in open(nf):
            m = re.match(r'  (\w+): (.*)$', l.rstrip())
            if m and ('mismatch' in m.group(2) or m.group(2).startswith('ok')):
                newlines[m.group(1)] = l
    res = []
    for l in open(f):
        m = re.match(r'  (\w+): (.*)$', l.rstrip())
        res.append(newlines.get(m.group(1), l) if m and ('mismatch' in m.group(2) or m.group(2).startswith('ok')) else l)
    open(f".local/parity/queue/{out}_{h}.out", "w").writelines(res)
