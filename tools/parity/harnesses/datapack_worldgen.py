"""Data pack noise generators against vanilla (D104), block by block at the terrain stage (noise, surface rules,
carvers; no features, whose order vanilla does not fix, see D3).

usage: python3 tools/parity/harnesses/datapack_worldgen.py [case ...]
       DATAPACK_WORLDGEN_STATUS=features also decorates each listed chunk (isolated)

Each case is one data pack: it is installed in a new world, the vanilla server generates the listed chunks (and their
eight neighbours) of the listed levels at status `terrain`, then Pumpkin's probe does the same with the same pack and
every block state is compared.

  inline    a level whose `noise_settings` are written inline (vanilla's overworld document) and one referring to a
            pack's `noise_settings` id that copies vanilla's nether document
  custom    pack noise settings with their own density functions, noises and surface rule (every condition and rule
            type, `ore_vein` with its own functions), legacy random source, a shape outside vanilla's
  functions every density function type the vanilla data does not use: `upscale` modes, `domain_warp`, `shift`,
            `interval_select`, `find_top_surface`, `distance_to_point`, `pow`, `round`, `slice`
  builtin   vanilla's `caves` and `floating_islands` settings in data pack dimensions
  override  the pack replaces vanilla documents (a density function, noises the surface builder samples, a material
            rule and the overworld noise settings' sea level): the built-in levels must change the same way
"""
import copy
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import lab  # noqa: E402
import worldgen_features as wf  # noqa: E402

PACK_NAME = "parity_worldgen"
SEEDS = (12345, -8876234)
# "features": the isolated centre chunk decorated against undecorated neighbours (no order dependence, see D3)
STATUS = os.environ.get("DATAPACK_WORLDGEN_STATUS", "terrain")


def vanilla_documents():
    """`registry/path` -> document of vanilla's worldgen data."""
    base = lab.ROOT / "assets" / "datapack" / "data" / "minecraft" / "worldgen"
    out = {}
    for registry in ("density_function", "material_condition", "material_rule", "noise", "noise_settings"):
        for path in (base / registry).rglob("*.json"):
            doc = json.loads(path.read_text())
            if isinstance(doc, dict):
                doc.pop("debug_functions", None)
            out[f"{registry}/{path.relative_to(base / registry).with_suffix('').as_posix()}"] = doc
    return out


V = None


def vanilla(key):
    global V
    if V is None:
        V = vanilla_documents()
    return copy.deepcopy(V[key])


def dimension_type(min_y, height, skylight=True):
    return {"ambient_light": 0.0, "coordinate_scale": 1.0, "has_ceiling": False, "has_ender_dragon_fight": False,
            "has_skylight": skylight, "height": height, "infiniburn": "#minecraft:infiniburn_overworld",
            "logical_height": height, "min_y": min_y, "monster_spawn_block_light_limit": 0,
            "monster_spawn_light_level": 7, "attributes": {}, "timelines": "#minecraft:in_overworld"}


def level(settings, biome_source, kind="minecraft:overworld"):
    return {"type": kind, "generator": {"type": "minecraft:noise", "settings": settings, "biome_source": biome_source}}


def fixed(biome):
    return {"type": "minecraft:fixed", "biome": f"minecraft:{biome}"}


def biomes(*names):
    """An inline multi_noise list that splits the temperature axis between the biomes."""
    step = 2.0 / len(names)
    out = []
    for i, name in enumerate(names):
        out.append({"biome": f"minecraft:{name}", "parameters": {
            "temperature": [round(-1.0 + i * step, 4), round(-1.0 + (i + 1) * step, 4)], "humidity": 0.0,
            "continentalness": 0.0, "erosion": 0.0, "depth": 0.0, "weirdness": 0.0, "offset": 0.0}})
    return {"type": "minecraft:multi_noise", "biomes": out}


def upscale(inner, x=("interpolate_linear", 4), y=("interpolate_linear", 8), z=None):
    z = z or x
    return {"type": "minecraft:upscale", "input": inner,
            "x": {"mode": x[0], "cell_size": x[1]}, "y": {"mode": y[0], "cell_size": y[1]},
            "z": {"mode": z[0], "cell_size": z[1]}}


def noise(name, xz=1.0, y=1.0):
    return {"type": "minecraft:noise", "noise": name, "xz_scale": xz, "y_scale": y}


def add(left, right):
    return {"type": "minecraft:add", "left": left, "right": right}


def mul(left, right):
    return {"type": "minecraft:mul", "left": left, "right": right}


def y_gradient(lo, hi, lo_value, hi_value):
    return {"type": "minecraft:gradient", "axis": "y", "from_coordinate": lo, "to_coordinate": hi,
            "from_value": lo_value, "to_value": hi_value}


def block(name, **properties):
    if properties:
        return {"id": f"minecraft:{name}", "properties": {k: str(v) for k, v in properties.items()}}
    return f"minecraft:{name}"


def condition(if_true, then_run):
    return {"type": "minecraft:condition", "if_true": if_true, "then_run": then_run}


def put(state):
    return {"type": "minecraft:block", "result_state": state}


def sequence(*rules):
    return {"type": "minecraft:sequence", "sequence": list(rules)}


def settings(router, rule, min_y, height, sea=63, legacy=False, aquifers=None, fluid="water"):
    out = {"default_fluid": f"minecraft:{fluid}", "disable_mob_generation": False, "legacy_random_source": legacy,
           "material_rule": rule, "noise": {"min_y": min_y, "height": height}, "noise_router": router,
           "sea_level": sea, "spawn_target": []}
    if aquifers:
        out["aquifers"] = aquifers
    return out


def router(final, surface_level=0.0, temperature=0.0):
    return {"final_density": final, "chunk_surface_level": surface_level, "temperature": temperature,
            "vegetation": 0.0, "continents": 0.0, "erosion": 0.0, "depth": 0.0, "ridges": 0.0}


# ------------------------------------------------------------------------------------------------ cases
def case_inline():
    nether = vanilla("noise_settings/nether")
    files = {
        "data/parity/worldgen/noise_settings/nether_copy.json": nether,
        "data/parity/dimension_type/tall.json": dimension_type(-64, 384),
        "data/parity/dimension_type/low.json": dimension_type(0, 128, skylight=False),
        "data/parity/dimension/inline.json": level(vanilla("noise_settings/overworld"),
                                                   {"type": "minecraft:multi_noise", "preset": "minecraft:overworld"}, "parity:tall"),
        "data/parity/dimension/byid.json": level("parity:nether_copy",
                                                 {"type": "minecraft:multi_noise", "preset": "minecraft:nether"}, "parity:low"),
    }
    return files, ["overworld", "parity:inline", "parity:byid"]


def case_custom():
    density = {"type": "minecraft:blend_density",
               "input": add(y_gradient(-128, 128, 1.0, -1.0),
                            add(mul(0.7, "parity:hills"), mul(0.3, noise("minecraft:cave_layer", 1.5, 2.0))))}
    aquifers = {"barrier": noise("minecraft:aquifer_barrier", 1.0, 0.5),
                "exclusion": {"type": "minecraft:sub", "left": "parity:hills", "right": 0.4},
                "fluid_level_floodedness": noise("minecraft:aquifer_fluid_level_floodedness", 1.0, 0.67),
                "fluid_level_spread": noise("minecraft:aquifer_fluid_level_spread", 1.0, 0.714),
                "lava": noise("minecraft:aquifer_lava"),
                "surface_level": "parity:surface_level"}
    surface_level = {"type": "minecraft:find_top_surface", "density": add(y_gradient(-128, 128, 1.0, -1.0), mul(0.7, "parity:hills")),
                     "upper_bound": 120, "lower_bound": -128, "cell_height": 8}
    ore = {"type": "minecraft:ore_vein", "ore_block": block("gold_ore"), "raw_ore_block": block("raw_gold_block"),
           "filler_block": block("diorite"), "raw_ore_chance": 0.1,
           "density": {"type": "minecraft:range_choice", "input": y_gradient(-200, 200, -200.0, 200.0),
                       "min_inclusive": -100.0, "max_exclusive": 40.0,
                       "when_in_range": add(noise("minecraft:ore_veininess", 3.0, 3.0), 0.1), "when_out_of_range": -1.0},
           "richness": 0.4, "filler_gap": noise("minecraft:ore_gap", 4.0, 4.0)}
    y_above = lambda anchor, mult=0, add_depth=False: {"type": "minecraft:y_above", "anchor": anchor,
                                                       "surface_depth_multiplier": mult, "add_stone_depth": add_depth}
    floor = lambda surface="floor", offset=0, add_depth=False, secondary=0: {
        "type": "minecraft:stone_depth", "offset": offset, "add_surface_depth": add_depth,
        "secondary_depth_range": secondary, "surface_type": surface}
    rule = sequence(
        condition({"type": "minecraft:vertical_gradient", "random_name": "parity:bottom",
                   "true_at_and_below": {"above_bottom": 0}, "false_at_and_above": {"above_bottom": 6}},
                  put(block("bedrock"))),
        ore,
        condition({"type": "minecraft:biome", "biome_is": "minecraft:badlands"},
                  condition(floor(add_depth=True, secondary=6), {"type": "minecraft:bandlands"})),
        condition(floor(), sequence(
            condition({"type": "minecraft:temperature"}, put(block("snow_block"))),
            condition({"type": "minecraft:steep"}, put(block("cobblestone"))),
            condition({"type": "minecraft:hole"}, put(block("coarse_dirt"))),
            condition({"type": "minecraft:noise_threshold", "noise": "parity:patches", "min_threshold": 0.1,
                       "max_threshold": 10.0}, put(block("oak_log", axis="x"))),
            condition({"type": "minecraft:noise_threshold", "noise": "minecraft:surface", "min_threshold": -10.0,
                       "max_threshold": -0.2, "is_3d": True}, put(block("podzol"))),
            condition({"type": "minecraft:water", "offset": 0, "surface_depth_multiplier": 0, "add_stone_depth": False},
                      condition({"type": "minecraft:above_preliminary_surface"}, put(block("grass_block")))),
            condition({"type": "minecraft:not", "invert": "minecraft:not_underwater"}, put(block("gravel"))),
        )),
        condition(floor("ceiling"), put(block("tuff"))),
        condition(floor(add_depth=True), condition(y_above({"absolute": 20}, 1, True), put(block("dirt")))),
        condition(y_above({"below_top": 150}, -1), condition("parity:high", put(block("andesite")))),
    )
    files = {
        "data/parity/worldgen/noise/patches.json": {"base_octave": -5, "octave_count": 3, "base_amplitude": 1.3,
                                                    "amplitude_modifiers": [1.0, 0.5, 2.0]},
        "data/parity/worldgen/noise/hills.json": {"base_octave": -7, "octave_count": 2, "normalize": "legacy"},
        "data/parity/worldgen/density_function/hills.json": {"type": "minecraft:cache", "input": {
            "type": "minecraft:slice", "axis": "y", "coordinate": 0, "input": noise("parity:hills", 1.0, 0.0)}},
        "data/parity/worldgen/density_function/surface_level.json": surface_level,
        "data/parity/worldgen/material_condition/high.json": y_above({"absolute": 48}),
        "data/parity/worldgen/noise_settings/custom.json": settings(
            router(upscale(density), "parity:surface_level", noise("minecraft:temperature", 2.0, 0.0)),
            rule, -128, 256, sea=8, aquifers=aquifers),
        "data/parity/dimension_type/deep.json": dimension_type(-128, 256),
        "data/parity/dimension/custom.json": level("parity:custom", biomes("snowy_plains", "plains", "badlands"), "parity:deep"),
    }
    return files, ["parity:custom"]


def case_functions():
    """One level per function group, so a difference names its function."""
    base = y_gradient(0, 128, 1.0, -1.0)
    wobble = noise("minecraft:cave_entrance", 1.0, 1.0)

    def solid(final, legacy=False):
        return settings(router(add(base, final)), put(block("stone")), 0, 128, sea=40, legacy=legacy)

    levels = {
        "nearest": solid(upscale(wobble, ("nearest_neighbor", 4), ("interpolate_linear", 8))),
        "cosine": solid(upscale(wobble, ("interpolate_cosine", 8), ("interpolate_cosine", 4))),
        "cubic": solid(upscale(wobble, ("interpolate_cubic", 8), ("interpolate_cubic", 8), ("interpolate_linear", 4))),
        "bspline": solid(upscale(wobble, ("b_spline_cubic", 4), ("b_spline_cubic", 4))),
        "warp": solid({"type": "minecraft:domain_warp", "input": wobble,
                       "offset_x": mul(24.0, noise("minecraft:ridge", 1.0, 1.0)),
                       "offset_y": mul(7.0, noise("minecraft:pillar", 2.0, 2.0)),
                       "offset_z": mul(24.0, noise("minecraft:gravel", 1.0, 1.0))}),
        "shift": solid(mul(0.25, {"type": "minecraft:shift", "noise": "minecraft:offset"})),
        "select": solid({"type": "minecraft:interval_select", "input": noise("minecraft:ridge"),
                         "thresholds": [-0.3, 0.0, 0.3],
                         "functions": [wobble, mul(wobble, 0.5), {"type": "minecraft:negate", "input": wobble}, 0.1]}),
        "math": solid(add(
            {"type": "minecraft:pow", "base": {"type": "minecraft:abs", "input": wobble}, "exponent": 1.5},
            mul({"type": "minecraft:round", "input": noise("minecraft:ridge"), "multiple": 0.25},
                {"type": "minecraft:clamp", "input": {"type": "minecraft:distance_to_point", "point": [8, 64, 8],
                                                      "metric": "manhattan"}, "min": 0.0, "max": 1.0}))),
        "legacy": solid(upscale(add(wobble, {"type": "minecraft:old_blended_noise", "xz_scale": 0.25, "y_scale": 0.375,
                                             "xz_factor": 80.0, "y_factor": 60.0, "smear_scale_multiplier": 8.0})), legacy=True),
    }
    files = {"data/parity/dimension_type/low.json": dimension_type(0, 128)}
    for name, doc in levels.items():
        files[f"data/parity/worldgen/noise_settings/{name}.json"] = doc
        files[f"data/parity/dimension/{name}.json"] = level(f"parity:{name}", fixed("plains"), "parity:low")
    return files, [f"parity:{name}" for name in levels]


def case_override():
    overworld = vanilla("noise_settings/overworld")
    overworld["sea_level"] = 80
    erosion_noise = vanilla("noise/erosion")
    erosion_noise["base_octave"] += 1
    surface = vanilla("noise/surface")
    surface["base_octave"] += 2
    clay = vanilla("noise/clay_bands_offset")
    clay["base_octave"] += 1
    depth = vanilla("density_function/overworld/depth")
    files = {
        "data/minecraft/worldgen/noise_settings/overworld.json": overworld,
        "data/minecraft/worldgen/noise/erosion.json": erosion_noise,
        "data/minecraft/worldgen/noise/surface.json": surface,
        "data/minecraft/worldgen/noise/clay_bands_offset.json": clay,
        "data/minecraft/worldgen/density_function/overworld/depth.json": add(depth, 0.08),
        "data/minecraft/worldgen/material_rule/bedrock_floor.json": condition(
            {"type": "minecraft:vertical_gradient", "random_name": "minecraft:bedrock_floor",
             "true_at_and_below": {"above_bottom": 2}, "false_at_and_above": {"above_bottom": 8}},
            put(block("obsidian"))),
    }
    return files, ["overworld", "the_nether"]


def case_builtin():
    """Vanilla's own `caves` and `floating_islands` settings, which no built-in level uses."""
    files = {
        "data/parity/dimension_type/caves.json": dimension_type(-64, 192, skylight=False),
        "data/parity/dimension_type/islands.json": dimension_type(0, 256),
        "data/parity/dimension/caves.json": level("minecraft:caves", fixed("plains"), "parity:caves"),
        "data/parity/dimension/islands.json": level("minecraft:floating_islands", fixed("plains"), "parity:islands"),
    }
    return files, ["parity:caves", "parity:islands"]


CONTENT = ("biome", "placed_feature", "feature", "carver")


def content_documents(registry):
    """`path` -> vanilla's document of a biome / feature registry."""
    base = lab.ROOT / "assets" / "datapack" / "data" / "minecraft" / "worldgen" / registry
    return {p.relative_to(base).with_suffix("").as_posix(): json.loads(p.read_text()) for p in base.rglob("*.json")}


def case_reparse():
    """The pack replaces every biome, placed feature, feature and carver with vanilla's own document: the server reads
    them at run time instead of its compiled-in tables and has to generate the same chunks."""
    files = {f"data/minecraft/worldgen/{registry}/{path}.json": doc
             for registry in CONTENT for path, doc in content_documents(registry).items()}
    return files, ["overworld", "the_nether"]


def renamed(doc, names):
    """`doc` with every reference to a name of `names` moved to the `parity` namespace."""
    if isinstance(doc, dict):
        return {k: renamed(v, names) for k, v in doc.items()}
    if isinstance(doc, list):
        return [renamed(v, names) for v in doc]
    if isinstance(doc, str) and doc in names:
        return "parity:" + doc.removeprefix("minecraft:")
    return doc


def case_biomes():
    """Data pack biomes: copies of vanilla biomes, placed features, features and carvers under the pack's namespace
    (so nothing of them is compiled in), used by fixed and listed biome sources; plus a biome of its own with a surface
    rule that names it."""
    docs = {registry: content_documents(registry) for registry in CONTENT}
    files = {}
    refs = {f"minecraft:{p}" for registry in ("placed_feature", "carver") for p in docs[registry]}
    # feature ids are also block names (`minecraft:bamboo`): only `feature` fields refer to them
    features = {f"minecraft:{p}" for p in docs["feature"]}

    def move(doc):
        if isinstance(doc, dict):
            return {k: ("parity:" + v.removeprefix("minecraft:") if k == "feature" and isinstance(v, str)
                        and (v in features or v in refs) else move(v)) for k, v in doc.items()}
        if isinstance(doc, list):
            return [move(v) for v in doc]
        return doc

    for path, doc in docs["feature"].items():
        doc = move(doc)
        # `sequence` / `overlay` list placed features by name
        config = doc.get("config", doc)
        if doc["type"] in ("minecraft:sequence", "minecraft:overlay"):
            config["features"] = [renamed(f, refs) if isinstance(f, str) else move(f) for f in config["features"]]
        files[f"data/parity/worldgen/feature/{path}.json"] = doc
    for path, doc in docs["placed_feature"].items():
        files[f"data/parity/worldgen/placed_feature/{path}.json"] = move(doc)
    for path, doc in docs["carver"].items():
        files[f"data/parity/worldgen/carver/{path}.json"] = doc
    for name in ("plains", "desert", "forest", "swamp", "taiga", "warm_ocean", "lush_caves", "nether_wastes",
                 "warped_forest"):
        doc = docs["biome"][name]
        doc["features"] = [renamed(step, refs) for step in doc["features"]]
        doc["carvers"] = renamed(doc.get("carvers", []), refs)
        files[f"data/parity/worldgen/biome/{name}.json"] = doc

    def split(*names):
        source = biomes(*names)
        for entry in source["biomes"]:
            entry["biome"] = entry["biome"].replace("minecraft:", "parity:")
        return source

    settings = vanilla("noise_settings/overworld")
    rule = vanilla("material_rule/overworld")
    own = {"type": "minecraft:condition",
           "if_true": {"type": "minecraft:biome", "biome_is": ["parity:forest", "parity:desert"]},
           "then_run": {"type": "minecraft:condition",
                        "if_true": {"type": "minecraft:stone_depth", "offset": 0, "surface_type": "floor",
                                    "add_surface_depth": True, "secondary_depth_range": 0},
                        "then_run": {"type": "minecraft:block", "result_state": {"id": "minecraft:terracotta"}}}}
    settings["material_rule"] = "parity:marked"
    files["data/parity/worldgen/material_rule/marked.json"] = {"type": "minecraft:sequence", "sequence": [own, rule]}
    files["data/parity/worldgen/noise_settings/marked.json"] = settings
    files["data/parity/dimension_type/tall.json"] = dimension_type(-64, 384)
    files["data/parity/dimension/listed.json"] = level(
        "parity:marked", split("plains", "forest", "desert", "swamp", "taiga", "warm_ocean", "lush_caves"), "parity:tall")
    nether = split("nether_wastes", "warped_forest")
    files["data/parity/dimension/hot.json"] = level("minecraft:nether", nether, "minecraft:the_nether")
    for biome in ("forest", "desert", "swamp"):
        files[f"data/parity/dimension/{biome}.json"] = level(
            "parity:marked", {"type": "minecraft:fixed", "biome": f"parity:{biome}"}, "parity:tall")
    return files, ["parity:listed", "parity:hot", "parity:forest", "parity:desert", "parity:swamp"]


CASES = {"reparse": case_reparse, "biomes": case_biomes, "builtin": case_builtin, "inline": case_inline, "custom": case_custom, "functions": case_functions, "override": case_override}
# away from the world spawn: vanilla decorates the chunks around it on start-up
CHUNKS = [(23, 31), (37, -22), (-61, 45)]
if os.environ.get("DATAPACK_WORLDGEN_CHUNKS"):
    CHUNKS = [tuple(int(v) for v in c.split(",")) for c in os.environ["DATAPACK_WORLDGEN_CHUNKS"].split()]
# `generate-structures` of the world both sides generate
STRUCTURES = os.environ.get("DATAPACK_WORLDGEN_STRUCTURES", "true")


# ------------------------------------------------------------------------------------------------ runners
def write_pack(world, files):
    pack = world / "datapacks" / PACK_NAME
    shutil.rmtree(pack, ignore_errors=True)
    for name, doc in {"pack.mcmeta": {"pack": {"description": "parity", "min_format": 121, "max_format": 121}}, **files}.items():
        path = pack / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(doc))


def vanilla_run(case, files, dims, seed):
    classes = lab.build_oracle("FeaturesOracle")
    key = lab.sha(lab.file_sha(lab.PARITY / "oracle" / "FeaturesOracle.java"), lab.jar_id(), seed,
                  json.dumps(files, sort_keys=True), CHUNKS, dims, STATUS, STRUCTURES, lab.file_sha(Path(__file__)))[:16]
    work = lab.LOCAL / "worlds" / f"vpack-{case}-{seed}-{key}"
    out = work / "features.out"
    if out.exists() and (work / "world" / "level.dat").exists():
        return out, work / "world"
    shutil.rmtree(work, ignore_errors=True)
    (work / "world").mkdir(parents=True)
    write_pack(work / "world", files)
    (work / "eula.txt").write_text("eula=true\n")
    props = {"level-seed": str(seed), "online-mode": "false", "server-port": str(lab.free_port()), "view-distance": "2",
             "simulation-distance": "2", "spawn-protection": "0", "max-tick-time": "-1", "enable-jmx-monitoring": "false",
             "spawn-monsters": "false", "generate-structures": STRUCTURES, "enable-query": "false", "enable-rcon": "false",
             "sync-chunk-writes": "false", "initial-enabled-packs": f"vanilla,file/{PACK_NAME}"}
    (work / "server.properties").write_text("".join(f"{k}={v}\n" for k, v in props.items()))
    corpus = work / "corpus.txt"
    corpus.write_text("".join(f"{dim} {x} {z}\n" for dim in dims for x, z in CHUNKS))
    tmp = work / "features.tmp"
    r = subprocess.run(["java", "-Xmx3g", "-XX:+UseG1GC", "--add-opens", "java.base/java.lang=ALL-UNNAMED", "-cp",
                        lab.classpath([classes]), "FeaturesOracle", str(corpus), str(tmp), STATUS],
                       cwd=work, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=900)
    if r.returncode or not tmp.exists():
        sys.exit(f"{case}: vanilla failed:\n{r.stdout[-4000:]}\n{r.stderr[-3000:]}")
    tmp.rename(out)
    return out, work / "world"


def pumpkin_run(case, vworld, files, dim, seed):
    root = lab.LOCAL / "worlds" / f"ppack-{case}-{seed}-{dim.replace(':', '_')}"
    shutil.rmtree(root, ignore_errors=True)
    root.mkdir(parents=True)
    shutil.copy(vworld / "level.dat", root / "level.dat")
    shutil.copytree(vworld / "data", root / "data")
    write_pack(root, files)
    corpus = root.parent / f"{root.name}.corpus"
    corpus.write_text("".join(f"{x} {z}\n" for x, z in CHUNKS))
    out = root.parent / f"{root.name}.out"
    r = subprocess.run([str(lab.probe_binary()), "features", str(root), str(seed), dim, str(corpus), str(out), STATUS],
                       capture_output=True, text=True, timeout=900)
    log = r.stdout + r.stderr
    shutil.rmtree(root, ignore_errors=True)
    corpus.unlink(missing_ok=True)
    if r.returncode:
        print(f"  pumpkin failed:\n{log[-3000:]}")
        return None, log
    return out, log


def sections_of(path):
    """{dimension: {(cx, cz): (min_y, states)}} of a dump holding several `center` groups."""
    groups, current = {}, None
    lines = []
    for line in Path(path).read_text().splitlines():
        if line.startswith("center "):
            current = line.split()[1]
            lines = groups.setdefault(current, [])
        elif current is not None:
            lines.append(line)
    out = {}
    for dim, body in groups.items():
        part = Path(str(path) + ".part")
        part.write_text("\n".join(body) + "\n")
        out[dim] = wf.parse(part)[0]
        part.unlink()
    return out


def compare(names):
    """-> (levels compared, levels that differ)."""
    bad = levels = 0
    for case in names:
        files, dims = CASES[case]()
        for seed in SEEDS[: int(os.environ.get("DATAPACK_WORLDGEN_SEEDS", "2"))]:
            vout, vworld = vanilla_run(case, files, dims, seed)
            want = sections_of(vout)
            for dim in dims:
                levels += 1
                pout, log = pumpkin_run(case, vworld, files, dim, seed)
                if pout is None:
                    bad += 1
                    continue
                got = sections_of(pout)[dim]
                pout.unlink()
                differing, total, examples, chunks = 0, 0, {}, 0
                for key, (min_y, a) in want[dim].items():
                    if key not in got:
                        print(f"  {case} {dim}: chunk {key} missing")
                        bad += 1
                        continue
                    other_min, b = got[key]
                    if other_min != min_y or len(a) != len(b):
                        print(f"  {case} {dim}: chunk {key} shape vanilla {min_y}/{len(a)} pumpkin {other_min}/{len(b)}")
                        bad += 1
                        continue
                    chunks += 1
                    total += len(a)
                    for i, (x, y) in enumerate(zip(a, b)):
                        if x != y:
                            differing += 1
                            examples.setdefault((x, y), [0, key, min_y + i // 256])[0] += 1
                kinds = len({s for _, (_, a) in want[dim].items() for s in a})
                top = sorted(examples.items(), key=lambda e: -e[1][0])[:4]
                print(f"{case} seed {seed} {dim}: {chunks} chunks, {total} blocks ({kinds} states), {differing} differ"
                      + "".join(f"\n      {n}x vanilla {x} pumpkin {y} e.g. chunk {k} y {h}" for (x, y), (n, k, h) in top))
                if differing:
                    bad += 1
                    print("\n".join(l for l in log.splitlines() if "ERROR" in l or "WARN" in l)[:2000])
    return levels, bad


def run(_lab, _fresh=False, _show=8):
    """`parity.py datapack_worldgen`."""
    levels, bad = compare(list(CASES))
    return {"cases": levels, "mismatches": bad}


def main():
    levels, bad = compare(sys.argv[1:] or list(CASES))
    print("PASS" if bad == 0 else f"FAIL ({bad} of {levels} levels)")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
