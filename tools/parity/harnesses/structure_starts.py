"""Structure starts (structure sets placement + generation of the start: position, bounding box, piece count) per chunk."""
import collections
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "structure_starts"
AREA = "pumpkin-world generation/structure (placement, start generation)"

CASES = [
    (12345, "overworld", (-48, -48, 47, 47)),
    (-4172144997902289642, "overworld", (-48, -48, 47, 47)),
    (12345, "the_nether", (-48, -48, 47, 47)),
    (12345, "the_end", (-64, -64, 63, 63)),
    (987654321, "overworld", (-48, -48, 47, 47)),
    (987654321, "overworld", (-40, 90, -30, 100)),   # woodland mansion start (-35,95): STRU-03 (l2_stru `mansion_*`)
    (987654321, "overworld", (40, -85, 70, 40)),     # pillager outpost starts (43,-81), (64,-50), (65,33): STRU-02 (l2_stru `outpost_*`)
]


def parse(text):
    d, cur = {}, None
    for line in text.splitlines():
        if line.startswith("chunk "):
            _, x, z = line.split()
            cur = (int(x), int(z)); d[cur] = []
        elif line == "end":
            cur = None
        elif cur is not None:
            d[cur].append(line)
    return d


def _norm_id(name):
    name = name.split(":")[-1]
    return re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower()


def parse_pieces(text):
    """`piece cx cz id index minX minY minZ maxX maxY maxZ ...detail` -> {(cx, cz, id): [(index, box, detail)]}."""
    d = collections.defaultdict(list)
    for line in text.splitlines():
        t = line.split()
        if len(t) < 11 or t[0] != "piece":
            continue
        d[(int(t[1]), int(t[2]), _norm_id(t[3]))].append((int(t[4]), tuple(int(v) for v in t[5:11]), " ".join(t[11:])))
    return d


def compare_pieces(work, seed, dim, corpus, limit=20):
    """STRUCTURE_PIECES=1: per start, compare piece count and the box of every piece by index (vanilla `StructuresOracle` piece
    trace vs `pumpkin-parity structures` piece trace); print the first differing piece of each start as NOTE lines."""
    vp, pp = work / "pieces.out", work / "pumpkin_pieces.out"
    at = os.environ.get("STRUCTURE_PIECES_AT")        # "x,z;x,z": trace only these start chunks (cheap vanilla run, own cache files)
    if at and os.environ.get("STRUCTURE_PIECES_SEED") not in (None, str(seed)):
        return 0
    if at:
        keep = {tuple(int(v) for v in c.split(",")) for c in at.split(";") if c}
        tag = "_".join(f"{x}_{z}" for x, z in sorted(keep))
        sub = work / f"corpus_at_{tag}.txt"
        sub.write_text("".join(f"{dim} {x} {z}\n" for x, z in sorted(keep)))
        corpus, vp, pp = sub, work / f"pieces_at_{tag}.out", work / f"pumpkin_pieces_at_{tag}.out"
    if not vp.exists():
        tmp = work / "starts.tmp"
        classes = lab.build_oracle("StructuresOracle")
        r = subprocess.run(["java", "-Xmx3g", "--add-opens", "java.base/java.lang=ALL-UNNAMED", "-cp", lab.classpath([classes]),
                            "StructuresOracle", str(corpus), str(tmp), str(vp.with_suffix(".tmp"))],
                           cwd=work, stdin=subprocess.DEVNULL, capture_output=True, text=True)
        if r.returncode or not vp.with_suffix(".tmp").exists():
            print(f"NOTE pieces: StructuresOracle failed: {r.stderr[-800:]}")
            return 0
        vp.with_suffix(".tmp").rename(vp)
    r = subprocess.run([str(lab.probe_binary()), "structures", str(seed), dim, str(corpus), str(work / "pumpkin.out"), str(pp)],
                       capture_output=True, text=True)
    if r.returncode:
        print(f"NOTE pieces: probe failed: {r.stderr[-800:]}")
        return 0
    v, p = parse_pieces(vp.read_text()), parse_pieces(pp.read_text())
    bad = shown = 0
    for key in sorted(set(v) | set(p)):
        a = sorted(v.get(key, []), key=lambda e: e[0])
        b = sorted(p.get(key, []), key=lambda e: e[0])
        # mansion: Pumpkin has one extra (foundation) piece at the end
        why = None
        for i in range(min(len(a), len(b))):
            if a[i][1] != b[i][1]:
                why = f"piece #{i} box vanilla={a[i][1]} pumpkin={b[i][1]} | vanilla detail: {a[i][2][:120]} | pumpkin detail: {b[i][2][:120]}"
                break
        if why is None and len(a) != len(b):
            why = f"piece count vanilla={len(a)} pumpkin={len(b)}"
        if why:
            bad += 1
            if shown < limit:
                shown += 1
                print(f"NOTE piece-diff {dim} seed={seed} start-chunk=({key[0]},{key[1]}) {key[2]}: {why}")
    print(f"NOTE pieces {dim} seed={seed}: {len(set(v) | set(p))} starts compared, {bad} with differing pieces")
    return bad


def run(lab_, fresh=False, show=8):
    total = bad = 0
    for seed, dim, (x0, z0, x1, z1) in CASES:
        cs = [(x, z) for x in range(x0, x1 + 1) for z in range(z0, z1 + 1)]
        work = lab.LOCAL / "worlds" / f"vstruct-{seed}-{dim}-{lab.sha(seed, dim, cs, lab.file_sha(lab.PARITY / 'oracle' / 'StructuresOracle.java'))[:12]}"
        out = work / "starts.out"
        if not out.exists():
            shutil.rmtree(work, ignore_errors=True)
            work.mkdir(parents=True)
            (work / "eula.txt").write_text("eula=true\n")
            props = {"level-seed": str(seed), "online-mode": "false", "server-port": str(lab.free_port()), "view-distance": "2",
                     "simulation-distance": "2", "spawn-protection": "0", "max-tick-time": "-1", "spawn-monsters": "false",
                     "spawn-animals": "false", "spawn-npcs": "false", "generate-structures": "true", "level-type": "minecraft:normal",
                     "enable-query": "false", "enable-rcon": "false"}
            (work / "server.properties").write_text("".join(f"{k}={v}\n" for k, v in props.items()))
            (work / "corpus.txt").write_text("".join(f"{dim} {x} {z}\n" for x, z in cs))
            classes = lab.build_oracle("StructuresOracle")
            r = subprocess.run(["java", "-Xmx3g", "--add-opens", "java.base/java.lang=ALL-UNNAMED", "-cp", lab.classpath([classes]),
                                "StructuresOracle", str(work / "corpus.txt"), str(work / "starts.tmp")],
                               cwd=work, stdin=subprocess.DEVNULL, capture_output=True, text=True)
            if r.returncode or not (work / "starts.tmp").exists():
                sys.exit(f"StructuresOracle failed:\n{r.stdout[-1500:]}\n{r.stderr[-2500:]}")
            (work / "starts.tmp").rename(out)
        pout = work / "pumpkin.out"
        r = subprocess.run([str(lab.probe_binary()), "structures", str(seed), dim, str(work / "corpus.txt"), str(pout)],
                           capture_output=True, text=True)
        if r.returncode:
            sys.exit(f"probe failed:\n{r.stderr[-2500:]}")
        v, p = parse(out.read_text()), parse(pout.read_text())
        kinds = collections.Counter()
        nv = sum(len(x) for x in v.values())
        shown = 0
        nbad = 0
        for c in cs:
            a, b = sorted(v.get(c, [])), sorted(p.get(c, []))
            if a != b:
                nbad += 1
                sa = {l.split()[0] for l in a}; sb = {l.split()[0] for l in b}
                for k in sa ^ sb:
                    kinds[("missing-in-pumpkin" if k in sa else "extra-in-pumpkin", k)] += 1
                for k in sa & sb:
                    kinds[("differs", k)] += 1
                if shown < show:
                    shown += 1
                    print(f"    chunk {c}\n      vanilla: {a}\n      pumpkin: {b}")
        total += len(cs); bad += nbad
        if os.environ.get("STRUCTURE_PIECES"):
            compare_pieces(work, seed, dim, work / "corpus.txt", int(os.environ.get("STRUCTURE_PIECES_LIMIT", "20")))
        print(f"  seed={seed} {dim}: {len(cs)} chunks, {nv} vanilla starts, {nbad} chunks differ")
        for (k, s), n in kinds.most_common(12):
            print(f"      {k} {s}: {n}")
    return {"cases": total, "mismatches": bad}
