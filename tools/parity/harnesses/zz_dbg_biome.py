"""debug"""
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import live_lib as L  # noqa: E402
import live_l3_cmd as C  # noqa: E402

NAME = "zz_dbg_biome"
AREA = "debug"
RULES = C.RULES
BIOMES = ["plains", "desert", "forest", "savanna", "taiga", "river", "ocean", "beach", "swamp", "meadow", "sunflower_plains", "birch_forest", "jungle", "badlands", "windswept_hills", "snowy_plains", "cherry_grove", "the_void", "dripstone_caves", "lush_caves", "deep_dark"]


def dbg(S):
    S.rules(**RULES)
    S.bot("Cw", 0.5, 0, 0.5)
    S.extent = (-32, -32, 32, 32)
    items = [(f"run fillbiome ~ ~ ~ ~7 ~7 ~7 minecraft:mushroom_fields replace minecraft:{b}", "result") for b in BIOMES]
    C.run_all(S, items, 3, C.P6)


def dbg2(S):
    import re, inspect
    src = inspect.getsource(C.cmd01_fill_clone_modes)
    S.rules(**RULES)
    S.bot("Cw", 0.5, 0, 0.5)
    S.extent = (-32, -32, 32, 32)
    pre = [("run fill ~ ~ ~ ~3 ~0 ~3 stone", "result"),
             ("run fill ~ ~ ~ ~3 ~0 ~3 dirt replace stone", "result"),
             ("run fill ~ ~ ~ ~3 ~0 ~3 stone keep", "result"),
             ("run fill ~ ~1 ~ ~3 ~1 ~3 glass keep", "result"),
             ("run fill ~ ~2 ~ ~4 ~4 ~4 oak_planks hollow", "result"),
             ("run fill ~ ~2 ~ ~4 ~4 ~4 glass outline", "result"),
             ("run fill ~ ~2 ~ ~4 ~4 ~4 air destroy", "result"),
             ("run fill ~ ~ ~ ~3 ~0 ~3 oak_stairs[facing=north,half=top] replace dirt", "result"),
             ("run fill ~ ~ ~ ~3 ~0 ~3 air replace oak_stairs[half=top]", "result"),
             ("run fill ~ ~ ~ ~40 ~40 ~40 stone", "result"),
             ('run fill ~ ~ ~ ~1 ~0 ~1 chest{Items:[{Slot:0b,id:"minecraft:apple",count:1}]}', "result"),
             ("run setblock ~ ~ ~ stone destroy", "result"),
             ("run setblock ~ ~ ~ dirt keep", "result"),
             ('run setblock ~5 ~ ~ furnace[facing=east]{Items:[{Slot:0b,id:"minecraft:coal",count:2}]}', "result"),
             ("run setblock ~ ~99999 ~ stone", "result"),
             ("run fill ~ ~ ~ ~3 ~0 ~3 stone", "result"),
             ("run clone ~ ~ ~ ~3 ~0 ~3 ~ ~5 ~", "result"),
             ("run clone ~ ~ ~ ~3 ~0 ~3 ~ ~5 ~ masked", "result"),
             ("run clone ~ ~ ~ ~3 ~0 ~3 ~ ~5 ~ filtered stone", "result"),
             ("run clone ~ ~ ~ ~3 ~0 ~3 ~ ~5 ~ replace move", "result"),
             ("run clone ~ ~5 ~ ~3 ~5 ~3 ~1 ~5 ~", "result"),
             ("run clone ~ ~5 ~ ~3 ~5 ~3 ~1 ~5 ~ replace force", "result")]
    items = pre + [(f"run fillbiome ~ ~ ~ ~7 ~7 ~7 minecraft:mushroom_fields replace minecraft:{b}", "result") for b in BIOMES]
    C.run_all(S, items, 3, C.P6)


def dbg4(S):
    S.rules(**RULES)
    S.bot("Cw", 0.5, 0, 0.5)
    S.extent = (-32, -32, 32, 32)
    items = []
    for dx in (0, 4):
        for dy in (0, 4):
            for dz in (0, 4):
                items.append((f"run fillbiome ~{dx} ~{dy} ~{dz} ~{dx+3} ~{dy+3} ~{dz+3} minecraft:desert", "result"))
    C.run_all(S, items, 3, C.P6)


def dbg7(S):
    S.rules(**RULES)
    S.bot("Cw", 0.5, 0, 0.5)
    S.extent = (-32, -32, 32, 32)
    S.setup.append("setblock ~ ~ ~ stone")


def dbg8(S):
    S.rules(**RULES)
    S.bot("Cw", 0.5, 0, 0.5)
    S.extent = (-32, -32, 32, 32)
    items = [("run fillbiome ~0 ~0 ~0 ~3 ~3 ~3 minecraft:desert", "result"),
             ("run fillbiome ~0 ~0 ~4 ~3 ~3 ~4 minecraft:desert", "result"),
             ("run fillbiome ~0 ~0 ~5 ~3 ~3 ~7 minecraft:desert", "result"),
             ("run fillbiome ~4 ~0 ~4 ~7 ~3 ~7 minecraft:desert", "result"),
             ("run fillbiome ~4 ~4 ~4 ~7 ~7 ~7 minecraft:desert", "result")]
    C.run_all(S, items, 3, C.P6)


def dbg3(S):
    S.rules(**RULES)
    S.bot("Cw", 0.5, 0, 0.5)
    S.extent = (-32, -32, 32, 32)
    items = [("run fillbiome ~ ~ ~ ~7 ~7 ~7 minecraft:desert", "result"),
             ("run fillbiome ~ ~ ~ ~7 ~7 ~7 minecraft:plains replace minecraft:desert", "result"),
             ("run fillbiome ~ ~ ~ ~7 ~7 ~7 minecraft:desert", "result"),
             ("run fillbiome ~ ~ ~ ~0 ~0 ~0 minecraft:plains", "result"),
             ("run fillbiome ~ ~ ~ ~0 ~0 ~0 minecraft:desert", "result")]
    C.run_all(S, items, 3, C.P6)


SCENARIOS = [("zz_dbg8", dbg8, 40), ("zz_dbg7", dbg7, 40), ("zz_dbg4", dbg4, 40), ("zz_dbg2", dbg2, 60), ("zz_dbg3", dbg3, 40), ("zz_dbg", dbg, 40)]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
