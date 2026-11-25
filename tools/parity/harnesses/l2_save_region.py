"""SAVE-01 / SAVE-04 (L2 evidence, offline): the region files a real vanilla 26.3 server and the real `pumpkin` binary write for the
same seed and the same force-loaded area, compared as NBT schemas.

Both servers start headless (offline mode, same seed), `forceload add -16 -16 15 15` generates a 2x2 region corner, `save-all
flush` and `stop` write the chunks. The overworld `r.*.*.mca` files are read with `tools/parity/anvil.py` (region framing,
zlib/lz4/none compression) and every chunk both servers wrote is reduced to a schema: the set of `path:tag type` pairs (list
elements merged, block-state palettes, section arrays and heightmap longs collapsed to their type and length class).

Compared (each a `  <name>: ok | N mismatch(es)` line):
  * `region_frame`      both wrote at least the chunks of the force-loaded rectangle and every chunk decodes;
  * `chunk_scalars`     DataVersion, Status, xPos/yPos/zPos, isLightOn of every chunk both wrote;
  * `chunk_schema`      the key/type schema of the chunk root, sections, block_entities, Heightmaps, structures, blending data;
  * `section_schema`    per section: block_states/biomes palette + data presence, SkyLight/BlockLight array presence and length (SAVE-04).
A schema difference lists the first paths on each side. Not compared here: block values (worldgen rows), entity files.
Run: `python3 tools/parity/parity.py l2_save_region` (Pumpkin binary: `PUMPKIN_BIN`, default `target/parity/pumpkin`)."""
import collections
import os
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402
sys.path.insert(0, str(Path(__file__).resolve().parent))
import e2e_import  # noqa: E402

NAME = "l2_save_region"
AREA = "region file / chunk NBT schema written by vanilla vs Pumpkin (SAVE-01, SAVE-04)"

SEED = 424242

# Documented deviations (KNOWN_ISSUES "l2_save_region round 3"): Pumpkin re-derives structure starts/references from the seed
# instead of persisting them, keeps no `LastUpdate` / `PostProcessing` / `entities` in the chunk file (entities live in their own
# files) and stores only the Heightmaps it needs (`WORLD_SURFACE`, `MOTION_BLOCKING*`); the generation scheduler stops
# neighbour chunks at a different (usually higher) status than vanilla's fixed dependency radii, so `Status` is compared only
# for the chunks of the force-loaded rectangle.
KNOWN_VANILLA_ONLY = ("/structures", "/LastUpdate", "/PostProcessing", "/entities", "/Heightmaps/OCEAN_FLOOR",
                      "/Heightmaps/WORLD_SURFACE_WG")
FORCED = {(-1, -1), (-1, 0), (0, -1), (0, 0)}


def _known(path):
    return any(path.startswith(p) for p in KNOWN_VANILLA_ONLY)


# content-dependent paths (present only when the chunk has such a block / tick / block entity), not schema
CONTENT = ("/block_ticks[]", "/fluid_ticks[]", "/block_entities[]", "/sections[]/block_states/palette[]/",
           "/sections[]/biomes/palette[]/")


def _norm(paths):
    return {x for x in paths if not _known(x) and not any(x.startswith(p) for p in CONTENT)}


def _tag(v):
    if isinstance(v, bool):
        return "byte"
    n = type(v).__name__
    if isinstance(v, dict):
        return "compound"
    if isinstance(v, list):
        return "list"
    if n in ("Byte", "Short", "Long", "Float"):
        return n.lower()
    if isinstance(v, int):
        return "int"
    if isinstance(v, float):
        return "double"
    if isinstance(v, str):
        return "string"
    return n


def schema(v, path="", out=None):
    out = set() if out is None else out
    t = _tag(v)
    if isinstance(v, dict):
        out.add(f"{path}:{t}")
        for k, x in v.items():
            schema(x, f"{path}/{k}", out)
    elif isinstance(v, list):
        out.add(f"{path}:list")
        for x in v:
            schema(x, f"{path}[]", out)
    else:
        out.add(f"{path}:{t}")
    return out


COLLAPSE = ("/block_states/data", "/biomes/data", "/Heightmaps/", "/SkyLight", "/BlockLight")


def collapse(paths):
    out = set()
    for p in paths:
        if any(c in p for c in COLLAPSE) and "[]" in p:
            out.add(p.split("[]")[0] + "[]")
        else:
            out.add(p)
    return out


def region_dir(world):
    best = None
    for d in Path(world).rglob("region"):
        s = str(d)
        if any(x in s for x in ("DIM-1", "DIM1", "nether", "the_end", "entities", "poi")):
            continue
        if any(d.glob("r.*.*.mca")) and (best is None or len(s) < len(str(best))):
            best = d
    return best


def side(kind, workdir, algo='"ZLib"'):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN", lab.ROOT / "target" / "parity" / "pumpkin"))
    orig = perf.Server._patch_config

    def patch(self, seed, vd, sd, gamemode):
        # Pumpkin's default chunk format is the native `.pump`; the comparison needs Anvil `.mca` files.
        orig(self, seed, vd, sd, gamemode)
        path = self.dir / "pumpkin.toml"
        text = path.read_text()
        for sec, k, v in (("world.chunk", "type", '"anvil"'), ("world.chunk.compression", "algorithm", algo),
                          ("world.chunk.compression", "level", "6")):
            text = e2e_import.set_toml(text, sec, k, v)
        path.write_text(text)

    perf.Server._patch_config = patch
    try:
        srv = perf.Server(kind, workdir, seed=SEED, port=lab.free_port())
    finally:
        perf.Server._patch_config = orig
    try:
        srv.ready(300)
        time.sleep(1.0)
        srv.cmd("forceload add -16 -16 15 15")
        time.sleep(20)
        srv.cmd("save-all flush")
        time.sleep(6)
        srv.drain()
        srv.cmd("stop")
        srv.p.wait(timeout=120)
    finally:
        try:
            srv.stop()
        except Exception:  # noqa: BLE001
            pass
    rd = region_dir(Path(workdir) / "world")
    if rd is None:
        return None
    import anvil
    return anvil.read_dimension_chunks(rd)


def run(lab_, fresh=False, show=8):
    out = lab.LOCAL / "l2_save_region"
    out.mkdir(parents=True, exist_ok=True)
    v = side("vanilla", out / "vanilla")
    p = side("pumpkin", out / "pumpkin")
    if not v or not p:
        print(f"  region_frame: {len(v or {})} vanilla / {len(p or {})} pumpkin chunks (no region files found)")
        return {"cases": 1, "mismatches": 1}
    want = FORCED
    missing = {"vanilla": sorted(want - set(v))[:3], "pumpkin": sorted(want - set(p))[:3]}
    bad = {"region_frame": int(bool(missing["vanilla"] or missing["pumpkin"])), "chunk_scalars": 0, "chunk_schema": 0, "section_schema": 0}
    print(f"  region_frame: " + ("ok" if not bad["region_frame"] else f"1 mismatch(es) missing vanilla {missing['vanilla']} pumpkin {missing['pumpkin']}")
          + f" ({len(v)} vanilla / {len(p)} pumpkin chunks)")
    common = sorted(set(v) & set(p))
    shown = collections.Counter()
    keyset = collections.Counter()
    for c in common:
        a, b = v[c], p[c]
        for k in ("DataVersion", "Status", "xPos", "yPos", "zPos", "isLightOn"):
            if k in ("Status", "isLightOn") and c not in FORCED:
                continue          # partially generated neighbour chunks: scheduler-dependent stage (documented)
            if a.get(k) != b.get(k):
                bad["chunk_scalars"] += 1
                if shown["s"] < show:
                    shown["s"] += 1
                    print(f"    scalar {k} chunk {c}: vanilla={a.get(k)!r} pumpkin={b.get(k)!r}")
        if c not in FORCED:
            continue              # schema compared on the full-status chunks only (neighbours are stage-dependent)
        sa = _norm(collapse(schema({k: x for k, x in a.items() if k != "sections"})))
        sb = _norm(collapse(schema({k: x for k, x in b.items() if k != "sections"})))
        if sa != sb:
            bad["chunk_schema"] += 1
            for x in sa - sb:
                keyset[("only vanilla", x)] += 1
            for x in sb - sa:
                keyset[("only pumpkin", x)] += 1
        ssa = _norm(collapse(set().union(*(schema(s, "/sections[]") for s in a.get("sections", []))))) if a.get("sections") else set()
        ssb = _norm(collapse(set().union(*(schema(s, "/sections[]") for s in b.get("sections", []))))) if b.get("sections") else set()
        if ssa != ssb:
            bad["section_schema"] += 1
            for x in ssa - ssb:
                keyset[("section only vanilla", x)] += 1
            for x in ssb - ssa:
                keyset[("section only pumpkin", x)] += 1
    for (k, x), n in keyset.most_common(max(show, 12)):
        print(f"    {k}: {x} ({n} chunks)")
    for name in ("chunk_scalars", "chunk_schema", "section_schema"):
        print(f"  {name}: " + ("ok" if not bad[name] else f"{bad[name]} mismatch(es)") + f" ({len(common)} common chunks)")
    # compression variants (SAVE-01: region compression type byte 1 GZip / 2 ZLib / 4 LZ4): Pumpkin is run again with each other
    # algorithm; every chunk must decode and the forced chunks must carry the same scalars and the same key/type schema as the
    # ZLib run (vanilla's own `region-file-compression` choices are deflate/lz4/none, Pumpkin reads and writes the listed ones)
    variants = 0
    for name, algo in (("gzip", '"GZip"'), ("lz4", '"LZ4"')):
        variants += 1
        w = side("pumpkin", out / f"pumpkin_{name}", algo)
        okv = bool(w) and FORCED <= set(w)
        diff = 0
        if okv:
            for c in FORCED:
                if any(w[c].get(k) != p[c].get(k) for k in ("DataVersion", "xPos", "yPos", "zPos")):
                    diff += 1
                    continue
                fa = _norm(collapse(schema({k: x for k, x in p[c].items() if k != "sections"})))
                fb = _norm(collapse(schema({k: x for k, x in w[c].items() if k != "sections"})))
                if fa != fb:
                    diff += 1
        bad[f"compression_{name}"] = int((not okv) or diff)
        print(f"  compression_{name}: " + ("ok" if not bad[f"compression_{name}"] else f"1 mismatch(es) ({'no chunks' if not okv else str(diff) + ' forced chunks differ'})")
              + f" ({len(w or {})} chunks)")
    return {"cases": 4 + variants, "mismatches": sum(1 for x in bad.values() if x)}
