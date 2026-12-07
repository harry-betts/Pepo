"""L2 structure evidence per structure family (STRU-01, 02, 03, 04, 06, 07, 08, 09, 10, 11, 12): the structure start corpus of
`structure_starts` (vanilla `StructuresOracle` vs the Pumpkin `structures` probe: id, bounding box and piece count of every
start of every chunk in five seed/dimension windows) split by family, plus an isolated block comparison of the start chunk of up to
three starts of each family (`worldgen_features` machinery: vanilla `FeaturesOracle` decorates only that chunk, Pumpkin the
same, the 3x3 block areas are compared state by state and reduced to a sha1 per side).

Reported per family (`  <scenario>: ok` or `N mismatch(es)`, lines `raise_l2.py` style):
  * `<fam>_starts`  every vanilla start of the family has an identical line (id, box, piece count) in Pumpkin and vice versa;
  * `<fam>_blocks`  every sampled start chunk has identical blocks in its 3x3 area (the pieces that reach the start chunk).
A family with no start in the windows is reported `no starts` (not ok: add a window to `structure_starts.CASES`).
Env: `L2_STRU_PER_FAMILY` (default 3) start chunks per family, `L2_STRU_ONLY=<row,...>` (e.g. `STRU-03,STRU-10`).

Run: `python3 tools/parity/parity.py l2_stru` (builds the Pumpkin probe, runs a vanilla server per window; vanilla output cached
by source/jar/corpus). Not a live harness: rows are promoted by hand when both lines of a family are ok (the piece-level
geometry is already shown by the block comparison)."""
import collections
import hashlib
import os
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import lab  # noqa: E402
import structure_starts as ss  # noqa: E402
import worldgen_features as wf  # noqa: E402

NAME = "l2_stru"
AREA = "L2 structure starts, boxes, piece counts and start-chunk blocks per structure family (vanilla vs Pumpkin)"

FAMILIES = [
    ("STRU-01", "village", ("village",)),
    ("STRU-02", "outpost", ("pillager_outpost",)),
    ("STRU-08", "fortress_bastion", ("fortress", "bastion_remnant")),
    ("STRU-03", "mansion", ("mansion",)),
    ("STRU-04", "ocean", ("monument", "ocean_ruin", "shipwreck", "buried_treasure")),
    ("STRU-06", "mineshaft", ("mineshaft",)),
    ("STRU-07", "temples_portals_camps", ("desert_pyramid", "jungle_temple", "igloo", "swamp_hut", "ruined_portal", "trail_ruins",
                                          "abandoned_camp")),
    ("STRU-09", "ancient_city", ("ancient_city",)),
    ("STRU-10", "trial_chambers", ("trial_chambers",)),
    ("STRU-11", "end_city", ("end_city",)),
    ("STRU-12", "all_starts", ("",)),
]


def _case_dir(seed, dim, rect):
    x0, z0, x1, z1 = rect
    cs = [(x, z) for x in range(x0, x1 + 1) for z in range(z0, z1 + 1)]
    key = lab.sha(seed, dim, cs, lab.file_sha(lab.PARITY / "oracle" / "StructuresOracle.java"))[:12]
    return cs, lab.LOCAL / "worlds" / f"vstruct-{seed}-{dim}-{key}"


def _is(line, prefixes):
    sid = line.split()[0]
    return any(sid.startswith(p) for p in prefixes)


def _mansion_count(line):
    """Pumpkin adds the foundation as one extra piece of the mansion (vanilla builds it in `Structure.afterPlace`): its start
    reports one piece more; the last field of a `mansion ...` start line is the piece count."""
    if line.startswith("mansion ") and line.rsplit(" ", 1)[-1].isdigit():
        head, n = line.rsplit(" ", 1)
        return f"{head} {int(n) - 1}"
    return line


def _sha(states):
    return hashlib.sha1("\n".join(states).encode()).hexdigest()[:12]


def run(lab_, fresh=False, show=8):
    only = {s for s in os.environ.get("L2_STRU_ONLY", "").split(",") if s}
    per = int(os.environ.get("L2_STRU_PER_FAMILY", "3"))
    fams = [f for f in FAMILIES if not only or f[0] in only]
    ss.run(lab_, fresh, 0)                       # vanilla + Pumpkin start dumps for every window (printed summary)
    starts_bad = collections.Counter()
    starts_n = collections.Counter()
    picks = collections.defaultdict(list)        # (seed, dim) -> [(fam, centre)]
    for seed, dim, rect in ss.CASES:
        cs, work = _case_dir(seed, dim, rect)
        v = ss.parse((work / "starts.out").read_text())
        p = ss.parse((work / "pumpkin.out").read_text())
        chosen = []
        for row, fam, pre in fams:
            for c in cs:
                a = sorted(l for l in v.get(c, []) if _is(l, pre))
                b = sorted(_mansion_count(l) for l in p.get(c, []) if _is(l, pre))
                starts_n[fam] += len(a)
                if a != b:
                    starts_bad[fam] += 1
                    if starts_bad[fam] <= show:
                        print(f"    {fam} {dim} seed={seed} chunk={c}\n      vanilla: {a}\n      pumpkin: {b}")
                elif a and fam != "all_starts" and sum(1 for f, _ in picks[(seed, dim)] if f == fam) < per:
                    if all(max(abs(c[0] - o[0]), abs(c[1] - o[1])) >= 3 for _, o in picks[(seed, dim)]):
                        picks[(seed, dim)].append((fam, c))
    for row, fam, pre in fams:
        n, bad = starts_n[fam], starts_bad[fam]
        print(f"  {fam}_starts: " + ("no starts" if n == 0 else "ok" if not bad else f"{bad} mismatch(es)") + f" ({n} vanilla starts) [{row}]")
    total, mism = sum(starts_n.values()), sum(starts_bad.values())
    # isolated block comparison of the sampled start chunks
    block_bad = collections.Counter()
    block_n = collections.Counter()
    for (seed, dim), pk in picks.items():
        if not pk:
            continue
        cs = [c for _, c in pk]
        vout, vworld = wf.vanilla_dump(seed, dim, cs)
        pout = wf.pumpkin_dump(vworld, seed, dim, cs)
        vch, _ = wf.parse(vout)
        pch, _ = wf.parse(pout)
        for fam, (cx, cz) in pk:
            block_n[fam] += 1
            diffs, ha, hb = 0, [], []
            pairs = collections.Counter()
            for dx in (-1, 0, 1):
                for dz in (-1, 0, 1):
                    k = (cx + dx, cz + dz)
                    if k not in vch or k not in pch:
                        diffs += 1 << 20
                        continue
                    a, b = vch[k][1], pch[k][1]
                    ha.append(_sha(a))
                    hb.append(_sha(b))
                    for i, (x, y) in enumerate(zip(a, b)):
                        if x != y:
                            diffs += 1
                            if os.environ.get("L2_STRU_POS"):          # triage aid: world position of every differing block
                                iy, rem = divmod(i, 256)
                                iz, ix = divmod(rem, 16)
                                print(f"        at ({k[0] * 16 + ix},{-64 + iy},{k[1] * 16 + iz}) vanilla={x} pumpkin={y}")
                            nx, ny = x.split('[')[0], y.split('[')[0]
                            pairs[(x, y) if nx == ny else (nx, ny)] += 1      # same block, other properties: show the states
            if diffs:
                block_bad[fam] += 1
                print(f"    {fam} {dim} seed={seed} start chunk {(cx, cz)}: {diffs} differing blocks (vanilla {_sha(ha)} pumpkin {_sha(hb)})")
                for (x, y), n in pairs.most_common(8):          # triage aid: which block pairs differ
                    print(f"        vanilla={x} pumpkin={y}: {n}")
    for row, fam, pre in fams:
        if fam == "all_starts":
            continue
        n, bad = block_n[fam], block_bad[fam]
        print(f"  {fam}_blocks: " + ("no sampled starts" if n == 0 else "ok" if not bad else f"{bad} mismatch(es)") + f" ({n} start chunks) [{row}]")
        total += n
        mism += bad
    return {"cases": total, "mismatches": mism}
