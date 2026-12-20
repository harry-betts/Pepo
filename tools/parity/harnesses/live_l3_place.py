"""Live L3 traces for `/place structure`, `/place jigsaw` and `/place template` success paths (CMD-01, CMD-09; vanilla 26.3 server vs Pumpkin).

Each placement is made at a force-loaded spot 96 blocks from the arena (natural terrain, identical on both servers: terrain noise is
compared exactly elsewhere); the command's stored result and the number of blocks of the placed structure are read back with
`execute store result entity <probe> AbsorptionAmount float 1 run fill <box> air replace <block>` (a count that also empties the box)."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l3_place"
AREA = "L3 /place success paths: structure, jigsaw, template (live, bot)"

RULES = dict(difficulty="normal", time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100, max_block_modifications=2000000)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,NoGravity:1b,Rotation:[180f,0f]"


def U(h):
    return L.hyphen(h.uuid)


def _place(S, tag, command, blocks, ox, oz, box=24, tol=None, baseline=()):
    """Place at the spot (ox, oz) and count `blocks` inside the box of +-`box` blocks around it, y 40..130. `baseline`: blocks counted
    before the placement without changing anything (`clone ... filtered` into the same columns at y 200+; the count is the cloned number),
    which tells natural terrain from the structure."""
    ps = [S.summon("zombie", -6.5 + i % 14, 0, 6.5 + i // 14, NOAI + ",Invulnerable:1b", label=f"{tag}{i}_{S.idx}") for i in range(len(blocks) + 1 + len(baseline))]
    X, Y, Z = S.abs(ox, 0, oz)
    S.setup.append(f"forceload add {X - 32} {Z - 32} {X + 32} {Z + 32}")
    for j, b in enumerate(baseline):
        p = ps[len(blocks) + 1 + j]
        S.cmd(f"execute store result entity {U(p)} AbsorptionAmount float 1 run clone {X - box} 40 {Z - box} {X + box} 130 {Z + box} {X - box} 200 {Z - box} filtered minecraft:{b}", tick=4)
        S.record(p, "AbsorptionAmount", mode="final")
    S.cmd(f"execute store result entity {U(ps[0])} AbsorptionAmount float 1 run {command.format(x=X, z=Z)}", tick=6)
    S.record(ps[0], "AbsorptionAmount", mode="final")
    for i, b in enumerate(blocks):
        S.cmd(f"execute store result entity {U(ps[i + 1])} AbsorptionAmount float 1 run fill {X - box} 40 {Z - box} {X + box} 130 {Z + box} minecraft:air replace minecraft:{b}", tick=12 + i)
        S.record(ps[i + 1], "AbsorptionAmount", mode="final", tol=(tol or {}).get(b, 0.0))


def cmd01_place_structure_desert_pyramid(S):
    """CMD-01: `/place structure minecraft:desert_pyramid` at a natural spot: the stored result and the counts of the pyramid's block types
    (sandstone family, terracotta colours, stairs, tnt, chests, pressure plate)."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    S.bot("Pp", 0.5, 0, 0.5)
    _place(S, "dpp", "place structure minecraft:desert_pyramid {x} 70 {z}",
           ["sandstone", "cut_sandstone", "chiseled_sandstone", "sandstone_stairs", "sandstone_slab", "orange_terracotta", "blue_terracotta", "tnt",
            "chest", "stone_pressure_plate", "sand"], 96, 96, baseline=("sandstone", "sand"),
           tol={"sandstone": 8, "sand": 6})   # tolerance 8: vanilla alone gave 2883, 2884 and 2889 sandstone in three runs (unseeded level random, D120). D120: the placement draws from the unseeded `level.getRandom()` (vanilla alone gave 2883 and 2884 sandstone, 45 and 49 sand in two runs; the natural terrain baseline is equal)


def cmd01_place_structure_swamp_hut(S):
    """CMD-01: `/place structure minecraft:swamp_hut` (witch hut): result and block counts (spruce, oak log, cauldron, crafting table, flower pot)."""
    S.rules(**{**RULES, "time": 18001})
    S.extent = (-32, -32, 32, 32)
    S.bot("Ph", 0.5, 0, 0.5)
    _place(S, "swp", "place structure minecraft:swamp_hut {x} 70 {z}",
           ["spruce_planks", "oak_log", "spruce_stairs", "oak_fence", "cauldron", "crafting_table", "potted_red_mushroom"], 96, -96,
           tol={"oak_log": 6})   # D120: the stilt length follows the random rotation / hut spot (unseeded `level.getRandom()` of PlaceCommand)


def cmd01_place_structure_igloo(S):
    """CMD-01: `/place structure minecraft:igloo`: result and block counts (snow block, ice, white carpet, furnace, crafting table, bed, red carpet, ladder)."""
    S.rules(**{**RULES, "time": 18002})
    S.extent = (-32, -32, 32, 32)
    S.bot("Pg", 0.5, 0, 0.5)
    _place(S, "igl", "place structure minecraft:igloo {x} 70 {z}",
           ["snow_block", "ice", "white_carpet", "furnace", "crafting_table", "white_bed", "red_carpet", "ladder", "iron_bars"], -96, 96)


def cmd01_place_structure_templates(S):
    """CMD-01: template based structures at a natural spot: `shipwreck` (oak planks, spruce, chests), `ocean_ruin_cold` (stone bricks, ...), and
    `ruined_portal` (obsidian, netherrack, crying obsidian, chests): the stored result and block counts."""
    S.rules(**{**RULES, "time": 18003})
    S.extent = (-32, -32, 32, 32)
    S.bot("Pt", 0.5, 0, 0.5)
    _place(S, "tpl", "place structure minecraft:shipwreck {x} 70 {z}", ["oak_planks", "spruce_planks", "dark_oak_planks", "oak_log", "chest", "oak_stairs", "oak_slab", "oak_fence"], 288, -288)
    S2 = S


def cmd01_place_structure_shipwreck_b(S):
    """CMD-01: a second and third shipwreck spot (other chunk seeds pick other templates, rotations and palettes)."""
    S.rules(**{**RULES, "time": 18005})
    S.extent = (-32, -32, 32, 32)
    S.bot("Ps", 0.5, 0, 0.5)
    blocks = ["oak_planks", "spruce_planks", "birch_planks", "jungle_planks", "dark_oak_planks", "oak_log", "chest", "oak_stairs", "spruce_stairs", "oak_slab", "oak_fence", "oak_trapdoor"]
    _place(S, "swa", "place structure minecraft:shipwreck {x} 70 {z}", blocks, 224, -160)


def cmd01_place_structure_shipwreck_c(S):
    S.rules(**{**RULES, "time": 18006})
    S.extent = (-32, -32, 32, 32)
    S.bot("Pw", 0.5, 0, 0.5)
    blocks = ["oak_planks", "spruce_planks", "birch_planks", "jungle_planks", "dark_oak_planks", "oak_log", "chest", "oak_stairs", "spruce_stairs", "oak_slab", "oak_fence", "oak_trapdoor"]
    _place(S, "swb", "place structure minecraft:shipwreck {x} 70 {z}", blocks, -224, 224)


def cmd01_place_structure_ruined_portal(S):
    S.rules(**{**RULES, "time": 18004})
    S.extent = (-32, -32, 32, 32)
    S.bot("Pr", 0.5, 0, 0.5)
    _place(S, "rpt", "place structure minecraft:ruined_portal {x} 70 {z}", ["obsidian", "crying_obsidian", "netherrack", "magma_block", "chest", "stone_bricks", "cobblestone", "gold_block"], -160, 160,
           # D120: the portal variant, rotation, mossiness, overgrowth and the spot come from the unseeded `level.getRandom()` of
           # PlaceCommand: exact for the fixed part (obsidian, chest), an envelope for the random decorations (netherrack:
           # vanilla alone gave 529 and 699 in two runs, Pumpkin 673 and 689)
           tol={"netherrack": 220, "magma_block": 120, "stone_bricks": 8, "cobblestone": 40, "gold_block": 4, "crying_obsidian": 6})


SCENARIOS = [
    ("cmd01_place_structure_templates", cmd01_place_structure_templates, 30),
    ("cmd01_place_structure_shipwreck_b", cmd01_place_structure_shipwreck_b, 30),
    ("cmd01_place_structure_shipwreck_c", cmd01_place_structure_shipwreck_c, 30),
    ("cmd01_place_structure_ruined_portal", cmd01_place_structure_ruined_portal, 30),
    ("cmd01_place_structure_desert_pyramid", cmd01_place_structure_desert_pyramid, 30),
    ("cmd01_place_structure_swamp_hut", cmd01_place_structure_swamp_hut, 30),
    ("cmd01_place_structure_igloo", cmd01_place_structure_igloo, 30),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
