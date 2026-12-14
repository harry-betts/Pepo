"""ENTITY-06 deterministic spawn gates: is a spawn of mob type T at position P legal, for every mob type x environment?

Vanilla: `oracle/SpawnRulesOracle.java` boots the real dedicated server in-process (flat world, frozen), builds each
environment with `/setblock ... strict` (the same commands run on Pumpkin), waits for the light engine and calls the real
`SpawnPlacements.isSpawnPositionOk` and `SpawnPlacements.checkSpawnRules` with a scripted RandomSource that returns the
lowest (mode `z`) or highest (mode `m`) value for every draw and logs every draw (`i<bound>`, `f`, `B`...).
Pumpkin: `pumpkin-parity spawn_rules` runs the same script on an in-process Pumpkin server and calls
`check_spawn_rules` / `spawn_placement_ok` with the same scripted draws (`entity::spawn_rand`). Compared per line:
placement-ok flag, rule result and the draw log (so the number, order and bounds of the random draws match too), plus the
light diagnostics (`E` lines: sky light, block light, max local raw brightness, sky darken, thundering, difficulty).

Env: SPAWN_BLOCKS_ONLY=comma list of block names (subset of the floor blocks), SPAWN_STAGES=comma list of stages (default `core`; `all` runs every stage), SPAWN_SHOW=n mismatching groups shown,
SPAWN_STATES_LIMIT=n limit the block-state sweep. Stages: floor feet head fluid light reasons ypos time biome natural states.
"""
import collections
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "spawn_rules"
AREA = "natural spawning: SpawnPlacements.checkSpawnRules / isSpawnPositionOk per mob type x environment"

ROOT = lab.ROOT
OX, OZ = 8, 8
ROOF_DY = 4
FLAT = {"level-type": "minecraft:flat", "generate-structures": "false",
        "generator-settings": '{"layers":[{"block":"minecraft:stone","height":1}],"biome":"minecraft:plains","structure_overrides":[]}'}

REPS = ["zombie", "skeleton", "creeper", "spider", "enderman", "husk", "stray", "drowned", "slime", "magma_cube", "blaze",
        "ghast", "piglin", "zombified_piglin", "hoglin", "strider", "cow", "sheep", "pig", "chicken", "rabbit", "wolf",
        "fox", "ocelot", "parrot", "polar_bear", "turtle", "frog", "goat", "camel", "axolotl", "bat", "cod", "squid",
        "glow_squid", "dolphin", "tropical_fish", "guardian", "silverfish", "endermite", "witch", "pillager",
        "mooshroom", "armadillo", "skeleton_horse", "horse", "nautilus", "zombie_horse"]


def entity_ids():
    d = json.loads((ROOT / "assets" / "entities.json").read_text())
    return sorted("minecraft:" + k for k in d)


class Script:
    def __init__(self):
        self.lines = []
        self.cur = {}          # (x,y,z) -> state currently placed (non-air)
        self.roof = False
        self.oy = 100
        self.count = 0

    def add(self, s):
        self.lines.append(s)

    def set_origin_y(self, y):
        self.oy = y

    def apply(self, cells):
        """Make the world around the origin equal to `cells` ({(x,y,z): state}) with the minimal set of commands."""
        for pos, st in list(self.cur.items()):
            if pos not in cells:
                self.add(f"cmd setblock {pos[0]} {pos[1]} {pos[2]} minecraft:air strict")
                del self.cur[pos]
        for pos, st in cells.items():
            if self.cur.get(pos) != st:
                self.add(f"cmd setblock {pos[0]} {pos[1]} {pos[2]} {st} strict")
                self.cur[pos] = st

    def set_roof(self, on):
        if on != self.roof:
            blk = "minecraft:stone" if on else "minecraft:air"
            y = self.oy + ROOF_DY
            self.add(f"cmd fill {OX - 24} {y} {OZ - 24} {OX + 24} {y} {OZ + 24} {blk}")
            self.roof = on

    def settings(self, difficulty="hard", tod=18000, weather="clear", wait=2):
        self.add(f"cmd difficulty {difficulty}")
        self.add(f"cmd time set {tod}")
        self.add(f"cmd weather {weather}")
        self.add(f"tick {wait}")

    def env(self, name, cells, reasons=("natural",), modes=("z", "m"), mob=False):
        """cells are relative to the origin."""
        oy = self.oy
        absolute = {(OX + dx, oy + dy, OZ + dz): st for (dx, dy, dz), st in cells.items()}
        self.apply(absolute)
        self.add("light")
        self.add(f"env {OX} {oy} {OZ} {name}")
        if mob:
            self.add(f"qm {OX} {oy} {OZ}")
        for r in reasons:
            for m in modes:
                self.add(f"qa {OX} {oy} {OZ} {r} {m}")
                self.count += 1


def short(state):
    return state.replace("minecraft:", "")


def all_states(work):
    """Every block state string (vanilla registry order), cached per jar by a dump run of the oracle."""
    cache = lab.LOCAL / "spawn_rules" / f"states-{lab.jar_id()[:12]}.json"
    if cache.exists():
        return json.loads(cache.read_text())
    sys.exit("block-state list missing; run the harness once (it dumps the list on the first oracle run)")


def blocks_default():
    """Default-state strings of all blocks from the committed block registry (names only; properties are default)."""
    d = json.loads((ROOT / "assets" / "blocks.json").read_text())
    return ["minecraft:" + b["name"] for b in d["blocks"]]


# ------------------------------------------------------------------ stages
AIRISH = {"minecraft:air", "minecraft:cave_air", "minecraft:void_air"}


def stage_floor(s, blocks, reps=False):
    s.settings("hard", 18000)
    s.set_roof(False)
    for b in blocks:
        s.env("floor=" + short(b), {(0, -1, 0): b}, mob=True)
    s.apply({})


def stage_feet(s, blocks):
    s.settings("hard", 18000)
    s.set_roof(False)
    for b in blocks:
        s.env("feet=" + short(b), {(0, -1, 0): "minecraft:stone", (0, 0, 0): b})
    s.apply({})


def stage_head(s, blocks):
    s.settings("hard", 18000)
    s.set_roof(False)
    for b in blocks:
        s.env("head=" + short(b), {(0, -1, 0): "minecraft:stone", (0, 1, 0): b})
    s.apply({})


def stage_fluid(s):
    s.settings("hard", 18000)
    s.set_roof(False)
    floors = ["minecraft:stone", "minecraft:sand", "minecraft:dirt", "minecraft:water", "minecraft:lava", "minecraft:gravel",
              "minecraft:soul_sand", "minecraft:magma_block", "minecraft:ice", "minecraft:bubble_column[drag=false]",
              "minecraft:kelp[age=0]", "minecraft:seagrass", "minecraft:glass", "minecraft:oak_slab[type=bottom,waterlogged=true]"]
    mids = ["minecraft:air", "minecraft:water", "minecraft:lava", "minecraft:water[level=1]", "minecraft:water[level=8]",
            "minecraft:bubble_column[drag=true]", "minecraft:kelp_plant", "minecraft:seagrass", "minecraft:tall_seagrass[half=lower]",
            "minecraft:oak_slab[type=bottom,waterlogged=true]", "minecraft:oak_slab[type=top,waterlogged=true]",
            "minecraft:oak_stairs[facing=east,half=bottom,shape=straight,waterlogged=true]", "minecraft:lava[level=3]",
            "minecraft:ice", "minecraft:powder_snow", "minecraft:cobweb", "minecraft:snow[layers=1]", "minecraft:snow[layers=8]"]
    tops = ["minecraft:air", "minecraft:water", "minecraft:lava", "minecraft:stone", "minecraft:glass", "minecraft:ice",
            "minecraft:oak_slab[type=bottom,waterlogged=true]", "minecraft:oak_slab[type=top]", "minecraft:oak_trapdoor[half=top,open=false]",
            "minecraft:oak_trapdoor[half=bottom,open=false,waterlogged=true]", "minecraft:kelp[age=0]", "minecraft:seagrass",
            "minecraft:bubble_column[drag=false]", "minecraft:cobweb", "minecraft:water[level=1]"]
    step = int(os.environ.get("SPAWN_FLUID_STEP", "1"))
    n = 0
    for f in floors:
        for m in mids:
            for t in tops:
                n += 1
                if n % step:
                    continue
                s.env(f"fluid={short(f)}|{short(m)}|{short(t)}", {(0, -1, 0): f, (0, 0, 0): m, (0, 1, 0): t}, modes=("z", "m"), mob=True)
    s.apply({})


LIGHT_LEVELS = [0, 1, 7, 8, 9, 10, 14, 15]


def stage_light(s):
    floors = ["minecraft:grass_block", "minecraft:water"]
    for diff in ("hard", "peaceful"):
        for tod, tname in ((6000, "noon"), (18000, "midnight"), (13000, "dusk")):
            for weather in ("clear", "thunder"):
                s.settings(diff, tod, weather, wait=120)   # rain / thunder levels settle 0.01 per tick (B109 c)
                for roof in (False, True):
                    s.set_roof(roof)
                    for fl in floors:
                        for lvl in LIGHT_LEVELS:
                            cells = {(0, -1, 0): fl}
                            if fl == "minecraft:water":
                                cells = {(0, -1, 0): "minecraft:water", (0, 0, 0): "minecraft:water", (0, 1, 0): "minecraft:water"}
                            if lvl:
                                cells[(1, 1, 0)] = f"minecraft:light[level={lvl}]"
                            s.env(f"light={diff}|{tname}|{weather}|roof={int(roof)}|{short(fl)}|bl={lvl}", cells)
    s.apply({})
    s.set_roof(False)


def stage_reasons(s):
    s.settings("hard", 18000)
    reasons = ["natural", "chunk_generation", "spawner", "structure", "breeding", "mob_summoned", "jockey", "event",
               "conversion", "reinforcement", "triggered", "bucket", "spawn_item_use", "command", "dispenser", "patrol",
               "trial_spawner", "load", "dimension_travel"]
    for roof in (False, True):
        s.set_roof(roof)
        for name, cells in (("grass", {(0, -1, 0): "minecraft:grass_block"}), ("stone", {(0, -1, 0): "minecraft:stone"}),
                            ("air", {}), ("water", {(0, -1, 0): "minecraft:water", (0, 0, 0): "minecraft:water", (0, 1, 0): "minecraft:water"}),
                            ("sand", {(0, -1, 0): "minecraft:sand"}), ("lava", {(0, -1, 0): "minecraft:lava", (0, 0, 0): "minecraft:lava"}),
                            ("netherrack", {(0, -1, 0): "minecraft:netherrack"}), ("snow", {(0, -1, 0): "minecraft:grass_block", (0, 0, 0): "minecraft:snow[layers=1]"})):
            s.env(f"reason|roof={int(roof)}|{name}", cells, reasons=reasons)
    s.apply({})
    s.set_roof(False)


def stage_ypos(s):
    s.settings("hard", 18000)
    ys = list(range(-62, 20, 6)) + list(range(20, 80, 1)) + list(range(80, 300, 20))
    for y in ys:
        s.set_origin_y(y)
        for name, cells in (("stone", {(0, -1, 0): "minecraft:stone"}),
                            ("water", {(0, -1, 0): "minecraft:water", (0, 0, 0): "minecraft:water", (0, 1, 0): "minecraft:water"}),
                            ("sand", {(0, -1, 0): "minecraft:sand"}), ("grass", {(0, -1, 0): "minecraft:grass_block"})):
            s.env(f"y={y}|{name}", cells)
        s.apply({})
    s.set_origin_y(100)


def stage_time(s):
    # weather outermost: the rain / thunder level settles 0.01 per tick, so wait 120 ticks only when the weather changes (B109 c)
    for weather in ("clear", "rain", "thunder"):
        first = True
        for diff in ("peaceful", "easy", "normal", "hard"):
            for tod in range(0, 24000, 1000):
                s.settings(diff, tod, weather, wait=120 if first else 2)
                first = False
                for roof in (False, True):
                    s.set_roof(roof)
                    s.env(f"time={diff}|{tod}|{weather}|roof={int(roof)}", {(0, -1, 0): "minecraft:grass_block"})
    s.apply({})
    s.set_roof(False)


BIOMES = []


def stage_biome(s):
    s.settings("hard", 18000)
    for b in BIOMES:
        s.add(f"cmd fillbiome {OX - 8} {s.oy - 8} {OZ - 8} {OX + 8} {s.oy + 8} {OZ + 8} minecraft:{b}")
        for name, cells in (("grass", {(0, -1, 0): "minecraft:grass_block"}), ("sand", {(0, -1, 0): "minecraft:sand"}),
                            ("snow", {(0, -1, 0): "minecraft:snow_block"}), ("stone", {(0, -1, 0): "minecraft:stone"}),
                            ("water", {(0, -1, 0): "minecraft:water", (0, 0, 0): "minecraft:water", (0, 1, 0): "minecraft:water"})):
            for roof in (False, True):
                s.set_roof(roof)
                s.env(f"biome={b}|{name}|roof={int(roof)}", cells)
        s.apply({})
    s.set_roof(False)


CATEGORIES = ["monster", "creature", "ambient", "axolotls", "underground_water_creature", "water_creature", "water_ambient", "misc"]


def stage_natural(s):
    """NaturalSpawner.isValidSpawnPostitionForType (biome spawner lists + distance + placement + rules) and
    getRandomSpawnMobAt, for every biome x environment x category."""
    s.settings("hard", 18000)
    envs = (("grass", {(0, -1, 0): "minecraft:grass_block"}, False), ("sand", {(0, -1, 0): "minecraft:sand"}, False),
            ("stone", {(0, -1, 0): "minecraft:stone"}, True), ("snow", {(0, -1, 0): "minecraft:snow_block"}, False),
            ("water", {(0, -1, 0): "minecraft:water", (0, 0, 0): "minecraft:water", (0, 1, 0): "minecraft:water"}, False),
            ("lava", {(0, -1, 0): "minecraft:lava", (0, 0, 0): "minecraft:lava"}, False),
            ("netherrack", {(0, -1, 0): "minecraft:netherrack"}, True), ("mycelium", {(0, -1, 0): "minecraft:mycelium"}, False))
    for b in BIOMES:
        s.add(f"cmd fillbiome {OX - 8} {s.oy - 8} {OZ - 8} {OX + 8} {s.oy + 8} {OZ + 8} minecraft:{b}")
        for name, cells, roof in envs:
            s.set_roof(roof)
            s.apply({(OX + dx, s.oy + dy, OZ + dz): st for (dx, dy, dz), st in cells.items()})
            s.add("light")
            s.add(f"env {OX} {s.oy} {OZ} biome={b}|{name}")
            for cat in CATEGORIES:
                for dist in ("100", "20000"):
                    for m in ("z", "m"):
                        s.add(f"qn {OX} {s.oy} {OZ} {cat} {dist} {m}")
                        s.count += 1
                for m in ("z", "m"):
                    s.add(f"qr {OX} {s.oy} {OZ} {cat} {m}")
                    s.count += 1
        s.apply({})
    s.set_roof(False)


def stage_states(s, states):
    s.settings("hard", 18000)
    s.set_roof(False)
    s.add("types " + str(TYPES_REP))
    for st in states:
        if st in AIRISH and st != "minecraft:air":
            # vanilla `LevelChunk.setBlockState` ignores an air-like state written into a section that holds only air, so
            # `cave_air` / `void_air` are never placed there (the floor cell stays `air`); as in the floor stage
            continue
        s.env("fstate=" + short(st), {(0, -1, 0): st})
    s.apply({})
    s.add("types " + str(TYPES_ALL))


TYPES_ALL = TYPES_REP = None


def build_script(stages, blocks):
    s = Script()
    for cx, cz in ((0, 0), (1, 1), (0, 1), (1, 0)):
        s.add(f"chunk {cx} {cz}")
    s.add("cmd forceload add -32 -32 95 95")
    s.add("types " + str(TYPES_ALL))
    s.add("tinfo")
    s.add("cats")
    s.add("minfo")
    for st in stages:
        if st == "floor":
            stage_floor(s, blocks)
        elif st == "feet":
            stage_feet(s, blocks)
        elif st == "head":
            stage_head(s, blocks)
        elif st == "fluid":
            stage_fluid(s)
        elif st == "light":
            stage_light(s)
        elif st == "reasons":
            stage_reasons(s)
        elif st == "ypos":
            stage_ypos(s)
        elif st == "time":
            stage_time(s)
        elif st == "biome":
            stage_biome(s)
        elif st == "natural":
            stage_natural(s)
        elif st == "states":
            stage_states(s, all_states(None)[: int(os.environ.get("SPAWN_STATES_LIMIT", "1000000"))])
    return s


# ------------------------------------------------------------------ running
def prepare_vanilla_dir(work):
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)
    (work / "eula.txt").write_text("eula=true\n")
    props = {"level-seed": "4242", "online-mode": "false", "server-port": str(lab.free_port()), "view-distance": "2",
             "simulation-distance": "2", "spawn-protection": "0", "max-tick-time": "-1", "enable-jmx-monitoring": "false",
             "spawn-monsters": "false", "spawn-animals": "false", "spawn-npcs": "false", "enable-query": "false",
             "enable-rcon": "false", "sync-chunk-writes": "false", "pause-when-empty-seconds": "-1"}
    props.update(FLAT)
    (work / "server.properties").write_text("".join(f"{k}={v}\n" for k, v in props.items()))


def run_vanilla(script_path, out_path, work):
    classes = lab.build_oracle("SpawnRulesOracle")
    prepare_vanilla_dir(work)
    java = ["java", f"-Xmx{os.environ.get('PARITY_XMX', '1536m')}", "-XX:+UseG1GC", "--add-opens", "java.base/java.lang=ALL-UNNAMED",
            "-cp", lab.classpath([classes]), "SpawnRulesOracle", str(script_path), str(out_path)]
    cmd = ["nice", "-n", "10"] + java
    if shutil.which("systemd-run"):
        cmd = ["systemd-run", "--user", "--scope", "-q", "--collect", "-p", "MemoryMax=6G"] + cmd
    r = subprocess.run(cmd, cwd=work, stdin=subprocess.DEVNULL, capture_output=True, text=True)
    if r.returncode or not Path(out_path).exists():
        sys.exit(f"SpawnRulesOracle failed:\n{r.stdout[-2000:]}\n{r.stderr[-3000:]}")


def run_pumpkin(script_path, out_path, vwork):
    root = vwork.parent / (vwork.name + "-pumpkin")
    shutil.rmtree(root, ignore_errors=True)
    root.mkdir(parents=True)
    shutil.copy(vwork / "world" / "level.dat", root / "level.dat")
    if (vwork / "world" / "data").exists():
        shutil.copytree(vwork / "world" / "data", root / "data", ignore=shutil.ignore_patterns(*lab.VANILLA_END_STATE_FILES))
    cmd = [str(lab.probe_binary()), "spawn_rules", str(root), str(script_path), str(out_path)]
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode or not Path(out_path).exists():
        sys.exit(f"pumpkin spawn_rules probe failed:\n{r.stderr[-3000:]}")
    return r.stderr


def parse(path):
    """-> ordered dict key -> payload for E and Q lines, T lines."""
    out = collections.OrderedDict()
    for line in Path(path).read_text().splitlines():
        if line.startswith("#") or not line:
            continue
        parts = line.split("\t")
        if parts[0] == "E":
            out[("E", parts[1])] = parts[2]
        elif parts[0] == "Q":
            out[("Q", parts[1], parts[2], parts[3], parts[4])] = "\t".join(parts[5:])
        elif parts[0] == "T":
            out[("T", parts[1])] = "\t".join(parts[2:])
        elif parts[0] == "W":
            out[("W", parts[1], parts[2])] = "\t".join(parts[3:])
        elif parts[0] == "M":
            out[("M", parts[1])] = "\t".join(parts[2:])
        elif parts[0] == "N":
            out[("N", parts[1], parts[2], parts[3], parts[4], parts[5])] = "\t".join(parts[6:])
        elif parts[0] == "R":
            out[("R", parts[1], parts[2], parts[3])] = "\t".join(parts[4:])
        elif parts[0] == "C":
            out[("C", parts[1])] = "\t".join(parts[2:])
    return out


def run(lab_, fresh=False, show=8):
    global TYPES_ALL, TYPES_REP, BIOMES
    show = int(os.environ.get("SPAWN_SHOW", show))
    stages_env = os.environ.get("SPAWN_STAGES", "core")
    allst = ["floor", "feet", "head", "fluid", "light", "reasons", "ypos", "time", "biome", "natural", "states"]
    stages = allst if stages_env == "all" else (["floor", "fluid", "light", "reasons"] if stages_env == "core" else stages_env.split(","))
    wdir = lab.LOCAL / "spawn_rules"
    wdir.mkdir(parents=True, exist_ok=True)
    TYPES_ALL = wdir / "types_all.txt"
    TYPES_REP = wdir / "types_rep.txt"
    ids = entity_ids()
    TYPES_ALL.write_text("\n".join(ids) + "\n")
    TYPES_REP.write_text("\n".join("minecraft:" + r for r in REPS) + "\n")
    BIOMES = sorted(p.stem for p in (ROOT / "assets" / "datapack" / "data" / "minecraft" / "worldgen" / "biome").glob("*.json")) \
        if (ROOT / "assets" / "datapack" / "data" / "minecraft" / "worldgen" / "biome").exists() else []
    blocks = [b for b in blocks_default() if b not in AIRISH or b == "minecraft:air"]
    blocks = blocks[: int(os.environ.get("SPAWN_BLOCKS_LIMIT", "100000"))]
    only = os.environ.get("SPAWN_BLOCKS_ONLY")      # comma list of block names: a representative subset (the full registry takes hours in the oracle)
    if only:
        keep = {"minecraft:" + b.strip().removeprefix("minecraft:") for b in only.split(",") if b.strip()}
        blocks = [b for b in blocks if b in keep]
    if "states" in stages and not (wdir / f"states-{lab.jar_id()[:12]}.json").exists():
        dump_states(wdir)
    s = build_script(stages, blocks)
    # the vanilla cache key covers exactly what vanilla sees: the script text, the oracle source and the jar
    tag = lab.sha("\n".join(s.lines), lab.file_sha(lab.PARITY / "oracle" / "SpawnRulesOracle.java"), lab.jar_id())[:14]
    sp = wdir / f"script-{tag}.txt"
    sp.write_text("\n".join(s.lines) + "\n")
    vout = wdir / f"vanilla-{tag}.out"
    vwork = wdir / f"vwork-{tag}"
    reuse = os.environ.get("SPAWN_REUSE_VANILLA")      # developer shortcut: vanilla output of an identical script
    if reuse and not vout.exists():
        shutil.copy(reuse, vout)
        src = next(d for d in sorted(wdir.glob("vwork-*")) if (d / "world" / "level.dat").exists() and not d.name.endswith("pumpkin"))
        shutil.copytree(src, vwork, dirs_exist_ok=True)
    t0 = time.time()
    if fresh or not vout.exists():
        tmp = wdir / f"vanilla-{tag}.tmp"
        run_vanilla(sp, tmp, vwork)
        tmp.rename(vout)
    elif not (vwork / "world" / "level.dat").exists():
        prepare_vanilla_dir(vwork)
        run_vanilla(sp, wdir / "vanilla.discard", vwork)
    tv = time.time() - t0
    t0 = time.time()
    pout = wdir / f"pumpkin-{tag}.out"
    run_pumpkin(sp, pout, vwork)
    tp = time.time() - t0
    v, p = parse(vout), parse(pout)
    total = 0
    bad = collections.OrderedDict()
    for k, val in v.items():
        total += 1
        pv = p.get(k)
        if pv != val:
            bad[k] = (val, pv)
    for k in p:
        if k not in v:
            bad[k] = (None, p[k])
    # A query result depends on the light at the position. Mismatches in environments whose light diagnostics
    # (`E` lines) differ between the servers are caused by the lighting engines (reported separately: they are
    # lighting parity bugs, WORLD-13), the rest are spawn-rule mismatches.
    light_bad = {k[1] for k in bad if k[0] == "E"}
    rule_bad = {k: x for k, x in bad.items() if k[0] != "E" and k[1] not in light_bad}
    lit_bad = {k: x for k, x in bad.items() if k[0] != "E" and k[1] in light_bad}
    print(f"[spawn_rules] stages={stages} lines={total} vanilla {tv:.0f}s pumpkin {tp:.0f}s mismatches={len(bad)} "
          f"(light diagnostics differ in {len(light_bad)} environments; {len(lit_bad)} results in those, {len(rule_bad)} rule mismatches elsewhere)")
    bad = rule_bad if os.environ.get("SPAWN_RULES_ONLY") else bad
    groups = collections.defaultdict(list)
    for k, (a, b) in bad.items():
        if k[0] == "Q":
            av = a.split("\t") if a else ["-"]
            bv = b.split("\t") if b else ["-"]
            what = [n for n, x, y in zip(("placement", "rules", "draws"), av, bv) if x != y] or ["presence"]
            groups[(k[0], k[2], tuple(what))].append((k, a, b))
        else:
            groups[(k[0], "-", ())].append((k, a, b))
    for g, items in sorted(groups.items(), key=lambda kv: -len(kv[1]))[:show]:
        print(f"  {g[0]} {g[1]} {','.join(g[2])}: {len(items)}")
        for k, a, b in items[:3]:
            print(f"     {k[1:]} vanilla={a!r} pumpkin={b!r}")
    (wdir / "last_mismatches.txt").write_text("".join(f"{k}\tvanilla={a!r}\tpumpkin={b!r}\n" for k, (a, b) in bad.items()))
    return {"cases": total, "mismatches": len(bad_all) if False else len(bad)}


def dump_states(wdir):
    cache = wdir / f"states-{lab.jar_id()[:12]}.json"
    work = wdir / "vwork-states"
    sp = wdir / "dump_states.txt"
    raw = wdir / "states.raw"
    sp.write_text(f"dumpstates {raw}\n")
    run_vanilla(sp, wdir / "dump_states.out", work)
    cache.write_text(json.dumps(raw.read_text().split()))
