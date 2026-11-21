"""Structure starts (structure sets placement + generation of the start: position, bounding box, piece count) per chunk."""
import collections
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
        print(f"  seed={seed} {dim}: {len(cs)} chunks, {nv} vanilla starts, {nbad} chunks differ")
        for (k, s), n in kinds.most_common(12):
            print(f"      {k} {s}: {n}")
    return {"cases": total, "mismatches": bad}
