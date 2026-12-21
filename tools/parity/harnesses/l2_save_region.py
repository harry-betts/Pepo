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
import json
import re
import shutil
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
KNOWN_VANILLA_ONLY = ("/PostProcessing", "/entities", "/Heightmaps/OCEAN_FLOOR",
                      "/Heightmaps/WORLD_SURFACE_WG")
FORCED = {(-1, -1), (-1, 0), (0, -1), (0, 0)}


def _known(path):
    return any(path.startswith(p) for p in KNOWN_VANILLA_ONLY)


# content-dependent paths (present only when the chunk has such a block / tick / block entity), not schema
CONTENT = ("/block_ticks[]", "/fluid_ticks[]", "/block_entities[]", "/sections[]/block_states/palette[]/",
           "/sections[]/biomes/palette[]/")


# the piece list of a structure start (`Children`): compared value by value in `run_pieces`, not as a schema (D45)
_PIECES = re.compile(r"^/structures/starts/[^/]+/Children\[\]")


def _norm(paths):
    return {x for x in paths if not _known(x) and not _PIECES.match(x) and not any(x.startswith(p) for p in CONTENT)}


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


# ------------------------------------------------------------------------------------------------ flat world value comparison
FLAT_RECT = (0, 0, 31, 31)         # blocks: chunks (0,0)..(1,1)
FLAT_EDITS = [
    "gamerule random_tick_speed 0",   # grass-to-dirt under the edits is a random tick: unseeded on both servers
    "fill 2 -60 2 6 -58 6 minecraft:stone",
    "setblock 3 -57 3 minecraft:oak_stairs[facing=east,half=top]",
    "fill 8 -61 2 10 -61 4 minecraft:water",
    "setblock 9 -60 3 minecraft:oak_slab[type=bottom,waterlogged=true]",
    'setblock 12 -60 3 minecraft:chest[facing=north]{Items:[{Slot:0b,id:"minecraft:stone",count:3}]}',
    "setblock 14 -60 3 minecraft:redstone_lamp[lit=true]",
    "setblock 15 -60 3 minecraft:torch",
    "setblock 16 -60 3 minecraft:glowstone",
    "fill 20 -60 20 24 -50 24 minecraft:obsidian",
    "setblock 22 -49 22 minecraft:lava",
    "setblock 28 -60 28 minecraft:oak_log[axis=x]",
]
# fields that are timestamps / counters / not persisted by Pumpkin (DEVIATIONS D45): masked in the value comparison
FLAT_MASK = ("LastUpdate", "InhabitedTime", "PostProcessing", "structures", "entities", "Heightmaps")


def _unpack(states, data, n):
    if not states:
        return []
    if not data or len(states) == 1:
        return [states[0]] * n
    bits = max(4, (len(states) - 1).bit_length())
    per = 64 // bits
    out = []
    for i in range(n):
        word = data[i // per] & ((1 << 64) - 1)
        out.append(states[(word >> ((i % per) * bits)) & ((1 << bits) - 1)])
    return out


def _state_key(st):
    if isinstance(st, str):
        return st
    # 26.x palette entries: `{"": name}` for a state without properties (bare string element), else {id, properties}
    name = st.get("") or st.get("id") or st.get("Name")
    props = st.get("properties") or st.get("Properties") or {}
    return str(name) + "[" + ",".join(f"{k}={props[k]}" for k in sorted(props)) + "]"


def _section_blocks(sec, key, n):
    b = sec.get(key) or {}
    states = [(_state_key(x) if key == "block_states" else str(x)) for x in b.get("palette", [])]
    return _unpack(states, b.get("data"), n)


def _light(arr):
    """Light arrays; vanilla omits an all-15 sky light layer (absent == uniform 15), Pumpkin writes it: both read as None."""
    if arr is None:
        return None
    b = bytes(x & 0xFF for x in arr)
    return None if b == b"\xff" * len(b) else b


def flat_chunk_digest(ch):
    """Normalised content of a chunk: blocks per section, biomes per section, light arrays, block entities, scalars."""
    d = {k: ch.get(k) for k in ("DataVersion", "xPos", "yPos", "zPos", "status")}
    secs = {}
    for sec in ch.get("sections", []):
        y = int(sec.get("Y"))
        secs[y] = (tuple(_section_blocks(sec, "block_states", 4096)), tuple(_section_blocks(sec, "biomes", 64)),
                   _light(sec.get("SkyLight")),
                   bytes(sec["BlockLight"]) if sec.get("BlockLight") is not None else None)
    d["sections"] = secs
    bes = []
    for be in ch.get("block_entities", []):
        # vanilla writes `keepPacked:0b` on every block entity it saves from a loaded chunk; Pumpkin writes it too now (compared)
        bes.append(json.dumps(be, sort_keys=True, default=repr))
    d["block_entities"] = sorted(bes)
    d["isLightOn"] = ch.get("isLightOn")
    return d


def flat_side(kind, workdir, vworld=None):
    import perf
    import vanilla_world
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN", lab.ROOT / "target" / "parity" / "pumpkin"))
    wd = Path(workdir)
    if kind == "vanilla":
        shutil.rmtree(wd, ignore_errors=True)
        props = {"pause-when-empty-seconds": "-1", "view-distance": "4", "simulation-distance": "4", "max-players": "5",
                 "white-list": "false", "level-type": "minecraft:flat", "generate-structures": "false"}
        srv = vanilla_world.Server(wd, e2e_import.SEED, jvm_args=e2e_import.jvm(), extra_props=props)
        srv.port = int(next(l.split("=")[1] for l in (wd / "server.properties").read_text().splitlines() if l.startswith("server-port=")))
        srv.wait_for("Done (", 300)
    else:
        src = wd.parent / "flat_src"
        shutil.rmtree(src, ignore_errors=True)
        src.mkdir(parents=True)
        shutil.copy(vworld / "level.dat", src / "level.dat")
        if (vworld / "data").exists():
            shutil.copytree(vworld / "data", src / "data")
        srv = e2e_import.launch_pumpkin(perf, lab, wd, anvil_chunks=True, world_src=src)
        srv.ready(240)
    try:
        e2e_import.forceload(srv, [FLAT_RECT], 180)
        for c in FLAT_EDITS:
            srv.cmd(c)
            time.sleep(0.2)
        time.sleep(3)
        srv.cmd("save-all flush")
        time.sleep(8)
        e2e_import.drain(srv)
    finally:
        try:
            srv.stop()
        except Exception:  # noqa: BLE001
            pass
    world = wd / "world"
    rd = region_dir(world)
    if rd is None:
        return None, world
    import anvil
    return anvil.read_dimension_chunks(rd), world


def run_flat(out, show):
    """Chunk values (flat-world compare): the same edits on a flat world on both servers, saved, then every forced chunk compared field by field
    (blocks and biomes per section, sky / block light arrays, block entities, scalars)."""
    v, vworld = flat_side("vanilla", out / "flat_vanilla")
    p, _ = flat_side("pumpkin", out / "flat_pumpkin", vworld)
    want = {(0, 0), (0, 1), (1, 0), (1, 1)}
    if not v or not p or not want <= set(v) or not want <= set(p):
        print(f"  flat_chunks: 1 mismatch(es) vanilla {sorted(v or {})[:4]} pumpkin {sorted(p or {})[:4]}")
        return 1
    bad = collections.Counter()
    shown = 0
    for c in sorted(want):
        a, b = flat_chunk_digest(v[c]), flat_chunk_digest(p[c])
        for k in ("DataVersion", "xPos", "yPos", "zPos", "status", "isLightOn", "block_entities"):
            if a[k] != b[k]:
                bad[k] += 1
                if shown < show:
                    shown += 1
                    print(f"    {c} {k}: vanilla={str(a[k])[:200]} pumpkin={str(b[k])[:200]}")
        for y in sorted(set(a["sections"]) | set(b["sections"])):
            sa, sb = a["sections"].get(y), b["sections"].get(y)
            if sa is None or sb is None:
                bad["section_presence"] += 1
                if shown < show:
                    shown += 1
                    print(f"    {c} section {y}: vanilla {'present' if sa else 'absent'} pumpkin {'present' if sb else 'absent'}")
                continue
            for i, name in enumerate(("blocks", "biomes", "sky_light", "block_light")):
                if sa[i] != sb[i]:
                    bad[name] += 1
                    if shown < show:
                        shown += 1
                        if i < 2:
                            diff = [(j, x, z) for j, (x, z) in enumerate(zip(sa[i], sb[i])) if x != z][:3]
                            print(f"    {c} section {y} {name}: {len([1 for x, z in zip(sa[i], sb[i]) if x != z])} cells differ, first {diff}")
                        else:
                            print(f"    {c} section {y} {name}: differs ({'None' if sa[i] is None else len(sa[i])} / {'None' if sb[i] is None else len(sb[i])} bytes)")
    for name in ("status", "blocks", "biomes", "sky_light", "block_light", "block_entities", "section_presence"):
        print(f"  flat_{name}: " + ("ok" if not bad[name] else f"{bad[name]} mismatch(es)") + " (4 chunks)")
    return sum(1 for n in ("status", "blocks", "biomes", "sky_light", "block_light", "block_entities", "section_presence") if bad[n])



# ------------------------------------------------------------------------------------------------ structure pieces (D45 Children)
PIECE_STRUCTURES = {
    "overworld": ["ancient_city", "buried_treasure", "desert_pyramid", "igloo", "jungle_pyramid", "mansion", "mineshaft",
                  "mineshaft_mesa", "monument", "ocean_ruin_cold", "ocean_ruin_warm", "pillager_outpost", "ruined_portal",
                  "ruined_portal_desert", "ruined_portal_jungle", "ruined_portal_swamp", "ruined_portal_mountain",
                  "ruined_portal_ocean", "shipwreck", "shipwreck_beached", "stronghold", "swamp_hut", "trail_ruins",
                  "trial_chambers", "village_plains", "village_desert", "village_savanna", "village_snowy", "village_taiga"],
    "the_nether": ["bastion_remnant", "fortress", "nether_fossil", "ruined_portal_nether"],
    "the_end": ["end_city"],
}
PIECE_ORIGINS = [(0, 0), (4000, -4000)]
PIECE_SEED = int(os.environ.get("L2SAVE_PIECE_SEED", SEED))


def _dim_region_dir(world, dim):
    for d in (Path(world) / "dimensions" / "minecraft" / dim / "region",
              Path(world) / ({"overworld": "region", "the_nether": "DIM-1/region", "the_end": "DIM1/region"}[dim])):
        if d.is_dir() and any(d.glob("r.*.*.mca")):
            return d
    return None


def _console_lines(srv, cmd, rx, timeout=120, tag=None):
    srv.drain()
    srv.cmd(cmd)
    end = time.time() + timeout
    while time.time() < end:
        try:
            line = srv.q.get(timeout=1)
        except Exception:  # noqa: BLE001
            continue
        m = re.search(rx, line)
        if m:
            return m
        if ("Could not find" in line and (tag is None or tag in line)) or "Unknown or incomplete" in line or "Incorrect argument" in line:
            return None
    return None


def _pieces_session(kind, workdir, chunks):
    """One server: (vanilla) locate the structures, force-load every start chunk, save. Returns (located, {dim: chunks})."""
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN", lab.ROOT / "target" / "parity" / "pumpkin"))
    orig = perf.Server._patch_config

    def patch(self, seed, vd, sd, gamemode):
        orig(self, seed, vd, sd, gamemode)
        path = self.dir / "pumpkin.toml"
        text = path.read_text()
        for sec, k, v in (("world.chunk", "type", '"anvil"'), ("world.chunk.compression", "algorithm", '"ZLib"'),
                          ("world.chunk.compression", "level", "6")):
            text = e2e_import.set_toml(text, sec, k, v)
        path.write_text(text)

    perf.Server._patch_config = patch
    try:
        srv = perf.Server(kind, workdir, seed=PIECE_SEED, port=lab.free_port(), vd=2, sd=2)
    finally:
        perf.Server._patch_config = orig
    located = {}
    try:
        srv.ready(300)
        time.sleep(1.0)
        if chunks is None:
            for dim, names in PIECE_STRUCTURES.items():
                for name in names:
                    for ox, oz in PIECE_ORIGINS:
                        m = _console_lines(srv, f"execute in minecraft:{dim} positioned {ox} 64 {oz} run locate structure minecraft:{name}",
                                           rf"nearest minecraft:{re.escape(name)} is at \[(-?\d+), (~|-?\d+), (-?\d+)\]", 90, tag=f"minecraft:{name}")
                        if m:
                            located.setdefault((dim, name), set()).add((int(m.group(1)) >> 4, int(m.group(3)) >> 4))
            chunks = {}
            for (dim, name), cs in located.items():
                chunks.setdefault(dim, set()).update(cs)
        for dim, cs in chunks.items():
            for cx, cz in sorted(cs):
                srv.cmd(f"execute in minecraft:{dim} run forceload add {cx * 16} {cz * 16}")
        time.sleep(3)
        # wait until every start chunk is loaded
        end = time.time() + 900
        pending = {(d, c) for d, cs in chunks.items() for c in cs}
        while pending and time.time() < end:
            srv.drain()
            batch = sorted(pending)[:40]
            for d, (cx, cz) in batch:
                srv.cmd(f"execute in minecraft:{d} if loaded {cx * 16 + 8} 64 {cz * 16 + 8}")
            seen = 0
            t = time.time() + 20
            ok = []
            while seen < len(batch) and time.time() < t:
                try:
                    line = srv.q.get(timeout=1)
                except Exception:  # noqa: BLE001
                    continue
                if "Test passed" in line:
                    ok.append(batch[seen])
                    seen += 1
                elif "Test failed" in line:
                    seen += 1
            pending -= set(ok)
            if pending:
                time.sleep(2)
        srv.cmd("save-all flush")
        time.sleep(8)
        srv.drain()
        srv.cmd("stop")
        srv.p.wait(timeout=180)
    finally:
        try:
            srv.stop()
        except Exception:  # noqa: BLE001
            pass
    import anvil
    out = {}
    for dim in PIECE_STRUCTURES:
        rd = _dim_region_dir(Path(workdir) / "world", dim)
        out[dim] = anvil.read_dimension_chunks(rd) if rd else {}
    return located, out


def _norm_piece(v):
    if isinstance(v, dict):
        return {k: _norm_piece(x) for k, x in v.items()}
    if isinstance(v, list):
        return [_norm_piece(x) for x in v]
    if isinstance(v, float):
        return round(v, 5)
    return v


def run_pieces(out, show):
    """D45: the `Children` of every structure start both servers saved for the same force-loaded start chunks (vanilla locates one start
    of every structure kind per dimension; Pumpkin loads the same chunks), compared as values and in order."""
    located, v = _pieces_session("vanilla", out / "pieces_vanilla", None)
    chunks = {}
    for (dim, name), cs in located.items():
        chunks.setdefault(dim, set()).update(cs)
    _, p = _pieces_session("pumpkin", out / "pieces_pumpkin", chunks)
    kinds = collections.Counter()
    bad = collections.Counter()
    shown = 0
    for dim, cs in chunks.items():
        for c in sorted(cs):
            a, b = v[dim].get(c), p[dim].get(c)
            if not a:
                continue
            sa = (a.get("structures") or {}).get("starts", {})
            sb = ((b or {}).get("structures") or {}).get("starts", {})
            for name, start in sa.items():
                if not start.get("Children"):
                    continue
                kinds[name] += 1
                mine = sb.get(name)
                ca = _norm_piece(start["Children"])
                cb = _norm_piece((mine or {}).get("Children", []))
                if ca == cb:
                    continue
                bad[name] += 1
                if shown < show:
                    shown += 1
                    idx = next((i for i, (x, y) in enumerate(zip(ca, cb)) if x != y), min(len(ca), len(cb)))
                    print(f"    {name} chunk {c} {dim}: {len(ca)} pieces vanilla / {len(cb)} pumpkin, first difference at piece {idx}:")
                    print(f"      vanilla: {json.dumps(ca[idx] if idx < len(ca) else None, default=str)[:700]}")
                    print(f"      pumpkin: {json.dumps(cb[idx] if idx < len(cb) else None, default=str)[:700]}")
    for name in sorted(kinds):
        print(f"  pieces {name}: " + ("ok" if not bad[name] else f"{bad[name]}/{kinds[name]} start(s) differ"))
    print(f"  pieces: {sum(kinds.values())} starts with pieces compared, {sum(bad.values())} differ")
    return {"cases": sum(kinds.values()), "mismatches": sum(bad.values())}


CROSS_RADIUS = int(os.environ.get("L2SAVE_CROSS_RADIUS", "1"))
CROSS_WAVE = int(os.environ.get("L2SAVE_CROSS_WAVE", "12"))
STRUCTURE_LOG_RX = re.compile(r"had no pieces|Unknown structure piece|Failed to load structure|Structure start|StructureStart|"
                              r"Failed to read chunk|structure.*(error|exception|invalid)|Failed to create (structure|piece)", re.I)
# D45 (a): flags a neighbouring chunk sets after the owner chunk left generation (a chest or spawner placed later by Pumpkin) are not in the
# owner's saved pieces; vanilla never regenerates that already generated neighbour, so the flag stays as saved
STALE_FLAGS = ("Chest", "Mob", "hps", "hr", "Witch", "Cat", "placedMainChest", "placedHiddenChest", "placedTrap1", "placedTrap2",
               "hasPlacedChest0", "hasPlacedChest1", "hasPlacedChest2", "hasPlacedChest3")


def _mask_flags(pieces):
    return [{k: v for k, v in p.items() if k not in STALE_FLAGS} if isinstance(p, dict) else p for p in pieces]


def _vanilla_on(world_src, workdir, chunks, locate=()):
    """Vanilla boots on a copy of `world_src`, force-loads the `chunks` ({dim: {(cx, cz)}}) so the structures reach into their
    neighbours, answers `locate` for the structure kinds, saves and stops. Returns (log lines, locate answers, {dim: chunks})."""
    import vanilla_world
    root = Path(workdir)
    shutil.rmtree(root, ignore_errors=True)
    root.mkdir(parents=True)
    shutil.copytree(world_src, root / "world", ignore=shutil.ignore_patterns("session.lock"))
    # the cross-load forces whole waves of structure neighbourhoods: 1.5 GB ended in a GC spiral that never reached `stop`
    os.environ.setdefault("PARITY_XMX", "4096m")
    srv = e2e_import.vanilla(lab, root)

    def drain():
        import queue as _q
        try:
            while True:
                srv.q.get_nowait()
        except _q.Empty:
            pass

    srv.drain = drain
    answers = {}
    try:
        # in waves: every start with its neighbours loaded at once would not fit the server's heap
        todo = [(d, c) for d, cs in chunks.items() for c in sorted(cs)]
        for w in range(0, len(todo), CROSS_WAVE):
            wave = todo[w:w + CROSS_WAVE]
            for dim, (cx, cz) in wave:
                srv.cmd(f"execute in minecraft:{dim} run forceload add {(cx - CROSS_RADIUS) * 16} {(cz - CROSS_RADIUS) * 16} "
                        f"{(cx + CROSS_RADIUS) * 16 + 15} {(cz + CROSS_RADIUS) * 16 + 15}")
            time.sleep(3)
            end = time.time() + 900
            pending = set(wave)
            while pending and time.time() < end:
                batch = sorted(pending)[:40]
                for d, (cx, cz) in batch:
                    srv.cmd(f"execute in minecraft:{d} if loaded {(cx + CROSS_RADIUS) * 16 + 8} 64 {(cz + CROSS_RADIUS) * 16 + 8}")
                seen, ok, t = 0, [], time.time() + 25
                while seen < len(batch) and time.time() < t:
                    try:
                        line = srv.q.get(timeout=1)
                    except Exception:  # noqa: BLE001
                        continue
                    if "Test passed" in line:
                        ok.append(batch[seen])
                        seen += 1
                    elif "Test failed" in line:
                        seen += 1
                pending -= set(ok)
                if pending:
                    time.sleep(3)
            time.sleep(2)
            for dim in chunks:
                srv.cmd(f"execute in minecraft:{dim} run forceload remove all")
            srv.cmd("save-all flush")
            time.sleep(6)
        for dim, name in locate:
            m = _console_lines(srv, f"execute in minecraft:{dim} positioned 0 64 0 run locate structure minecraft:{name}",
                               rf"nearest minecraft:{re.escape(name)} is at \[(-?\d+), (~|-?\d+), (-?\d+)\]", 90, tag=f"minecraft:{name}")
            answers[(dim, name)] = (int(m.group(1)), int(m.group(3))) if m else None
        srv.cmd("save-all flush")
        time.sleep(10)
        srv.cmd("stop")
        srv.p.wait(timeout=240)
    finally:
        try:
            srv.stop()
        except Exception:  # noqa: BLE001
            pass
    import anvil
    out = {}
    for dim in PIECE_STRUCTURES:
        rd = _dim_region_dir(root / "world", dim)
        out[dim] = anvil.read_dimension_chunks(rd) if rd else {}
    return list(srv.log), answers, out


def run_cross(out, show):
    """D45 cross-load: vanilla opens the world Pumpkin saved (starts with their pieces) and the world vanilla saved itself, force-loads the
    chunks around every start so the structures are completed from the saved pieces, and saves again. The pieces vanilla re-saves must
    be the same for both worlds, `locate` must answer the same, and the log must not complain about a structure start (`had no pieces`,
    unknown piece ids)."""
    chunks = {}
    for dim, names in PIECE_STRUCTURES.items():
        pass
    pv = out / "pieces_vanilla" / "world"
    pp = out / "pieces_pumpkin" / "world"
    if not pv.is_dir() or not pp.is_dir():
        print("  cross: no pieces worlds (run the pieces comparison first)")
        return {"cases": 1, "mismatches": 1}
    import anvil
    # the start chunks of the Pumpkin world that carry pieces
    for dim in PIECE_STRUCTURES:
        rd = _dim_region_dir(pp, dim)
        if rd is None:
            continue
        for c, ch in anvil.read_dimension_chunks(rd).items():
            if any(st.get("Children") for st in ((ch.get("structures") or {}).get("starts") or {}).values()):
                chunks.setdefault(dim, set()).add(c)
    locate = [(d, n) for d, names in PIECE_STRUCTURES.items() for n in names]
    logv, ansv, wv = _vanilla_on(pv, out / "cross_vanilla", chunks, locate)
    logp, ansp, wp = _vanilla_on(pp, out / "cross_pumpkin", chunks, locate)
    bad = collections.Counter()
    for tag, log in (("vanilla world", logv), ("pumpkin world", logp)):
        hits = [l.rstrip() for l in log if STRUCTURE_LOG_RX.search(l) and "Caught previously unhandled exception" not in l]
        for l in hits[:show]:
            print(f"    log of vanilla on the {tag}: {l[:300]}")
        bad[f"log {tag}"] += len(hits)
    for k in sorted(set(ansv) | set(ansp)):
        if ansv.get(k) != ansp.get(k):
            bad["locate"] += 1
            print(f"    locate {k}: vanilla world {ansv.get(k)} / pumpkin world {ansp.get(k)}")
    kinds = collections.Counter()
    shown = 0
    for dim, cs in chunks.items():
        for c in sorted(cs):
            a, b = wv[dim].get(c), wp[dim].get(c)
            sa = ((a or {}).get("structures") or {}).get("starts", {})
            sb = ((b or {}).get("structures") or {}).get("starts", {})
            for name, start in sa.items():
                kinds[name] += 1
                ca, cb = _norm_piece(start.get("Children", [])), _norm_piece((sb.get(name) or {}).get("Children", []))
                if ca != cb and _mask_flags(ca) == _mask_flags(cb):
                    bad["stale flags (D45 a)"] += 1
                    continue
                if ca != cb:
                    bad[name] += 1
                    if shown < show:
                        shown += 1
                        idx = next((i for i, (x, y) in enumerate(zip(ca, cb)) if x != y), min(len(ca), len(cb)))
                        print(f"    {name} chunk {c} {dim}: re-saved by vanilla: {len(ca)} / {len(cb)} pieces, first difference at {idx}:")
                        print(f"      native: {json.dumps(ca[idx] if idx < len(ca) else None, default=str)[:500]}")
                        print(f"      loaded: {json.dumps(cb[idx] if idx < len(cb) else None, default=str)[:500]}")
    for name in sorted(kinds):
        print(f"  cross {name}: " + ("ok" if not bad[name] else f"{bad[name]}/{kinds[name]} start(s) differ after vanilla completed them"))
    be = sum(1 for l in logp if "Invalid block entity" in l) - sum(1 for l in logv if "Invalid block entity" in l)
    print(f"  cross: log lines naming structures: {bad['log vanilla world']} on the vanilla world / {bad['log pumpkin world']} on the pumpkin world; "
          f"locate differences: {bad['locate']}; starts differing only in a stale placement flag (D45 a): {bad['stale flags (D45 a)']}; "
          f"block entity errors the Pumpkin world adds (not structure data): {be}")
    mism = bad["locate"] + max(0, bad["log pumpkin world"] - bad["log vanilla world"]) + sum(v for k, v in bad.items() if k.startswith("minecraft:"))
    return {"cases": len(locate) + sum(kinds.values()) + 1, "mismatches": mism}


def run(lab_, fresh=False, show=8):
    out = lab.LOCAL / "l2_save_region"
    out.mkdir(parents=True, exist_ok=True)
    if os.environ.get("L2SAVE_ONLY_PIECES"):
        r = run_pieces(out, show)
        if not os.environ.get("L2SAVE_NO_CROSS"):
            c = run_cross(out, show)
            r = {"cases": r["cases"] + c["cases"], "mismatches": r["mismatches"] + c["mismatches"]}
        return r
    if os.environ.get("L2SAVE_ONLY_CROSS"):
        return run_cross(out, show)
    if os.environ.get("L2SAVE_ONLY_FLAT"):
        n = run_flat(out, show)
        return {"cases": 7, "mismatches": n}
    v = side("vanilla", out / "vanilla")
    p = side("pumpkin", out / "pumpkin")
    if not v or not p:
        print(f"  region_frame: {len(v or {})} vanilla / {len(p or {})} pumpkin chunks (no region files found)")
        return {"cases": 1, "mismatches": 1}
    want = FORCED
    missing = {"vanilla": sorted(want - set(v))[:3], "pumpkin": sorted(want - set(p))[:3]}
    bad = {"region_frame": int(bool(missing["vanilla"] or missing["pumpkin"])), "chunk_scalars": 0, "chunk_schema": 0, "section_schema": 0, "structures": 0}
    print(f"  region_frame: " + ("ok" if not bad["region_frame"] else f"1 mismatch(es) missing vanilla {missing['vanilla']} pumpkin {missing['pumpkin']}")
          + f" ({len(v)} vanilla / {len(p)} pumpkin chunks)")
    common = sorted(set(v) & set(p))
    shown = collections.Counter()
    keyset = collections.Counter()
    for c in common:
        a, b = v[c], p[c]
        for k in ("DataVersion", "status", "xPos", "yPos", "zPos", "isLightOn"):
            if k in ("status", "isLightOn") and c not in FORCED:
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
    # D45: the structure starts (names, start chunk, references) and references of every chunk both servers saved far enough
    order = ["minecraft:empty", "minecraft:structure_starts", "minecraft:structure_references"]
    n_starts = n_refs = 0
    for c in common:
        a, b = v[c], p[c]
        sta, stb = a.get("status"), b.get("status")
        ia = order.index(sta) if sta in order else 99
        ib = order.index(stb) if stb in order else 99
        if ia >= 1 and ib >= 1:
            n_starts += 1
            ka = {n: (x.get("ChunkX"), x.get("ChunkZ"), x.get("references")) for n, x in (a.get("structures") or {}).get("starts", {}).items()}
            kb = {n: (x.get("ChunkX"), x.get("ChunkZ"), x.get("references")) for n, x in (b.get("structures") or {}).get("starts", {}).items()}
            if ka != kb:
                bad["structures"] += 1
                if shown["st"] < show:
                    shown["st"] += 1
                    print(f"    structure starts chunk {c}: vanilla={ka} pumpkin={kb}")
        if ia >= 2 and ib >= 2:
            n_refs += 1
            ra = {n: sorted(x) for n, x in (a.get("structures") or {}).get("References", {}).items()}
            rb = {n: sorted(x) for n, x in (b.get("structures") or {}).get("References", {}).items()}
            if ra != rb:
                bad["structures"] += 1
                if shown["sr"] < show:
                    shown["sr"] += 1
                    print(f"    structure references chunk {c}: vanilla={ra} pumpkin={rb}")
    print("  structures: " + ("ok" if not bad["structures"] else f"{bad['structures']} mismatch(es)") + f" ({n_starts} chunks with starts, {n_refs} with references)")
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
    flat_bad = run_flat(out, show) if not os.environ.get("L2SAVE_NO_FLAT") else 0
    pieces = run_pieces(out, show) if not os.environ.get("L2SAVE_NO_PIECES") else {"cases": 0, "mismatches": 0}
    if not os.environ.get("L2SAVE_NO_PIECES") and not os.environ.get("L2SAVE_NO_CROSS"):
        cross = run_cross(out, show)
        pieces = {"cases": pieces["cases"] + cross["cases"], "mismatches": pieces["mismatches"] + cross["mismatches"]}
    return {"cases": 5 + variants + 7 + pieces["cases"], "mismatches": sum(1 for x in bad.values() if x) + flat_bad + pieces["mismatches"]}
