"""STRU-12 (saved structure data): the chunk `structures` compound of vanilla and Pumpkin.

Both servers (same seed) force-load the start chunk of a few located structures and its neighbours, save, and the region
files are compared:
  * `<name>_starts`      per start: ChunkX, ChunkZ, references and every piece (all NBT keys);
  * `<name>_references`  the `References` long sets of every compared chunk;
  * `vanilla_reads_pumpkin`  vanilla loads Pumpkin's world without a structure load error and keeps the starts on re-save;
  * `pumpkin_keeps_vanilla`  Pumpkin loads vanilla's world, dirties the start chunk, saves, and `structures` is unchanged.
Run: `python3 tools/parity/parity.py l3_stru_saved` (`L3STRU_KEEP=1` keeps the worlds)."""
import os
import re
import shutil
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
import anvil  # noqa: E402
import l2_pers as P  # noqa: E402
import l3_pers_formats as F  # noqa: E402

NAME = "l3_stru_saved"
AREA = "saved structure starts and references in chunk NBT (STRU-12)"
# name -> (dimension, locate argument)
TARGETS = {
    "village": ("overworld", "#minecraft:village"),
    "mineshaft": ("overworld", "minecraft:mineshaft"),
    "shipwreck": ("overworld", "#minecraft:shipwreck"),
    "stronghold": ("overworld", "minecraft:stronghold"),
    "fortress": ("the_nether", "minecraft:fortress"),
}
LOAD_ERRORS = ("Failed Start", "Unknown stucture", "Unknown structure", "Failed to load structure", "Exception loading structure")


def locate(s, dim, what):
    out = P.q(s, f"execute in minecraft:{dim} run locate structure {what}", 5.0)
    text = "\n".join(out) if isinstance(out, list) else str(out)
    m = re.search(r"\[(-?\d+), [~\d-]+, (-?\d+)\]", text)
    return (int(m.group(1)) >> 4, int(m.group(2)) >> 4) if m else None


def forceload(s, dim, chunk):
    cx, cz = chunk
    s.cmd(f"execute in minecraft:{dim} run forceload add {(cx - 1) * 16} {(cz - 1) * 16} {(cx + 1) * 16 + 15} {(cz + 1) * 16 + 15}")


def region_dir(world, dim):
    new = world / "dimensions" / "minecraft" / dim / "region"
    if new.exists():
        return new
    return world / "region" if dim == "overworld" else world / "DIM-1" / "region"


def saved(world, dim, chunk):
    """{(x, z): structures compound} of the 3x3 chunks around `chunk`."""
    chunks = anvil.read_dimension_chunks(region_dir(world, dim))
    cx, cz = chunk
    return {(x, z): chunks[(x, z)].get("structures", {})
            for x in range(cx - 1, cx + 2) for z in range(cz - 1, cz + 2) if (x, z) in chunks}


def starts_of(structures):
    return {k: v for k, v in structures.get("starts", {}).items() if v.get("id") != "INVALID"}


def refs_of(structures):
    return {k: sorted(int(v) for v in values) for k, values in structures.get("References", {}).items() if len(values)}


def diff(a, b, path=""):
    if isinstance(a, dict) and isinstance(b, dict):
        out = []
        for k in sorted(set(a) | set(b)):
            if k not in a or k not in b:
                out.append(f"{path}.{k} only on {'vanilla' if k in a else 'pumpkin'}")
            else:
                out += diff(a[k], b[k], f"{path}.{k}")
        return out
    if isinstance(a, (list, tuple)) and isinstance(b, (list, tuple)):
        if len(a) != len(b):
            return [f"{path} length {len(a)} != {len(b)}"]
        return [d for i, (x, y) in enumerate(zip(a, b)) for d in diff(x, y, f"{path}[{i}]")]
    return [] if a == b else [f"{path} {a!r} != {b!r}"]


def generate(lab, perf, kind, root, found):
    s = F.launch(lab, perf, kind, root)
    try:
        s.cmd("gamerule spawn_mobs false")
        for name, (dim, what) in TARGETS.items():
            if name not in found:
                chunk = locate(s, dim, what)
                if chunk:
                    found[name] = chunk
            if name in found:
                forceload(s, dim, found[name])
        time.sleep(45)
        s.drain()
        P.q(s, "save-all flush", 5.0)
        time.sleep(5)
        F.stop(s)
    finally:
        s.stop() if s.p.poll() is None else None
    return root / "world"


def reload(lab, perf, kind, root, world, found):
    """Load `world`, change one block in every start chunk so it is saved again, and stop."""
    s = F.launch(lab, perf, kind, root, world=world)
    try:
        for name, chunk in found.items():
            forceload(s, TARGETS[name][0], chunk)
        time.sleep(30)
        for name, (cx, cz) in found.items():
            dim = TARGETS[name][0]
            y = 250 if dim == "overworld" else 120
            s.cmd(f"execute in minecraft:{dim} run setblock {cx * 16 + 1} {y} {cz * 16 + 1} minecraft:gold_block")
        time.sleep(3)
        s.drain()
        P.q(s, "save-all flush", 5.0)
        time.sleep(5)
        F.stop(s)
    finally:
        s.stop() if s.p.poll() is None else None
    return root / "world"


def run(lab, fresh=False, show=8):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN") or str(lab.ROOT / "target" / "parity" / "pumpkin"))
    base = lab.LOCAL / "worlds" / NAME
    shutil.rmtree(base, ignore_errors=True)
    base.mkdir(parents=True)
    results = {}

    def check(name, bad):
        results[name] = bad
        print(f"  {name}: {'ok' if not bad else '1 mismatch(es) ' + '; '.join(bad[:show])}", flush=True)

    found = {}
    vanilla = generate(lab, perf, "vanilla", base / "vanilla", found)
    pumpkin = generate(lab, perf, "pumpkin", base / "pumpkin", found)
    for name, chunk in found.items():
        dim = TARGETS[name][0]
        v, p = saved(vanilla, dim, chunk), saved(pumpkin, dim, chunk)
        common = sorted(set(v) & set(p))
        if chunk not in common:
            check(f"{name}_starts", [f"start chunk {chunk} not saved (vanilla {chunk in v}, pumpkin {chunk in p})"])
            continue
        check(f"{name}_starts", [d for c in common for d in diff(starts_of(v[c]), starts_of(p[c]), f"{c}")])
        check(f"{name}_references", [d for c in common for d in diff(refs_of(v[c]), refs_of(p[c]), f"{c}")])
    if len(found) < len(TARGETS):
        check("located", [f"not located: {sorted(set(TARGETS) - set(found))}"])

    def preserved(before, after):
        bad = []
        for name, chunk in found.items():
            dim = TARGETS[name][0]
            b, a = saved(before, dim, chunk).get(chunk), saved(after, dim, chunk).get(chunk)
            if b is None or a is None:
                bad.append(f"{name}: start chunk missing")
                continue
            bad += diff(starts_of(b), starts_of(a), name) + diff(refs_of(b), refs_of(a), name)
        return bad

    again = reload(lab, perf, "vanilla", base / "cross_vanilla", pumpkin, found)
    log = base / "cross_vanilla" / "logs" / "latest.log"
    errors = [line for line in log.read_text(errors="replace").splitlines() if any(e in line for e in LOAD_ERRORS)] \
        if log.exists() else ["no vanilla log"]
    check("vanilla_reads_pumpkin", errors + preserved(pumpkin, again))

    again = reload(lab, perf, "pumpkin", base / "cross_pumpkin", vanilla, found)
    check("pumpkin_keeps_vanilla", preserved(vanilla, again))

    if not os.environ.get("L3STRU_KEEP"):
        shutil.rmtree(base, ignore_errors=True)
    bad = sum(1 for v in results.values() if v)
    print(f"[{NAME}] {len(results)} cases, {bad} mismatches")
    return {"cases": len(results), "mismatches": bad}
