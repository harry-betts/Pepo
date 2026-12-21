"""WORLD-03/DATA-13b. A data pack biome as the client and the commands see it: vanilla 26.4 server vs Pumpkin, one bot.

The pack `l2_pack_biomes` adds the biome `parity:meadow` (plains with other colours), a level `parity:meadows` of it and
lists the biome in `#minecraft:has_structure/village_plains`. Compared: the configuration packets of a re-login
(`registry_data` of the biome registry and `update_tags`), `/locate biome` and `/locate structure` in the level and
`execute if biome`."""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import l2_common as C  # noqa: E402
import lab  # noqa: E402
from l2_common import L, RawBot, rejoin, probe, store  # noqa: E402

NAME = "l2_pack_biomes"
AREA = "data pack biomes: registry sync, tags, locate (live, bot)"


def _biome():
    path = lab.ROOT / "assets" / "datapack" / "data" / "minecraft" / "worldgen" / "biome" / "plains.json"
    doc = json.loads(path.read_text())
    doc["effects"] = {"water_color": "#ff0000", "grass_color": "#00ff00"}
    doc["attributes"]["minecraft:visual/sky_color"] = "#ff00ff"
    return doc


DATAPACKS = {
    "l2_pack_biomes": {
        "pack.mcmeta": json.dumps({"pack": {"description": NAME, "min_format": 121, "max_format": 121}}),
        "data/parity/worldgen/biome/meadow.json": json.dumps(_biome()),
        "data/parity/dimension/meadows.json": json.dumps({
            "type": "minecraft:overworld",
            "generator": {"type": "minecraft:noise", "settings": "minecraft:overworld",
                          "biome_source": {"type": "minecraft:fixed", "biome": "parity:meadow"}}}),
        "data/minecraft/tags/worldgen/biome/has_structure/village_plains.json": json.dumps(
            {"values": ["parity:meadow"]}),
    },
}

RULES = dict(difficulty="normal", time=6002)


def world03_pack_biome(S):
    """WORLD-03. See the module docstring."""
    S.rules(**RULES)
    bot = S.bot("Pb", 0.5, 0, 0.5, gamemode="creative")
    S.at(2, lambda T: rejoin(T, bot, RawBot, cfg=("registry_data", "update_tags"), raw={"canonical_cfg_tags": 0}))
    S.cmd("execute in parity:meadows run forceload add 0 0", tick=3)
    checks = [("run if biome 0 100 0 parity:meadow", "success"),
              ("run if biome 0 100 0 #minecraft:has_structure/village_plains", "success"),
              ("run locate biome parity:meadow", "result"),
              ("run locate structure minecraft:village_plains", "result")]
    for i, (check, how) in enumerate(checks):
        store(S, probe(S, i), 6 + 2 * i, f"execute in parity:meadows {check}", how=how)
    S.watch(bot, None, events=("cfg:registry_data", "cfg:update_tags"),
            known="vanilla sorts a pack biome into the registry by path, Pumpkin appends it: other network ids, and another "
                  "key order inside the entry; same entries (decoded by hand 2026-12-20), same lengths")


SCENARIOS = [
    ("world03_pack_biome", world03_pack_biome, 18),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
