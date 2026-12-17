"""Chunk blending harness (WORLD-07): old-terrain edges blended into newly generated neighbours.

Vanilla marks a chunk as 'old terrain' with the chunk NBT compound `blending_data` (BlendingData.Packed.CODEC:
`min_section` int, `max_section` int, optional `heights` float list; the vanilla serializer writes min=-4, max=20 for the
overworld = minSectionY, maxSectionY+1). When vanilla generates a NEW chunk with such chunks nearby
(`Blender.of(WorldGenRegion)`), the terrain height / density / biomes at the seam are blended towards the old chunk.

Procedure (all with the real vanilla 26.3 server and the real `pumpkin` binary, anvil format):
  1. vanilla generates chunks 0..11 x 0..11 (fixed seed), save, `forceload remove all`, stop (cached; --fresh redoes).
  2. Two edited copies of that world are built by rewriting the region files with tools/parity-local NBT code:
       blend   chunks x 0..5 (full ones) get `blending_data {min_section:-4, max_section:20}`; chunks x >= 6 are deleted
       control chunks x >= 6 deleted, no marker (the new chunks are generated next to ordinary full chunks)
     (entity/poi region files are removed in both copies; the western chunks keep their blocks unchanged)
  3. vanilla and Pumpkin each start on a copy of `blend` and of `control`, force-load chunks 6..11 x 0..11 (generated NEW,
     next to the old west chunks), save, stop => 4 runs.
  4. Reports (cases counted):
       - blending effect on vanilla (blend vs control blocks differ at all; if not, the harness itself is invalid)  1 case
       - blending effect on Pumpkin (Pumpkin blend vs Pumpkin control blocks differ)                                 1 case
       - edge smoothing: for the first generated column (chunk x=6, local x=0, 192 z columns) the terrain height
         |h(6,0,z) - h(5,15,z)| against the old neighbour column: mean per run; Pumpkin blend must be below Pumpkin
         control iff vanilla blend is below vanilla control, and |pumpkin_blend - vanilla_blend| <= BLEND_STEP_TOL (1.5) 2 cases
       - per chunk x 6..8 (the blended band) x z 0..11 (36 chunks): Pumpkin-vs-vanilla differing block states in the
         blend runs and in the control runs; mismatch when the blend diff exceeds the control diff by more than
         BLEND_EXCESS_TOL (128, see the constant) blocks (Pumpkin worldgen without blending already differs from vanilla in places).
Terrain height = topmost block that is not air / liquid / leaves / log / plant-like (a proxy for the WG heightmaps, which
full chunks do not save).

Run: python3 tools/parity/parity.py world07_blending     (several minutes; base world cached, --fresh regenerates)
Env: PUMPKIN_BIN, PARITY_XMX, BLEND_SEED (12345), BLEND_KEEP=1 keep scratch dirs, BLEND_STEP_TOL, BLEND_EXCESS_TOL,
BLEND_ONLY_FEATURES (trace aid, see the constant; the verdicts are meaningless with it).
Scratch: .local/parity/worlds/blend-*; result .local/parity/world07_blending/last.json
"""
import json
import os
import shutil
import struct
import sys
import time
import zlib
from pathlib import Path

PARITY = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(PARITY))
sys.path.insert(0, str(PARITY / "harnesses"))
import e2e_import as E  # noqa: E402  (helpers: set_toml, launch_pumpkin, forceload, wait_line, drain, region_dir, blocks_of)
import nbt as N  # noqa: E402  (tag-preserving reader; we add a writer below)
import vanilla_world  # noqa: E402

NAME = "world07_blending"
AREA = "chunk blending: old-terrain (blending_data) edges smoothed into newly generated neighbours, vanilla vs Pumpkin"

SEED = int(os.environ.get("BLEND_SEED", "12345"))
AREA_CHUNKS = 12                  # chunks 0..11 on x and z
OLD_MAX_X = 5                     # chunks x 0..5 are 'old'; x >= 6 are generated afresh
BAND_X = (6, 7, 8)
STEP_TOL = float(os.environ.get("BLEND_STEP_TOL", "1.5"))
# 128 = two lush-cave clay pools. Measured (BLEND_REPEAT=1, two vanilla runs of the same blend world): vanilla differs from
# itself by 2083 raw / 130 shape blocks in the band (worst chunk 29), the control by 39 / 0: blending makes the decoration
# overlap order of the new chunks non-deterministic. One pool feature that exists on one side only is ~70-80 water/air
# shape blocks (chunks (6,5)/(6,7): moss/clay/deepslate pool floor + water vs air, no terrain, aquifer or carver difference).
EXCESS_TOL = int(os.environ.get("BLEND_EXCESS_TOL", "128"))
# Trace aid: only these placed features (comma list) run in the NEW chunks, on both servers (vanilla: no-op datapack in
# the world copy, Pumpkin: PUMPKIN_PARITY_ONLY_FEATURES); a name that matches nothing (e.g. "none") gives terrain only.
# The cached base world (the old chunks) is never affected.
ONLY_FEATURES = os.environ.get("BLEND_ONLY_FEATURES", "")
DETAIL_CHUNKS = int(os.environ.get("BLEND_DETAIL_CHUNKS", "6"))   # worst chunks that get a per-block-kind / y / x breakdown
MIN_SECTION, MAX_SECTION = -4, 20          # what vanilla BlendingData.pack() writes for the overworld


# ------------------------------------------------------------------------------------------------ NBT writer
def _wstr(s):
    b = s.encode("utf-8", "surrogatepass")
    return struct.pack(">H", len(b)) + b


def _wpayload(t, v):
    """Inverse of nbt._payload (tagged representation: floats/doubles are raw bits)."""
    if t == 1:
        return struct.pack(">b", v)
    if t == 2:
        return struct.pack(">h", v)
    if t == 3:
        return struct.pack(">i", v)
    if t == 4:
        return struct.pack(">q", v)
    if t == 5:
        return struct.pack(">I", v)
    if t == 6:
        return struct.pack(">Q", v)
    if t == 7:
        return struct.pack(">i", len(v)) + bytes(v)
    if t == 8:
        return _wstr(v)
    if t == 9:
        et, items = v
        return struct.pack(">bi", et, len(items)) + b"".join(_wpayload(et, x[1]) for x in items)
    if t == 10:
        out = []
        for k, (tt, vv) in v.items():
            out.append(struct.pack(">b", tt) + _wstr(k) + _wpayload(tt, vv))
        out.append(b"\x00")
        return b"".join(out)
    if t == 11:
        return struct.pack(">i", len(v)) + struct.pack(f">{len(v)}i", *v)
    if t == 12:
        return struct.pack(">i", len(v)) + struct.pack(f">{len(v)}q", *v)
    raise ValueError(f"tag {t}")


def parse_chunk(raw):
    """Named-root chunk bytes -> (root name, compound dict name -> (tag, value))."""
    if raw[0] != 10:
        raise ValueError("root is not a compound")
    n = struct.unpack_from(">H", raw, 1)[0]
    name = raw[3:3 + n].decode("utf-8", "surrogatepass")
    d, end = N._payload(10, raw, 3 + n)
    if end != len(raw):
        raise ValueError(f"trailing {len(raw) - end} bytes")
    return name, d


def serialize_chunk(name, d):
    return b"\x0a" + _wstr(name) + _wpayload(10, d)


# ------------------------------------------------------------------------------------------------ region files
def read_raw_region(path):
    """-> {index: (decompressed nbt bytes, timestamp)}"""
    data = Path(path).read_bytes()
    out = {}
    for i in range(1024):
        loc = struct.unpack_from(">I", data, i * 4)[0]
        off, cnt = loc >> 8, loc & 0xFF
        if off == 0 or cnt == 0:
            continue
        pos = off * 4096
        length = struct.unpack_from(">I", data, pos)[0]
        comp = data[pos + 4]
        raw = data[pos + 5:pos + 4 + length]
        if comp == 2:
            raw = zlib.decompress(raw)
        elif comp == 1:
            import gzip
            raw = gzip.decompress(raw)
        elif comp == 3:
            pass
        elif comp == 4:
            import lz4.frame
            raw = lz4.frame.decompress(raw)
        else:
            raise ValueError(f"{path}: compression {comp}")
        out[i] = (raw, struct.unpack_from(">I", data, 4096 + i * 4)[0])
    return out


def write_raw_region(path, chunks):
    """chunks {index: (nbt bytes, timestamp)} -> zlib-compressed .mca (sector-aligned, sequential)."""
    head_loc = bytearray(4096)
    head_ts = bytearray(4096)
    body = bytearray()
    sector = 2
    for i in sorted(chunks):
        raw, ts = chunks[i]
        comp = zlib.compress(raw, 6)
        rec = struct.pack(">IB", len(comp) + 1, 2) + comp
        nsec = (len(rec) + 4095) // 4096
        rec += b"\x00" * (nsec * 4096 - len(rec))
        struct.pack_into(">I", head_loc, i * 4, (sector << 8) | nsec)
        struct.pack_into(">I", head_ts, i * 4, ts)
        body += rec
        sector += nsec
    Path(path).write_bytes(bytes(head_loc) + bytes(head_ts) + bytes(body))


def build_world(src_world, dst_world, mark):
    """Copy src_world to dst_world; chunks x >= 6 are deleted; when `mark`, full chunks 0..5 x 0..11 get blending_data.
    -> stats dict"""
    shutil.rmtree(dst_world, ignore_errors=True)
    shutil.copytree(src_world, dst_world, ignore=shutil.ignore_patterns("session.lock"))
    dim = Path(dst_world) / "dimensions" / "minecraft" / "overworld"
    for sub in ("entities", "poi"):
        shutil.rmtree(dim / sub, ignore_errors=True)
    stats = {"marked": 0, "deleted": 0, "kept": 0, "roundtrip_bad": 0}
    for f in sorted((dim / "region").glob("r.*.*.mca")):
        parts = f.stem.split(".")
        rx, rz = int(parts[1]), int(parts[2])
        keep = {}
        for i, (raw, ts) in read_raw_region(f).items():
            cx, cz = rx * 32 + i % 32, rz * 32 + i // 32
            if cx > OLD_MAX_X:
                stats["deleted"] += 1
                continue
            stats["kept"] += 1
            if mark and 0 <= cx <= OLD_MAX_X and 0 <= cz < AREA_CHUNKS:
                name, d = parse_chunk(raw)
                if serialize_chunk(name, d) != raw:
                    stats["roundtrip_bad"] += 1
                if d.get("status", d.get("Status", (8, "")))[1].endswith("full"):
                    d["blending_data"] = (10, {"min_section": (3, MIN_SECTION), "max_section": (3, MAX_SECTION)})
                    raw = serialize_chunk(name, d)
                    stats["marked"] += 1
            keep[i] = (raw, ts)
        write_raw_region(f, keep)
    return stats


# ------------------------------------------------------------------------------------------------ servers
def vanilla(lab, root, only_features=""):
    s = vanilla_world.Server(root, SEED, jvm_args=E.jvm(), only_features=only_features, extra_props={
        "pause-when-empty-seconds": "-1", "view-distance": "6", "simulation-distance": "4", "server-port": str(lab.free_port()),
        "max-players": "20", "white-list": "false", "enforce-whitelist": "false", "gamemode": "survival",
        "network-compression-threshold": "256", "enforce-secure-profile": "false", "sync-chunk-writes": "true"})
    s.wait_for("Done (", 300)
    return s


def full_chunks(anvil, region, want):
    try:
        ch = anvil.read_dimension_chunks(region)
    except Exception:  # noqa: BLE001  (file being written)
        return set(), {}
    return {c for c in want if c in ch and E.is_full(ch[c])}, ch


def generate_base(lab, fresh):
    import anvil
    root = lab.LOCAL / "worlds" / "blend-gen"
    marker = root / ".done"
    if marker.exists() and not fresh:
        return root / "world"
    shutil.rmtree(root, ignore_errors=True)
    s = vanilla(lab, root)
    want = {(x, z) for x in range(AREA_CHUNKS) for z in range(AREA_CHUNKS)}
    region = E.region_dir(root / "world")
    try:
        if not E.forceload(s, [(0, 0, AREA_CHUNKS * 16 - 1, AREA_CHUNKS * 16 - 1)], timeout=600):
            raise TimeoutError("vanilla: forced chunks not loaded")
        end = time.time() + 600
        while time.time() < end:
            time.sleep(3)
            E.drain(s)
            s.cmd("save-all flush")
            if not E.wait_line(s, r"Saved the game|Saved the world", 180):
                raise TimeoutError("vanilla: save-all flush gave no answer")
            have, _ = full_chunks(anvil, region, want)
            if have == want:
                break
        else:
            raise TimeoutError(f"vanilla generated {len(have)}/{len(want)} chunks")
        s.cmd("forceload remove all")      # the forced-chunk list is saved with the world: the copies must not reload it
        time.sleep(3)
        E.drain(s)
        s.cmd("save-all flush")
        E.wait_line(s, r"Saved the game|Saved the world", 180)
    finally:
        s.stop()
    marker.write_text(json.dumps({"seed": SEED}))
    return root / "world"


def east_rect():
    return (OLD_MAX_X + 1) * 16, 0, AREA_CHUNKS * 16 - 1, AREA_CHUNKS * 16 - 1


def east_want():
    return {(x, z) for x in range(OLD_MAX_X + 1, AREA_CHUNKS) for z in range(AREA_CHUNKS)}


def run_server(lab, perf, anvil, kind, name, world_copy, wroot):
    """Start `kind` ('vanilla'|'pumpkin') on a copy of world_copy, force-load the east chunks (generated new), save, stop.
    -> (region dir, diagnostics dict)"""
    root = wroot / f"blend-{name}"
    diag = {"run": name, "kind": kind}
    want = east_want()
    t0 = time.time()
    if kind == "vanilla":
        shutil.rmtree(root, ignore_errors=True)
        root.mkdir(parents=True)
        shutil.copytree(world_copy, root / "world", ignore=shutil.ignore_patterns("session.lock"))
        s = vanilla(lab, root, ONLY_FEATURES)
        flush = "save-all flush"
    else:
        if ONLY_FEATURES:
            os.environ["PUMPKIN_PARITY_ONLY_FEATURES"] = ONLY_FEATURES
        s = E.launch_pumpkin(perf, lab, root, anvil_chunks=True, world_src=world_copy, seed=SEED)
        s.ready(timeout=240)
        flush = "save-all"
    region = E.region_dir(root / "world")
    try:
        diag["forceload"] = E.forceload(s, [east_rect()], timeout=900)
        end = time.time() + 900
        have = set()
        while time.time() < end:
            time.sleep(4)
            E.drain(s)
            s.cmd(flush)
            E.wait_line(s, r"Saved the game|Saved the world|[Ss]av", 120)
            time.sleep(1)
            have, _ = full_chunks(anvil, region, want)
            if have == want:
                break
        diag["east_full"] = f"{len(have)}/{len(want)}"
    finally:
        s.stop()
    diag["time_s"] = int(time.time() - t0)
    if kind == "pumpkin":
        bad = [E.ANSI.sub("", l).strip() for l in s.log if E.BAD_LOG.search(E.ANSI.sub("", l))]
        diag["bad_log_lines"] = bad[:20]
    print(f"[world07] run {name}: {diag}", flush=True)
    return region, diag


# ------------------------------------------------------------------------------------------------ analysis
NOT_TERRAIN = ("air", "water", "lava", "leaves", "_log", "_wood", "vine", "bush", "flower", "fern", "short_grass",
               "tall_grass", "mushroom", "kelp", "seagrass", "cactus", "sugar_cane", "bamboo", "lily_pad", "dandelion",
               "poppy", "tulip", "orchid", "allium", "azure_bluet", "cornflower", "lilac", "rose", "peony", "fire",
               "torch", "dead_bush", "sweet_berry", "ice", "bubble")
NOT_TERRAIN_EXACT = ("minecraft:snow",)


def is_terrain(st):
    base = st.split("[", 1)[0]
    if base in NOT_TERRAIN_EXACT:
        return False
    if base in ("minecraft:blue_ice", "minecraft:packed_ice") or base.endswith("_block") or base.endswith("stone"):
        return True
    return not any(k in base for k in NOT_TERRAIN)


def column_height(blocks, lx, lz):
    """topmost terrain block y of one chunk column (blocks = {section y: 4096 states}); None if no block"""
    for sy in sorted(blocks, reverse=True):
        sec = blocks[sy]
        for yy in range(15, -1, -1):
            if is_terrain(sec[yy * 256 + lz * 16 + lx]):
                return sy * 16 + yy
    return None


def chunk_blocks(anvil, chunks, cache, c):
    if c not in cache:
        cache[c] = E.blocks_of(anvil, chunks[c]) if c in chunks else None
    return cache[c]


def edge_steps(anvil, chunks, old_chunks):
    """per z column 0..191: (h(chunk 6, local x 0), h(chunk 5, local x 15)); old side read from the unmodified old chunks"""
    cache, ocache, out = {}, {}, []
    for z in range(AREA_CHUNKS * 16):
        cz, lz = divmod(z, 16)
        nb = chunk_blocks(anvil, chunks, cache, (OLD_MAX_X + 1, cz))
        ob = chunk_blocks(anvil, old_chunks, ocache, (OLD_MAX_X, cz))
        if nb is None or ob is None:
            out.append(None)
            continue
        hn, ho = column_height(nb, 0, lz), column_height(ob, 15, lz)
        out.append(None if hn is None or ho is None else (hn, ho))
    return out


def mean_step(steps):
    v = [abs(a - b) for a, b in (s for s in steps if s)]
    return (sum(v) / len(v)) if v else float("nan"), len(v)


EMPTY_KEYS = ("lichen", "dripleaf", "azalea", "blossom", "roots", "carpet", "_vein", "web", "_bud", "cluster", "candle",
              "sapling", "rail", "dripstone_cluster", "sculk_vein", "glow_berries", "cave_vines")
WATERISH_KEYS = ("bubble_column", "kelp", "seagrass")
_SHAPE_CACHE = {}


def shape_class(st):
    """terrain shape class of a block state: S solid, W water (incl. water plants), L lava, E empty (air, plants, vines).
    Ore / stone-variant / lush-cave decoration swaps (granite <-> andesite, moss <-> deepslate, clay pools ...) stay in
    one class: they come from features whose cross-chunk overlap order is not deterministic even in vanilla, while the
    solid / fluid / empty layout is what the density, aquifer and carver code decide."""
    c = _SHAPE_CACHE.get(st)
    if c is not None:
        return c
    base = st.split("[", 1)[0].replace("minecraft:", "")
    if base in ("air", "cave_air", "void_air"):
        c = "E"
    elif base == "lava":
        c = "L"
    elif base == "water" or any(k in base for k in WATERISH_KEYS):
        c = "W"
    elif any(k in base for k in EMPTY_KEYS):
        c = "E"
    else:
        c = "S" if is_terrain("minecraft:" + base) else "E"
    _SHAPE_CACHE[st] = c
    return c


def count_diff(anvil, a_chunks, b_chunks, c, shape=False):
    """differing block states of chunk c (shape=True: differing terrain shape classes, see shape_class);
    None when missing on one side"""
    if c not in a_chunks or c not in b_chunks:
        return None
    a, b = E.blocks_of(anvil, a_chunks[c]), E.blocks_of(anvil, b_chunks[c])
    n = 0
    for y in set(a) | set(b):
        sa = a.get(y) or ["minecraft:air"] * 4096
        sb = b.get(y) or ["minecraft:air"] * 4096
        if sa != sb:
            if shape:
                n += sum(1 for i in range(4096) if sa[i] != sb[i] and shape_class(sa[i]) != shape_class(sb[i]))
            else:
                n += sum(1 for i in range(4096) if sa[i] != sb[i])
    return n


def diff_detail(anvil, a_chunks, b_chunks, c):
    """what differs in chunk c (a = vanilla, b = Pumpkin): Counter of (vanilla block, pumpkin block) without properties,
    Counter of y (16-block bands) and Counter of x (chunk local, 4-block bands); None when missing on one side"""
    from collections import Counter
    if c not in a_chunks or c not in b_chunks:
        return None
    a, b = E.blocks_of(anvil, a_chunks[c]), E.blocks_of(anvil, b_chunks[c])
    kinds, ybands, xbands = Counter(), Counter(), Counter()
    for sy in set(a) | set(b):
        sa = a.get(sy) or ["minecraft:air"] * 4096
        sb = b.get(sy) or ["minecraft:air"] * 4096
        if sa == sb:
            continue
        for i in range(4096):
            if sa[i] != sb[i]:
                kinds[(sa[i].split("[", 1)[0].replace("minecraft:", ""), sb[i].split("[", 1)[0].replace("minecraft:", ""))] += 1
                ybands[sy * 16] += 1
                xbands[((i % 16) // 4) * 4] += 1
    return kinds, ybands, xbands


def print_detail(anvil, chunks, c, tag, top=6):
    d = diff_detail(anvil, chunks["vanilla-" + tag], chunks["pumpkin-" + tag], c)
    if d is None:
        return None
    kinds, ybands, xbands = d
    print(f"      {tag:7s} vanilla->pumpkin " + ", ".join(f"{k[0]}->{k[1]} {n}" for k, n in kinds.most_common(top)))
    print(f"      {tag:7s} by y band " + " ".join(f"{y}:{n}" for y, n in sorted(ybands.items())) +
          " | by local x band " + " ".join(f"{x}:{n}" for x, n in sorted(xbands.items())))
    return {"kinds": [(list(k), n) for k, n in kinds.most_common(12)], "y": dict(sorted(ybands.items())),
            "x": dict(sorted(xbands.items()))}


def total_diff(anvil, a_chunks, b_chunks, chunks_list):
    tot, missing = 0, 0
    for c in chunks_list:
        n = count_diff(anvil, a_chunks, b_chunks, c)
        if n is None:
            missing += 1
        else:
            tot += n
    return tot, missing


# ------------------------------------------------------------------------------------------------ harness entry
def run(lab, fresh=False, show=8):
    import perf
    import anvil
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN") or str(lab.ROOT / "target" / "parity" / "pumpkin"))
    try:
        anvil.set_defaults(lab.run_oracle("BlockDefaults", lab.LOCAL / "empty.txt").splitlines())
    except SystemExit:
        pass
    out = lab.LOCAL / "world07_blending"
    out.mkdir(parents=True, exist_ok=True)
    wroot = lab.LOCAL / "worlds"
    t0 = time.time()
    report = {"seed": SEED, "step_tol": STEP_TOL, "excess_tol": EXCESS_TOL}
    cases = mism = 0

    base = generate_base(lab, fresh)
    print(f"[world07] base vanilla world ready in {time.time() - t0:.0f}s", flush=True)
    base_region = E.region_dir(base)
    base_chunks = anvil.read_dimension_chunks(base_region)
    old_chunks = {c: ch for c, ch in base_chunks.items() if c[0] <= OLD_MAX_X}
    n_full = sum(1 for x in range(AREA_CHUNKS) for z in range(AREA_CHUNKS) if (x, z) in base_chunks and E.is_full(base_chunks[(x, z)]))
    if n_full < AREA_CHUNKS * AREA_CHUNKS:
        print(f"[world07] FAILURE: base world has only {n_full}/{AREA_CHUNKS ** 2} full chunks in 0..11 x 0..11")
        return {"cases": 1, "mismatches": 1}

    # ---- the two edited worlds
    copies = {}
    for tag, mark in (("blend", True), ("control", False)):
        dst = wroot / f"blend-src-{tag}" / "world"
        st = build_world(base, dst, mark)
        copies[tag] = dst
        report[f"build_{tag}"] = st
        print(f"[world07] built {tag} world: {st}", flush=True)
    if report["build_blend"]["marked"] == 0:
        print("[world07] FAILURE: no full west chunk was marked with blending_data")
        return {"cases": 1, "mismatches": 1}
    if report["build_blend"]["roundtrip_bad"]:
        print(f"[world07] WARNING: {report['build_blend']['roundtrip_bad']} chunks did not re-serialize byte-identically "
              f"(NBT writer: check list/array tags)")

    # ---- the four runs
    regions, diags = {}, []
    for kind in ("vanilla", "pumpkin"):
        for tag in ("blend", "control"):
            name = f"{kind}-{tag}"
            regions[name], d = run_server(lab, perf, anvil, kind, name, copies[tag], wroot)
            diags.append(d)
    if os.environ.get("BLEND_REPEAT"):
        # diagnostic: a second vanilla run per world, to quantify vanilla's own run-to-run variation (D3)
        for tag in ("blend", "control"):
            name = f"vanilla2-{tag}"
            regions[name], d = run_server(lab, perf, anvil, "vanilla", name, copies[tag], wroot)
            diags.append(d)
    report["runs"] = diags
    chunks = {}
    for name, rd in regions.items():
        try:
            chunks[name] = anvil.read_dimension_chunks(rd)
        except Exception as e:  # noqa: BLE001
            chunks[name] = {}
            print(f"[world07] cannot read {name} regions: {type(e).__name__}: {e}")
    new_chunks = sorted(east_want())

    # ---- (1)/(2) blending effect inside each server (blend run vs control run, same server)
    effect = {}
    for kind in ("vanilla", "pumpkin"):
        tot, miss = total_diff(anvil, chunks[f"{kind}-blend"], chunks[f"{kind}-control"], new_chunks)
        by_x = {}
        for c in new_chunks:
            n = count_diff(anvil, chunks[f"{kind}-blend"], chunks[f"{kind}-control"], c)
            if n:
                by_x[c[0]] = by_x.get(c[0], 0) + n
        effect[kind] = {"differing_blocks": tot, "missing_chunks": miss, "by_chunk_x": dict(sorted(by_x.items()))}
        cases += 1
        bad = tot == 0
        mism += 1 if bad else 0
        print(f"[world07] blending effect on {kind} (blend run vs control run, new chunks): {tot} differing blocks, "
              f"{miss} chunks missing, by chunk x {effect[kind]['by_chunk_x']}: "
              f"{'MISMATCH (no blending effect' + (' - harness invalid' if kind == 'vanilla' else '') + ')' if bad else 'ok'}")
    report["effect"] = effect

    # ---- (3) edge smoothing at the seam
    steps = {n: edge_steps(anvil, chunks[n], old_chunks) for n in chunks}
    mean = {n: mean_step(s) for n, s in steps.items()}
    report["edge_mean_step"] = {n: {"mean_abs": m, "columns": k} for n, (m, k) in mean.items()}
    for n, (m, k) in mean.items():
        print(f"[world07] seam |h(chunk 6,x=0) - h(chunk 5,x=15)| {n}: mean {m:.2f} over {k} columns")
    first = [(z, steps["vanilla-blend"][z], steps["vanilla-control"][z], steps["pumpkin-blend"][z], steps["pumpkin-control"][z])
             for z in range(min(AREA_CHUNKS * 16, 12))]
    for z, vb, vc, pb, pc in first:
        print(f"    z={z}: (new,old) vanilla blend {vb} control {vc}; pumpkin blend {pb} control {pc}")
    vb, vc = mean["vanilla-blend"][0], mean["vanilla-control"][0]
    pb, pc = mean["pumpkin-blend"][0], mean["pumpkin-control"][0]
    cases += 1
    smooth_v = vb < vc
    smooth_p = pb < pc
    ok = (smooth_v == smooth_p) and smooth_v
    mism += 0 if ok else 1
    print(f"[world07] smoothing: vanilla blend {vb:.2f} vs control {vc:.2f} ({'smoothed' if smooth_v else 'NOT smoothed'}); "
          f"pumpkin blend {pb:.2f} vs control {pc:.2f} ({'smoothed' if smooth_p else 'NOT smoothed'}): "
          f"{'ok' if ok else 'MISMATCH'}")
    cases += 1
    close = abs(pb - vb) <= STEP_TOL
    mism += 0 if close else 1
    print(f"[world07] blended seam step pumpkin {pb:.2f} vs vanilla {vb:.2f} (tolerance {STEP_TOL}): {'ok' if close else 'MISMATCH'}")

    # ---- (4) per chunk of the blended band: Pumpkin vs vanilla
    rows = []
    for x in BAND_X:
        for z in range(AREA_CHUNKS):
            c = (x, z)
            nb = count_diff(anvil, chunks["vanilla-blend"], chunks["pumpkin-blend"], c)
            nc = count_diff(anvil, chunks["vanilla-control"], chunks["pumpkin-control"], c)
            sb = count_diff(anvil, chunks["vanilla-blend"], chunks["pumpkin-blend"], c, shape=True)
            sc = count_diff(anvil, chunks["vanilla-control"], chunks["pumpkin-control"], c, shape=True)
            cases += 1
            if nb is None or nc is None:
                mism += 1
                rows.append({"chunk": c, "blend": nb, "control": nc, "verdict": "MISSING"})
                continue
            # verdict on the terrain shape (solid / water / lava / empty); the raw block diff is order-noisy
            bad = sb - sc > EXCESS_TOL
            mism += 1 if bad else 0
            rows.append({"chunk": c, "blend": nb, "control": nc, "shape_blend": sb, "shape_control": sc,
                         "excess": sb - sc, "verdict": "MISMATCH" if bad else "ok"})
    report["band"] = rows
    for x in BAND_X:
        rs = [r for r in rows if r["chunk"][0] == x and r.get("blend") is not None and r.get("control") is not None]
        print(f"[world07] band chunk x={x}: pumpkin-vs-vanilla differing blocks, blend runs {sum(r['blend'] for r in rs)} / "
              f"control runs {sum(r['control'] for r in rs)} over {len(rs)} chunks")
    badrows = [r for r in rows if r["verdict"] != "ok"]
    print(f"[world07] per-chunk: {len(rows)} chunks, {len(badrows)} with blend shape diff > control shape diff + "
          f"{EXCESS_TOL} (or missing); raw block diffs: blend {sum(r['blend'] for r in rows if r.get('blend') is not None)} "
          f"control {sum(r['control'] for r in rows if r.get('control') is not None)}")
    for r in badrows[:show]:
        print(f"    chunk {r['chunk']}: shape blend {r.get('shape_blend')} control {r.get('shape_control')} "
              f"(raw blend {r['blend']} control {r['control']}) {r['verdict']}")
    # what the excess consists of (block kinds, height bands, distance from the seam): the hint to the divergence
    for r in sorted(badrows, key=lambda r: -(r.get("excess") or 0))[:DETAIL_CHUNKS]:
        c = tuple(r["chunk"])
        print(f"    detail chunk {c}:")
        r["detail"] = {tag: print_detail(anvil, chunks, c, tag) for tag in ("blend", "control")}

    if os.environ.get("BLEND_REPEAT"):
        for tag in ("blend", "control"):
            a, b = chunks["vanilla-" + tag], chunks["vanilla2-" + tag]
            sh = {(x, z): count_diff(anvil, a, b, (x, z), shape=True) for x in BAND_X for z in range(AREA_CHUNKS)}
            raw = {(x, z): count_diff(anvil, a, b, (x, z)) for x in BAND_X for z in range(AREA_CHUNKS)}
            worst = sorted(sh.items(), key=lambda kv: -(kv[1] or 0))[:6]
            print(f"[world07] vanilla run-to-run {tag}: raw diff total {sum(v or 0 for v in raw.values())}, "
                  f"shape diff total {sum(v or 0 for v in sh.values())}, worst chunks (shape) {worst}")
            report[f"vanilla_repeat_{tag}"] = {"shape": {str(k): v for k, v in sh.items()}, "raw": {str(k): v for k, v in raw.items()}}
    report["time_s"] = int(time.time() - t0)
    (out / "last.json").write_text(json.dumps(report, indent=1, default=str))
    if not os.environ.get("BLEND_KEEP"):
        for tag in ("blend", "control"):
            shutil.rmtree(wroot / f"blend-src-{tag}", ignore_errors=True)
        for kind in ("vanilla", "pumpkin"):
            for tag in ("blend", "control"):
                shutil.rmtree(wroot / f"blend-{kind}-{tag}", ignore_errors=True)
    return {"cases": cases, "mismatches": mism}
