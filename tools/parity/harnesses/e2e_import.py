"""World import harness (E2EX-06): a world written by the real vanilla 26.3 dedicated server (fixed seed, structures on,
force-loaded area around spawn and around the nearest village) is copied to a scratch dir and loaded by the real
`pumpkin` binary with `[world.chunk] type = "anvil"` (same `world/dimensions/minecraft/overworld/region` layout).

Checks (each counted as cases; a mismatch is a difference between the two servers or a failed expectation):
  (a) load       Pumpkin boots on the imported world and a headless bot joins; the Pumpkin log has no ERROR / panic lines
                 (1 case; the bot must also receive >= 9 chunk packets).
  (b) probes     ~40 block positions sampled from the vanilla region files (surface blocks, some deep blocks, plus control
                 probes that must fail) are asked on BOTH servers with `execute if block x y z <state>` (vanilla is started
                 a second time on its own copy of the world). Same answer on both = same; True on one and False on the
                 other = mismatch; False on both = INCONCLUSIVE (listed, not counted).
  (c) no regen   after `save-all` + `stop`, the block states of the loaded full chunks in Pumpkin's region files equal the
                 vanilla region files they were loaded from (one case per chunk; Pumpkin must not regenerate them).

  (d) entities  (L3, `E2E_IMPORT_EXT=0` skips (d) and (e)) ~14 block entities and ~16 entities (villagers, cats, golems, ... with UUID) sampled from
                 the vanilla region / entity files are read back with `data get block|entity` on BOTH servers (separate boots on copies of the
                 world): the answers must be equal, plus the number of loaded entities of the ten most frequent types.
  (e) simulation (L3) both servers simulate the imported world for `E2E_IMPORT_SIM_TICKS` ticks (default 72000 = one game hour; `random_tick_speed 0`,
                 no weather change, no mob spawning) with `tick sprint`; afterwards stable block entities, entity counts (+-10 percent), the clock
                 and the saved region files (Pumpkin vs vanilla, tolerances in `_is_dynamic_diff` / `_is_sim_diff`, D190) are compared.

Run: python3 tools/parity/parity.py e2e_import      (about 3-4 minutes for (a)..(c), 15-40 more for (d)/(e); the vanilla world is cached, --fresh regenerates)
Env: PUMPKIN_BIN (default target/parity/pumpkin), PARITY_XMX, E2E_IMPORT_SEED, E2E_IMPORT_KEEP=1 (keep scratch dirs).
Scratch: .local/parity/worlds/import-{gen,van2,pump}; result .local/parity/e2e_import/last.json
"""
import importlib.util
import json
import os
import queue
import random
import re
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path

PARITY = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(PARITY / "bot"))
sys.path.insert(0, str(PARITY))
from client import Bot  # noqa: E402
import vanilla_world  # noqa: E402

NAME = "e2e_import"
AREA = "world import: vanilla 26.3 world (structures) loaded by Pumpkin (anvil), block probes, no regeneration on save"

SEED = int(os.environ.get("E2E_IMPORT_SEED", "12345"))
SPAWN_CHUNKS = 4                 # force-load chunks -4..4 around the origin
SAMPLE_CHUNKS = 3                # sample blocks from chunks -3..3 (+ village area)
N_SURFACE, N_DEEP, N_CONTROL = 30, 10, 5
ANSI = re.compile(r"\x1b\[[0-9;]*m")
BAD_LOG = re.compile(r"\bERROR\b|panicked|\bFATAL\b|stack backtrace", re.I)


def _anvil():
    spec = importlib.util.spec_from_file_location("parity_anvil", PARITY / "anvil.py")
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


# ------------------------------------------------------------------------------------------------ server plumbing
def drain(s):
    try:
        while True:
            s.q.get_nowait()
    except queue.Empty:
        pass


def jvm():
    return [f"-Xmx{os.environ.get('PARITY_XMX', '1536m')}", "-XX:+UseG1GC"]


def vanilla(lab, root, port=None):
    """Vanilla dedicated server in `root` (existing world dir kept). No perf.Server: that one wipes the directory."""
    port = port or lab.free_port()
    s = vanilla_world.Server(root, SEED, jvm_args=jvm(), extra_props={
        "pause-when-empty-seconds": "-1", "view-distance": "6", "simulation-distance": "4", "server-port": str(port),
        "max-players": "20", "white-list": "false", "enforce-whitelist": "false", "gamemode": "survival",
        "network-compression-threshold": "256", "enforce-secure-profile": "false", "sync-chunk-writes": "true"})
    s.port = port
    s.wait_for("Done (", 300)
    return s


def set_toml(text, section, key, value):
    """Replace (or add) `key = value` inside [section] of a pumpkin.toml text."""
    lines = text.split("\n")
    start = None
    for i, l in enumerate(lines):
        if l.strip() == f"[{section}]":
            start = i
            break
    if start is None:
        return text.rstrip("\n") + f"\n\n[{section}]\n{key} = {value}\n"
    end = len(lines)
    for j in range(start + 1, len(lines)):
        if lines[j].startswith("["):
            end = j
            break
    for j in range(start + 1, end):
        if re.match(rf"{re.escape(key)}\s*=", lines[j]):
            lines[j] = f"{key} = {value}"
            return "\n".join(lines)
    lines.insert(start + 1, f"{key} = {value}")
    return "\n".join(lines)


def launch_pumpkin(perf, lab, workdir, edits=(), anvil_chunks=False, world_src=None, seed=SEED, vd=6, sd=4):
    """Real `pumpkin` binary in `workdir`: first boot writes the config, patch it (+ `edits` = [(section, key, raw toml
    value)]), optionally put `world_src` in as `world/`, boot again. Returns a perf.Server-compatible object."""
    d = Path(workdir)
    shutil.rmtree(d, ignore_errors=True)
    d.mkdir(parents=True)
    s = perf.Server.__new__(perf.Server)
    s.kind, s.q, s.log, s.dir, s.port = "pumpkin", queue.Queue(), [], d, lab.free_port()
    perf.ensure_fresh_binary()
    if not perf.PUMPKIN_BIN.exists():
        raise SystemExit(f"{perf.PUMPKIN_BIN} missing (build it or set PUMPKIN_BIN)")
    subprocess.run([str(perf.PUMPKIN_BIN)], cwd=d, input="stop\n", capture_output=True, text=True, timeout=120)
    shutil.rmtree(d / "world", ignore_errors=True)
    s._patch_config(seed, vd, sd, "survival")
    path = d / "pumpkin.toml"
    text = path.read_text()
    if anvil_chunks:
        text = set_toml(text, "world.chunk", "type", '"anvil"')
        text = set_toml(text, "world.chunk.compression", "algorithm", '"ZLib"')
        text = set_toml(text, "world.chunk.compression", "level", "6")
    for sec, k, v in edits:
        text = set_toml(text, sec, k, v)
    path.write_text(text)
    if world_src:
        shutil.copytree(world_src, d / "world", ignore=shutil.ignore_patterns("session.lock"))
    s.p = subprocess.Popen([str(perf.PUMPKIN_BIN)], cwd=d, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                           stderr=subprocess.STDOUT, text=True, bufsize=1)
    threading.Thread(target=s._pump, daemon=True).start()
    return s


def loaded(s, pts, timeout=20):
    drain(s)
    for x, y, z in pts:
        s.cmd(f"execute if loaded {x} {y} {z}")
    ok = n = 0
    end = time.time() + timeout
    while n < len(pts) and time.time() < end:
        try:
            l = s.q.get(timeout=1)
        except queue.Empty:
            continue
        if "Test passed" in l:
            ok += 1
            n += 1
        elif "Test failed" in l:
            n += 1
    return n == len(pts) and ok == n


def forceload(s, rects, timeout=300):
    for x1, z1, x2, z2 in rects:
        s.cmd(f"forceload add {x1} {z1} {x2} {z2}")
    pts = []
    for x1, z1, x2, z2 in rects:
        pts += [(x1 + 4, 64, z1 + 4), (x2 - 4, 64, z2 - 4), ((x1 + x2) // 2, 64, (z1 + z2) // 2)]
    end = time.time() + timeout
    while time.time() < end:
        if loaded(s, pts):
            return True
        time.sleep(0.5)
    return False


def probe(s, x, y, z, state, timeout=6):
    """`execute if block` -> True / False / None (no answer or command error)."""
    drain(s)
    s.cmd(f"execute if block {x} {y} {z} {state}")
    end = time.time() + timeout
    while time.time() < end:
        try:
            l = s.q.get(timeout=0.5)
        except queue.Empty:
            continue
        if "Test passed" in l:
            return True
        if "Test failed" in l:
            return False
        if re.search(r"unknown or incomplete|Incorrect argument|Unknown|Expected|Invalid|error", l, re.I):
            return None
    return None


def wait_line(s, rx, timeout):
    end = time.time() + timeout
    while time.time() < end:
        try:
            l = s.q.get(timeout=1)
        except queue.Empty:
            continue
        m = re.search(rx, l)
        if m:
            return m
    return None


# ------------------------------------------------------------------------------------------------ vanilla world generation
def generate_world(lab, root, fresh):
    """-> (world dir, extra chunk rects (blocks) around the located village or [], located text)"""
    world = root / "world"
    marker = root / ".done"
    if marker.exists() and not fresh:
        info = json.loads(marker.read_text())
        return world, [tuple(r) for r in info["rects"]], info["locate"]
    shutil.rmtree(root, ignore_errors=True)
    s = vanilla(lab, root)
    rects, located = [], "not located"
    try:
        r = SPAWN_CHUNKS * 16
        rects.append((-r, -r, r + 15, r + 15))
        drain(s)
        s.cmd("locate structure minecraft:village_plains")
        m = wait_line(s, r"\[(-?\d+), ~, (-?\d+)\]|Could not find", 90)
        if m and m.group(1) is not None:
            vx, vz = int(m.group(1)), int(m.group(2))
            located = f"village_plains at {vx},{vz}"
            if max(abs(vx), abs(vz)) <= 1500:
                cx, cz = vx // 16, vz // 16
                rects.append(((cx - 3) * 16, (cz - 3) * 16, (cx + 3) * 16 + 15, (cz + 3) * 16 + 15))
        if not forceload(s, rects, timeout=420):
            raise TimeoutError("vanilla: forced chunks not loaded")
        time.sleep(3)
        drain(s)
        s.cmd("save-all flush")
        if not wait_line(s, r"Saved the game|Saved the world", 180):
            raise TimeoutError("vanilla: save-all flush gave no answer")
    finally:
        s.stop()
    marker.write_text(json.dumps({"rects": rects, "locate": located}))
    return world, rects, located


# ------------------------------------------------------------------------------------------------ sampling / comparison
def region_dir(world):
    for p in (Path(world) / "dimensions" / "minecraft" / "overworld" / "region", Path(world) / "region"):
        if p.exists():
            return p
    return Path(world) / "dimensions" / "minecraft" / "overworld" / "region"


def is_full(ch):
    return str(ch.get("Status", "")).endswith("full")


def blocks_of(anvil, ch):
    out = {}
    for sec in ch.get("sections", []):
        out[int(sec["Y"])] = anvil.section_blocks(sec) or ["minecraft:air"] * 4096
    return out


def candidate_chunks(chunks, rects):
    cand = {c for c, ch in chunks.items() if is_full(ch) and abs(c[0]) <= SAMPLE_CHUNKS and abs(c[1]) <= SAMPLE_CHUNKS}
    for x1, z1, x2, z2 in rects[1:]:
        cand |= {c for c, ch in chunks.items() if is_full(ch) and x1 // 16 <= c[0] <= x2 // 16 and z1 // 16 <= c[1] <= z2 // 16}
    return sorted(cand)


def pick_samples(anvil, chunks, cand):
    rng = random.Random(0xE2E6)
    cache = {}

    def blk(c):
        if c not in cache:
            cache[c] = blocks_of(anvil, chunks[c])
        return cache[c]

    skip = ("water", "lava", "air", "bubble")
    out, tries = [], 0
    while len([o for o in out if o[0] == "surface"]) < N_SURFACE and tries < 2000:
        tries += 1
        c = rng.choice(cand)
        x, z = rng.randrange(16), rng.randrange(16)
        secs = blk(c)
        for y in sorted(secs, reverse=True):
            hit = None
            for yy in range(15, -1, -1):
                st = secs[y][yy * 256 + z * 16 + x]
                if not st.endswith("air"):
                    hit = (y * 16 + yy, st)
                    break
            if hit:
                if not any(k in hit[1] for k in skip):
                    out.append(("surface", c[0] * 16 + x, hit[0], c[1] * 16 + z, hit[1]))
                break
    tries = 0
    while len([o for o in out if o[0] == "deep"]) < N_DEEP and tries < 5000:
        tries += 1
        c = rng.choice(cand)
        secs = blk(c)
        y = rng.choice(sorted(secs))
        i = rng.randrange(4096)
        st = secs[y][i]
        if st.endswith("air") or any(k in st for k in skip):
            continue
        out.append(("deep", c[0] * 16 + i % 16, y * 16 + i // 256, c[1] * 16 + (i // 16) % 16, st))
    for k in range(N_CONTROL):
        base = out[k * 3]
        out.append(("control", base[1], base[2], base[3], "minecraft:barrier"))
    return out


GROWTH = ("minecraft:kelp", "minecraft:kelp_plant", "minecraft:cave_vines", "minecraft:cave_vines_plant")
GROWTH_NEIGHBOURS = GROWTH + ("minecraft:water", "minecraft:air", "minecraft:cave_air")


def _is_growth_diff(x, y):
    """A kelp / cave vines column that a server grew by one block (random tick) while it held the world."""
    bx, by = x.split("[")[0], y.split("[")[0]
    return bx in GROWTH_NEIGHBOURS and by in GROWTH_NEIGHBOURS and (bx in GROWTH or by in GROWTH)


DYNAMIC_FLUIDS = ("minecraft:water", "minecraft:lava")
DYNAMIC_PLANTS = GROWTH + ("minecraft:vine", "minecraft:glow_lichen")
GRASS_DIRT = ("minecraft:grass_block", "minecraft:dirt")
FALLING = ("minecraft:sand", "minecraft:red_sand", "minecraft:gravel")
FALLING_LANDS = ("minecraft:air", "minecraft:short_grass", "minecraft:tall_grass", "minecraft:fern", "minecraft:large_fern", "minecraft:dead_bush", "minecraft:snow")


def _is_dynamic_diff(x, y):
    """World simulation the server ran while it held the imported world (it is not regeneration, vanilla does the same on its own
    copy): scheduled/random fluid ticks flowing water or lava into air/plants, kelp / cave vines / vine growth by random tick, grass
    spreading over / dying to dirt. A regenerated chunk would differ by thousands of blocks of every other kind."""
    bx, by = x.split("[")[0], y.split("[")[0]
    if bx in DYNAMIC_FLUIDS or by in DYNAMIC_FLUIDS:
        return True
    if _is_growth_diff(x, y) or bx in DYNAMIC_PLANTS or by in DYNAMIC_PLANTS:
        return True
    if bx == by and bx.endswith(("_door", "_fence_gate", "_trapdoor")):
        return True      # a villager opened / closed a door while the world was loaded (state differs by `open` / `powered` only)
    if (bx in FALLING and by in FALLING_LANDS) or (by in FALLING and bx in FALLING_LANDS):
        return True      # a floating sand/gravel block of the generated terrain falls once the world is simulated and lands on (replaces) a plant or air
    return bx in GRASS_DIRT and by in GRASS_DIRT


def compare_regions(anvil, ref_dir, got_dir, cand, growth_ok=False, dynamic_ok=False, extra=None):
    """-> (cases, mismatches, detail list); one case per candidate chunk. `extra(a, b)` = more tolerated (world simulation) pairs."""
    ref = anvil.read_dimension_chunks(ref_dir)
    tolerated = [0]
    try:
        got = anvil.read_dimension_chunks(got_dir)
    except Exception as e:  # noqa: BLE001
        return len(cand), len(cand), [f"cannot read Pumpkin regions {got_dir}: {type(e).__name__}: {e}"]
    bad = []
    for c in cand:
        if c not in got:
            bad.append(f"chunk {c}: missing in Pumpkin region files")
            continue
        a, b = blocks_of(anvil, ref[c]), blocks_of(anvil, got[c])
        n = 0
        examples = []
        for y in sorted(set(a) | set(b)):
            sa = a.get(y) or ["minecraft:air"] * 4096
            sb = b.get(y) or ["minecraft:air"] * 4096
            if sa != sb:
                for i in range(4096):
                    if sa[i] != sb[i]:
                        if growth_ok and _is_growth_diff(sa[i], sb[i]):
                            continue
                        if dynamic_ok and _is_dynamic_diff(sa[i], sb[i]):
                            tolerated[0] += 1
                            continue
                        if extra is not None and extra(sa[i], sb[i]):
                            tolerated[0] += 1
                            continue
                        n += 1
                        if len(examples) < 6:      # section y, index = (y*16 + z)*16 + x
                            examples.append(f"({c[0] * 16 + (i & 15)},{y * 16 + (i >> 8)},{c[1] * 16 + ((i >> 4) & 15)}) {sa[i]} / {sb[i]}")
        if n:
            bad.append(f"chunk {c}: {n} block states differ (Status vanilla {ref[c].get('Status')} / pumpkin {got[c].get('Status')}); "
                       f"first (ref / got): " + "; ".join(examples))
    if dynamic_ok:
        bad.append(f"NOTE {tolerated[0]} block states differ by world simulation only (fluid flow, plant growth, grass/dirt): tolerated")
        return len(cand), len([b for b in bad if not b.startswith("NOTE ")]), bad
    return len(cand), len(bad), bad


# ------------------------------------------------------------------------------------------------ E2EX-06 whole scope (L3)
# (d) entities and block entities of the imported world read back through commands on BOTH servers, (e) the same world simulated
# for SIM_TICKS ticks on both servers, then entity counts, stable block entities, the day time and the saved region files compared.
# Switched off with E2E_IMPORT_EXT=0 (then only (a)..(c) run, which is the L2 evidence).
EXT = os.environ.get("E2E_IMPORT_EXT", "1") != "0"
SIM_TICKS = int(os.environ.get("E2E_IMPORT_SIM_TICKS", "72000"))     # 72000 = one game hour; 864000 = twelve hours
N_BE, N_ENT, N_TYPES = 14, 16, 10
ENT_KEYS = {
    "minecraft:villager": ("VillagerData", "Xp", "Offers", "Health", "Age", "Tags"),
    "minecraft:iron_golem": ("PlayerCreated", "Health", "Tags"),
    "minecraft:cat": ("variant", "CollarColor", "Health", "Age"),
    "*": ("Health", "Age", "Tags", "CustomName", "PersistenceRequired"),
}
STABLE_BE = ("minecraft:chest", "minecraft:trapped_chest", "minecraft:barrel", "minecraft:lectern", "minecraft:sign",
             "minecraft:hanging_sign", "minecraft:banner", "minecraft:brewing_stand", "minecraft:decorated_pot")
UUID_RX = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}")
# villagers farm, sleep and compost while the world runs; weather / cold biomes freeze and snow (not random-tick driven): D190
SIM_BLOCKS = ("minecraft:wheat", "minecraft:carrots", "minecraft:potatoes", "minecraft:beetroots", "minecraft:farmland",
              "minecraft:composter", "minecraft:snow", "minecraft:ice", "minecraft:powder_snow", "minecraft:hay_block")


def _is_sim_diff(x, y):
    bx, by = x.split("[")[0], y.split("[")[0]
    if bx == by and bx.endswith("_bed"):
        return True          # `occupied` flag of a bed a villager slept in
    if bx == by and bx in ("minecraft:bee_nest", "minecraft:beehive"):
        return True          # `honey_level`: bees entering / leaving at slightly different ticks after the load (D190)
    if any(n.endswith(("_amethyst_bud", "amethyst_cluster")) for n in (bx, by)):
        return True          # random-tick growth during the first ticks after the load, before `random_tick_speed 0` (D190)
    return bx in SIM_BLOCKS or by in SIM_BLOCKS


def _console(s, cmd, settle=0.5):
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import server_ops as so
    return UUID_RX.sub("<uuid>", " | ".join(so.console(s, cmd, settle))).strip()


def _age_close(key, a, b):
    """`Age` counts ticks: the entity ticked a different number of times between the world load and this probe on the two servers
    (start-up jitter, D190); equal within 200 ticks is the same answer."""
    if key.startswith("be minecraft:beehive") and a and b:
        # `ticks_in_hive` counts ticks since the load: same start-up jitter as `Age`
        n = lambda t: re.sub(r"ticks_in_hive: \d+", "ticks_in_hive: N", t)  # noqa: E731
        return n(a) == n(b)
    if not key.endswith(" Age") or not a or not b:
        return False
    ma, mb = re.search(r"(-?\d+)\s*$", a), re.search(r"(-?\d+)\s*$", b)
    return bool(ma and mb and abs(int(ma.group(1)) - int(mb.group(1))) <= 200)


def _num(s, cmd):
    m = re.search(r"(-?\d+)", _console(s, cmd))
    return int(m.group(1)) if m else None


def entities_dir(world):
    for p in (Path(world) / "dimensions" / "minecraft" / "overworld" / "entities", Path(world) / "entities"):
        if p.exists():
            return p
    return None


def pick_ext_samples(anvil, world, chunks, cand, rects):
    """-> (block entities [(id,x,y,z)], entities [(id, uuid ints)], entity types [id], file counts {id: n}) from the vanilla files."""
    rng = random.Random(0xE2E7)
    candset = set(cand)
    by_id = {}
    for c in cand:
        for be in chunks[c].get("block_entities", []) or []:
            by_id.setdefault(be.get("id"), []).append((be.get("id"), int(be["x"]), int(be["y"]), int(be["z"])))
    bes = []
    while len(bes) < N_BE and any(by_id.values()):
        for i in sorted(by_id):
            if by_id[i] and len(bes) < N_BE:
                bes.append(by_id[i].pop(rng.randrange(len(by_id[i]))))
    ents_by, counts = {}, {}
    ed = entities_dir(world)
    if ed is not None:
        for c, ch in sorted(anvil.read_dimension_chunks(ed).items()):
            if c not in candset:
                continue
            for e in ch.get("Entities", []) or []:
                i = e.get("id")
                if i in ("minecraft:item", "minecraft:experience_orb", "minecraft:arrow") or "UUID" not in e:
                    continue
                counts[i] = counts.get(i, 0) + 1
                ents_by.setdefault(i, []).append((i, tuple(int(v) for v in e["UUID"])))
    ents = []
    while len(ents) < N_ENT and any(ents_by.values()):
        for i in sorted(ents_by):
            if ents_by[i] and len(ents) < N_ENT:
                ents.append(ents_by[i].pop(rng.randrange(len(ents_by[i]))))
    types = [t for t, _ in sorted(counts.items(), key=lambda kv: (-kv[1], kv[0]))[:N_TYPES]]
    return bes, ents, types, counts


_EXT_RECTS = []


def ext_probe(s, bes, ents, types, stable_only=False):
    out = {}
    for id_, x, y, z in bes:
        if stable_only and id_ not in STABLE_BE:
            continue
        out[f"be {id_} {x} {y} {z}"] = _console(s, f"data get block {x} {y} {z}")
    if not stable_only:
        for id_, uu in ents:
            sel = f"@e[type={id_},nbt={{UUID:[I;{','.join(str(v) for v in uu)}]}},limit=1]"
            for k in ENT_KEYS.get(id_, ENT_KEYS["*"]):
                out[f"ent {id_} {','.join(str(v) for v in uu)} {k}"] = _console(s, f"data get entity {sel} {k}")
    for t in types:
        # only entities inside the forced rectangles (the files cover those chunks; vanilla also loads entities of border chunks)
        total = 0
        for (x1, z1, x2, z2) in _EXT_RECTS:
            s.cmd(f"execute store result score #n l2n if entity @e[type={t},x={x1},y=-64,z={z1},dx={x2 - x1},dy=400,dz={z2 - z1}]")
            time.sleep(0.2)
            m = re.search(r"(-?\d+)", _console(s, "scoreboard players get #n l2n"))
            total += int(m.group(1)) if m else 0
        out[f"count {t}"] = f"#n has {total}"
    return out


def sprint(s, ticks, timeout=3600):
    """`tick sprint` and wait until `tick query` no longer reports a sprint (the same wait as l2_e2e.sprint_wait)."""
    s.cmd(f"tick sprint {ticks}")
    time.sleep(1.5)
    end = time.time() + timeout
    while time.time() < end:
        time.sleep(2.0)
        drain(s)
        s.cmd("tick query")
        time.sleep(1.0)
        txt = "".join(list(s.q.queue)).lower()
        if "sprinting" not in txt and "running" in txt:
            return True
    return False


def ext_session(perf, lab, kind, root, world, rects, bes, ents, types):
    """One server of `kind` on a copy of the vanilla world: probes before, `SIM_TICKS` of simulation, probes after, save, stop."""
    _EXT_RECTS[:] = rects
    shutil.rmtree(root, ignore_errors=True)
    root.mkdir(parents=True)
    if kind == "vanilla":
        shutil.copytree(world, root / "world", ignore=shutil.ignore_patterns("session.lock"))
        s = vanilla(lab, root)
    else:
        s = launch_pumpkin(perf, lab, root, anvil_chunks=True, world_src=world)
        s.ready(timeout=240)
    out = {}
    try:
        out["forceload"] = forceload(s, rects, 300)
        for c in ("gamerule random_tick_speed 0", "gamerule advance_weather false", "gamerule spawn_mobs false",
                  "scoreboard objectives add l2n dummy"):
            s.cmd(c)
        time.sleep(1.0)
        out["before"] = ext_probe(s, bes, ents, types)
        out["daytime0"] = _num(s, "time query minecraft:day")
        out["gametime0"] = _num(s, "time query gametime")
        out["sprint_done"] = sprint(s, SIM_TICKS)
        out["daytime1"] = _num(s, "time query minecraft:day")
        out["gametime1"] = _num(s, "time query gametime")
        out["after"] = ext_probe(s, bes, ents, types, stable_only=True)
        drain(s)
        s.cmd("save-all flush" if kind == "vanilla" else "save-all")
        wait_line(s, r"Saved the game|Saved the world" if kind == "vanilla" else r"[Ss]av", 600)
        time.sleep(3)
    finally:
        s.stop()
    out["bad_log"] = [ANSI.sub("", l).strip() for l in s.log if BAD_LOG.search(ANSI.sub("", l))][:20] if kind == "pumpkin" else []
    return out


def run_extended(perf, lab, anvil, world, rects, chunks, cand, wroot, show):
    """-> (cases, mismatches, report). One case per probe answer / entity count / region chunk, plus clock and load checks."""
    bes, ents, types, counts = pick_ext_samples(anvil, world, chunks, cand, rects)
    report = {"be_samples": len(bes), "entity_samples": len(ents), "entity_types": types, "file_entity_counts": counts,
              "sim_ticks": SIM_TICKS}
    cases = mism = 0
    print(f"[e2e_import] (d) samples from the vanilla files: {len(bes)} block entities, {len(ents)} entities, types {types}")
    if len(bes) < 5 or len(ents) < 5:
        print("[e2e_import] (d) MISMATCH: too few block entities / entities in the sampled area to be evidence (scenario flaw)")
        return 1, 1, report
    res = {}
    for kind in ("vanilla", "pumpkin"):
        t0 = time.time()
        try:
            res[kind] = ext_session(perf, lab, kind, wroot / f"import-ext-{kind}", world, rects, bes, ents, types)
        except Exception as e:  # noqa: BLE001
            res[kind] = {"_failure": f"{type(e).__name__}: {str(e)[:300]}"}
        print(f"[e2e_import] ext {kind} done in {time.time() - t0:.0f}s", flush=True)
    v, p = res["vanilla"], res["pumpkin"]
    report["ext"] = {k: {kk: vv for kk, vv in r.items()} for k, r in res.items()}
    if "_failure" in v or "_failure" in p:
        print(f"[e2e_import] (d) FAILURE vanilla={v.get('_failure')} pumpkin={p.get('_failure')}")
        return 1, 1, report
    rows = []
    same = diff = 0
    for k in sorted(v["before"]):
        cases += 1
        if v["before"][k] == p["before"].get(k, "<absent>") or _age_close(k, v["before"][k], p["before"].get(k)):
            same += 1
        else:
            diff += 1
            mism += 1
            rows.append(f"DIFF {k}\n      vanilla: {v['before'][k][:300]}\n      pumpkin: {str(p['before'].get(k))[:300]}")
    print(f"[e2e_import] (d) block entities / entities / entity counts read back on both servers: {same} same, {diff} DIFF")
    for r in rows[:show]:
        print(f"    {r}")
    for flag, who, r in (("forceload", "vanilla", v), ("forceload", "pumpkin", p), ("sprint_done", "vanilla", v), ("sprint_done", "pumpkin", p)):
        cases += 1
        if not r.get(flag):
            mism += 1
            print(f"[e2e_import] (e) MISMATCH: {who} {flag} is {r.get(flag)}")
    cases += 1
    if p["bad_log"]:
        mism += 1
        print(f"[e2e_import] (e) MISMATCH: {len(p['bad_log'])} ERROR/panic lines in Pumpkin during the simulation: {p['bad_log'][:3]}")
    # clocks: the simulated time passes equally (a few ticks of start-up jitter)
    for key in ("daytime", "gametime"):
        cases += 1
        dv = None if v.get(key + "1") is None else v[key + "1"] - v[key + "0"]
        dp = None if p.get(key + "1") is None else p[key + "1"] - p[key + "0"]
        ok = dv is not None and dp is not None and abs(dv - dp) <= 40
        print(f"[e2e_import] (e) {key} advance: vanilla {dv} pumpkin {dp}: {'ok' if ok else 'MISMATCH'}")
        mism += 0 if ok else 1
    same = diff = 0
    rows = []
    for k in sorted(v["after"]):
        cases += 1
        a, b = v["after"][k], p["after"].get(k, "<absent>")
        if k.startswith("count "):
            na, nb = re.search(r"(-?\d+)", a or ""), re.search(r"(-?\d+)", b or "")
            ok = bool(na and nb) and abs(int(na.group(1)) - int(nb.group(1))) <= max(2, int(0.1 * int(na.group(1))))
        else:
            ok = a == b
        if ok:
            same += 1
        else:
            diff += 1
            mism += 1
            rows.append(f"DIFF {k}\n      vanilla: {a[:300]}\n      pumpkin: {str(b)[:300]}")
    print(f"[e2e_import] (e) after {SIM_TICKS} ticks: stable block entities and entity counts (+-10%): {same} same, {diff} DIFF")
    for r in rows[:show]:
        print(f"    {r}")
    n, bad, detail = compare_regions(anvil, region_dir(wroot / "import-ext-vanilla" / "world"), region_dir(wroot / "import-ext-pumpkin" / "world"),
                                     cand, dynamic_ok=True, extra=_is_sim_diff)
    cases += n
    mism += bad
    print(f"[e2e_import] (e) region files after {SIM_TICKS} simulated ticks, Pumpkin vs vanilla: {n} chunks, {bad} differ beyond simulation noise")
    for d in detail[:show]:
        print(f"    {d[:700]}")
    report["sim_region_diffs"] = detail
    if not os.environ.get("E2E_IMPORT_KEEP"):
        for kind in ("vanilla", "pumpkin"):
            shutil.rmtree(wroot / f"import-ext-{kind}", ignore_errors=True)
    return cases, mism, report


# ------------------------------------------------------------------------------------------------ harness entry
def run(lab, fresh=False, show=8):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN") or str(lab.ROOT / "target" / "parity" / "pumpkin"))
    anvil = _anvil()
    try:
        anvil.set_defaults(lab.run_oracle("BlockDefaults", lab.LOCAL / "empty.txt").splitlines())
    except SystemExit:
        pass
    out = lab.LOCAL / "e2e_import"
    out.mkdir(parents=True, exist_ok=True)
    wroot = lab.LOCAL / "worlds"
    cases = mism = 0
    report = {"seed": SEED}
    t0 = time.time()

    gen_root = wroot / "import-gen"
    world, rects, located = generate_world(lab, gen_root, fresh)
    report["located"] = located
    print(f"[e2e_import] vanilla world ready in {time.time() - t0:.0f}s ({located}; rects {rects})", flush=True)
    ref_region = region_dir(world)
    chunks = anvil.read_dimension_chunks(ref_region)
    cand = candidate_chunks(chunks, rects)
    report["vanilla_chunks"], report["full_candidates"] = len(chunks), len(cand)
    if len(cand) < 20:
        print(f"[e2e_import] FAILURE: only {len(cand)} full vanilla chunks in the sampled area ({len(chunks)} chunks saved)")
        return {"cases": 1, "mismatches": 1}
    samples = pick_samples(anvil, chunks, cand)
    report["samples"] = len(samples)

    # ---- vanilla re-load of its own world (answers to the same probes)
    van_dir = wroot / "import-van2"
    shutil.rmtree(van_dir, ignore_errors=True)
    van_dir.mkdir(parents=True)
    shutil.copytree(world, van_dir / "world", ignore=shutil.ignore_patterns("session.lock"))
    vs = vanilla(lab, van_dir)
    try:
        report["vanilla_forceload"] = forceload(vs, rects, 240)
        v_ans = [probe(vs, x, y, z, st) for _, x, y, z, st in samples]
    finally:
        vs.stop()

    # ---- Pumpkin on a copy
    pump_dir = wroot / "import-pump"
    ps = launch_pumpkin(perf, lab, pump_dir, anvil_chunks=True, world_src=world)
    p_ans, bot_info, errors = [], {}, []
    try:
        ps.ready(timeout=240)
        report["pumpkin_forceload"] = forceload(ps, rects, 240)
        p_ans = [probe(ps, x, y, z, st) for _, x, y, z, st in samples]
        try:
            b = Bot("ImportBot").connect("127.0.0.1", ps.port, timeout=90)
            time.sleep(3)
            bot_info = {"joined": True, "chunk_packets": sum(1 for e in b.log if e[1] == "level_chunk_with_light"),
                        "pos": b.pos, "closed": b.closed}
            b.close()
        except Exception as e:  # noqa: BLE001
            bot_info = {"joined": False, "error": f"{type(e).__name__}: {e}"}
        drain(ps)
        ps.cmd("save-all")
        wait_line(ps, r"[Ss]av", 60)
        time.sleep(3)
    finally:
        ps.stop()
    bad_lines = [ANSI.sub("", l).strip() for l in ps.log if BAD_LOG.search(ANSI.sub("", l))]
    report["bot"] = bot_info
    report["pumpkin_bad_log_lines"] = bad_lines[:40]

    # ---- (a) load
    cases += 1
    a_ok = bot_info.get("joined") and bot_info.get("chunk_packets", 0) >= 9 and not bad_lines
    print(f"[e2e_import] (a) load: bot {bot_info}; {len(bad_lines)} ERROR/panic log lines in Pumpkin: {'ok' if a_ok else 'MISMATCH'}")
    for l in bad_lines[:show]:
        print(f"    pumpkin log: {l[:240]}")
    mism += 0 if a_ok else 1

    # ---- (b) probes
    same = diff = incon = 0
    rows = []
    for (kind, x, y, z, st), va, pa in zip(samples, v_ans, p_ans):
        cases += 1
        expect = kind != "control"
        if va == pa and va == expect:
            same += 1
        elif va == pa:
            incon += 1
            rows.append(f"INCONCLUSIVE {kind} {x} {y} {z} {st}: both {va}")
        else:
            diff += 1
            mism += 1
            rows.append(f"DIFF {kind} {x} {y} {z} {st}: vanilla {va} pumpkin {pa}")
    print(f"[e2e_import] (b) block probes: {len(samples)} (surface {N_SURFACE}, deep {N_DEEP}, control {N_CONTROL}): "
          f"{same} same, {diff} DIFF, {incon} inconclusive")
    for r in rows[:show]:
        print(f"    {r[:260]}")
    report["probe_rows"] = rows

    # ---- (c) no regeneration
    n, bad, detail = compare_regions(anvil, ref_region, region_dir(pump_dir / "world"), cand, dynamic_ok=True)
    cases += n
    mism += bad
    print(f"[e2e_import] (c) Pumpkin region files after save vs vanilla: {n} chunks, {bad} changed/missing")
    for d in detail[:show]:
        print(f"    {d[:260]}")
    report["region_diffs"] = detail

    if EXT:
        c2, m2, rep = run_extended(perf, lab, anvil, world, rects, chunks, cand, wroot, show)
        cases += c2
        mism += m2
        report["ext_report"] = rep

    report["time_s"] = int(time.time() - t0)
    (out / "last.json").write_text(json.dumps(report, indent=1, default=str))
    if not os.environ.get("E2E_IMPORT_KEEP"):
        shutil.rmtree(van_dir, ignore_errors=True)
    return {"cases": cases, "mismatches": mism}
