"""Group command_suggest mismatches (like cp_group.py): python3 tools/parity/cs_group.py [n_examples]"""
import sys, collections
sys.path.insert(0, 'tools/parity'); sys.path.insert(0, 'tools/parity/harnesses')
import lab, command_suggest as c
lines = c.corpus()
p = lab.LOCAL / "corpus" / "command_suggest.txt"; p.write_text("\n".join(lines) + "\n")
v = lab.run_oracle("CommandSuggestOracle", p, cache=True).split("\n")
pu = lab.run_probe("command_suggest", p).split("\n")
(lab.LOCAL / "cs_vanilla.txt").write_text("\n".join(v)); (lab.LOCAL / "cs_pumpkin.txt").write_text("\n".join(pu))
pat = collections.Counter(); ex = {}
for l, a, b in zip(lines, v, pu):
    if c.excluded(l) or a == b or a.startswith("<throw"): continue
    if a.startswith("<throw"): k = "vanilla " + a
    else:
        na, nb = a.split("|", 3), b.split("|", 3)
        k = "range" if na[0] != nb[0] else ("count %s->%s" % ("N" if na[1] != "0" else "0", "N" if nb[1] != "0" else "0") if na[1] != nb[1] else "texts")
    pat[k] += 1; ex.setdefault(k, []).append((l, a, b))
for k, n in pat.most_common():
    print(n, k)
    for l, a, b in ex[k][: int(sys.argv[1]) if len(sys.argv) > 1 else 2]:
        print("   ", repr(l)[:90], "\n      V:", a[:150], "\n      P:", b[:150])
